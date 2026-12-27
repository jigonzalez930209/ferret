//! End-to-end auto-update verification: stages a previous version, serves a newly built
//! release archive over localhost HTTP with a signed manifest, downloads + SHA-256-verifies
//! it, and installs it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ferret_app::updater::{self, UpdateEvent};
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use sha2::{Digest, Sha256};
use std::sync::mpsc::Receiver;

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The releases of these tests are signed with a key of their own.
fn signer() -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap()
}

fn test_key() -> Option<Vec<u8>> {
    Some(signer().public_key().as_ref().to_vec())
}

/// What `latest.json.sig` holds for this manifest.
fn sign(manifest: &str) -> String {
    let signature = signer().sign(manifest.as_bytes());
    signature.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn os_arch_ext() -> (&'static str, &'static str, &'static str) {
    let os = std::env::consts::OS;
    let arch = if std::env::consts::ARCH == "aarch64" {
        "aarch64"
    } else {
        "x86_64"
    };
    let ext = if cfg!(target_os = "linux") { "tar.gz" } else { "zip" };
    (os, arch, ext)
}

fn package_release_archive(stage: &Path, bin_bytes: &[u8], asset_name: &str) -> PathBuf {
    let payload_dir = stage.join("payload");
    let bin_dir = if cfg!(target_os = "linux") {
        payload_dir.join("bin")
    } else {
        payload_dir.clone()
    };
    fs::create_dir_all(&bin_dir).unwrap();
    let bin_name = if cfg!(target_os = "windows") {
        "ferret-rs.exe"
    } else {
        "ferret-rs"
    };
    let bin_path = bin_dir.join(bin_name);
    fs::write(&bin_path, bin_bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let archive_path = stage.join(asset_name);
    if cfg!(target_os = "linux") {
        let status = Command::new("tar")
            .arg("-czf")
            .arg(&archive_path)
            .arg("-C")
            .arg(&payload_dir)
            .arg("bin")
            .status()
            .unwrap();
        assert!(status.success(), "tar failed with {status}");
    } else if cfg!(target_os = "windows") {
        let status = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Compress-Archive -Path $env:SRC -DestinationPath $env:DST -Force",
            ])
            .env("SRC", bin_path.to_string_lossy().as_ref())
            .env("DST", archive_path.to_string_lossy().as_ref())
            .status()
            .unwrap();
        assert!(status.success(), "Compress-Archive failed with {status}");
    } else {
        let status = Command::new("zip")
            .args(["-q", "-j"])
            .arg(&archive_path)
            .arg(&bin_path)
            .status()
            .unwrap();
        assert!(status.success(), "zip failed with {status}");
    }
    archive_path
}

/// `signature` is served as `latest.json.sig`; without one it is not found.
fn spawn_test_server(
    manifest_json: String,
    signature: Option<String>,
    asset_name: String,
    asset_bytes: Vec<u8>,
) -> (String, Arc<AtomicBool>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::clone(&stop);

    std::thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    // Accepted sockets inherit non-blocking mode on macOS/BSD; make writes blocking
                    // so large release binaries never fail mid-stream with WouldBlock.
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let text = match path {
                        "/latest.json" => Some(&manifest_json),
                        "/latest.json.sig" => signature.as_ref(),
                        _ => None,
                    };
                    if let Some(body) = text {
                        let body = body.as_bytes();
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(body);
                    } else if path == format!("/{asset_name}") {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            asset_bytes.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(&asset_bytes);
                    } else {
                        let _ = stream
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                    let _ = stream.flush();
                    let _ = stream.shutdown(std::net::Shutdown::Write);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    (format!("http://127.0.0.1:{}", addr.port()), stop)
}

fn recv_final(rx: &Receiver<UpdateEvent>) -> UpdateEvent {
    rx.recv_timeout(Duration::from_secs(20))
        .expect("timed out waiting for updater event")
}

#[test]
fn downloads_verifies_and_upgrades_previous_version_to_new_binary() {
    let tmp = tempfile::tempdir().unwrap();
    let prev_dir = tmp.path().join("installed-0.1.0");
    fs::create_dir_all(&prev_dir).unwrap();
    let prev_name = if cfg!(target_os = "windows") {
        "ferret-rs.exe"
    } else {
        "ferret-rs"
    };
    let prev_exe = prev_dir.join(prev_name);
    let old_bytes = b"ferret-previous-0.1.0-binary".to_vec();
    fs::write(&prev_exe, &old_bytes).unwrap();

    let new_bytes = match std::env::var_os("FERRET_UPDATE_TEST_BINARY") {
        Some(p) if !p.is_empty() => fs::read(PathBuf::from(p)).expect("read FERRET_UPDATE_TEST_BINARY"),
        _ => b"ferret-new-9.9.9-release-binary".to_vec(),
    };

    let (os, arch, ext) = os_arch_ext();
    let asset_name = format!("ferret-rs-9.9.9-{os}-{arch}.{ext}");
    let archive_path = package_release_archive(tmp.path(), &new_bytes, &asset_name);
    let archive_bytes = fs::read(&archive_path).unwrap();
    let digest = sha256_hex(&archive_bytes);

    let manifest = serde_json::json!({
        "version": "9.9.9",
        "notes": "E2E upgrade test release",
        "assets": [
            {
                "name": asset_name,
                "url": format!("/{asset_name}"),
                "sha256": digest,
                "size": archive_bytes.len()
            }
        ]
    })
    .to_string();

    let (base_url, stop) = spawn_test_server(
        manifest.clone(),
        Some(sign(&manifest)),
        asset_name.clone(),
        archive_bytes,
    );
    let manifest_url = format!("{base_url}/latest.json");
    let waker: ferret_core::worker::Waker = Arc::new(|| {});

    let check_rx =
        updater::start_check_signed_by(test_key(), manifest_url.clone(), "0.1.0".to_owned(), Arc::clone(&waker));
    let asset = match recv_final(&check_rx) {
        UpdateEvent::Available(manifest) => {
            assert_eq!(manifest.version, "9.9.9");
            updater::select_asset(&manifest)
                .expect("matching platform asset")
                .clone()
        }
        other => panic!("expected Available, got {other:?}"),
    };

    let dl_rx = updater::start_download(manifest_url, asset, waker);
    let downloaded_path = match recv_final(&dl_rx) {
        UpdateEvent::Downloaded(p) => p,
        other => panic!("expected Downloaded, got {other:?}"),
    };
    assert!(downloaded_path.is_file());

    let outcome = updater::install_update_to(&downloaded_path, &prev_exe).unwrap();
    assert!(outcome.restart);
    assert_eq!(fs::read(&prev_exe).unwrap(), new_bytes);
    assert_eq!(fs::read(prev_exe.with_extension("old")).unwrap(), old_bytes);

    stop.store(true, Ordering::Relaxed);
}

#[test]
fn rejects_corrupted_sha256_archive() {
    let tmp = tempfile::tempdir().unwrap();
    let (os, arch, ext) = os_arch_ext();
    let asset_name = format!("ferret-rs-9.9.9-{os}-{arch}.{ext}");
    let archive_path = package_release_archive(tmp.path(), b"corrupt-bin", &asset_name);
    let archive_bytes = fs::read(&archive_path).unwrap();

    let manifest = serde_json::json!({
        "version": "9.9.9",
        "assets": [
            {
                "name": asset_name,
                "url": format!("/{asset_name}"),
                "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
                "size": archive_bytes.len()
            }
        ]
    })
    .to_string();

    let (base_url, stop) = spawn_test_server(manifest.clone(), Some(sign(&manifest)), asset_name, archive_bytes);
    let manifest_url = format!("{base_url}/latest.json");
    let waker: ferret_core::worker::Waker = Arc::new(|| {});

    let check_rx =
        updater::start_check_signed_by(test_key(), manifest_url.clone(), "0.1.0".to_owned(), Arc::clone(&waker));
    let asset = match recv_final(&check_rx) {
        UpdateEvent::Available(manifest) => updater::select_asset(&manifest)
            .expect("matching platform asset")
            .clone(),
        other => panic!("expected Available, got {other:?}"),
    };

    let dl_rx = updater::start_download(manifest_url, asset, waker);
    match recv_final(&dl_rx) {
        UpdateEvent::Failed(msg) => assert!(msg.contains("SHA-256"), "unexpected error: {msg}"),
        other => panic!("expected SHA-256 Failed, got {other:?}"),
    }

    stop.store(true, Ordering::Relaxed);
}

/// With a key, a manifest without a signature, or with that of another one, is not used.
#[test]
fn rejects_manifests_that_are_not_signed() {
    let manifest = r#"{"version":"9.9.9","assets":[]}"#.to_owned();
    for signature in [None, Some(sign("{}"))] {
        let (base_url, stop) = spawn_test_server(manifest.clone(), signature.clone(), String::new(), Vec::new());
        let rx = updater::start_check_signed_by(
            test_key(),
            format!("{base_url}/latest.json"),
            "0.1.0".to_owned(),
            Arc::new(|| {}),
        );
        let event = recv_final(&rx);
        assert!(matches!(event, UpdateEvent::Failed(_)), "{signature:?}: {event:?}");
        stop.store(true, Ordering::Relaxed);
    }
}
