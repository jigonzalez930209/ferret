//! Update checking, download, SHA-256 verification, and cross-platform installation.
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use ferret_core::worker::Waker;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[path = "updater_github.rs"]
mod github;
pub use github::{DEFAULT_MANIFEST_URL, fetch_manifest_for};

/// One downloadable release asset.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateAsset {
    pub name: String,
    pub url: String,
    /// Lowercase 64-character SHA-256 hex digest.
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

/// The update manifest (`latest.json`) attached to each GitHub release.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub channel: String,
    pub assets: Vec<UpdateAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallOutcome {
    pub restart: bool,
    pub restart_exe: Option<PathBuf>,
    pub message: String,
}

/// UI state for the manual update flow.
pub enum UpdateState {
    Checking(Receiver<UpdateEvent>),
    Available {
        manifest: UpdateManifest,
        manifest_url: String,
        downloading: Option<Receiver<UpdateEvent>>,
    },
    Downloaded {
        path: PathBuf,
        target_version: Option<String>,
        installing: Option<Receiver<UpdateEvent>>,
    },
    Installed {
        restart: bool,
        restart_exe: Option<PathBuf>,
        message: String,
    },
    Info(String),
    Failed(String),
}

/// Launch-time background update: one check, then at most one verified download.
pub enum AutoUpdate {
    Checking(Receiver<UpdateEvent>),
    Downloading {
        target_version: String,
        rx: Receiver<UpdateEvent>,
    },
}

#[derive(Debug)]
pub enum UpdateEvent {
    Available(UpdateManifest),
    UpToDate,
    Downloaded(PathBuf),
    Installed(InstallOutcome),
    Failed(String),
}

pub fn start_check(manifest_url: String, current_version: String, waker: Waker) -> Receiver<UpdateEvent> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let event = match fetch_manifest_for(&manifest_url, &current_version) {
            Ok(manifest) => {
                if update_is_offered(&manifest.version, &current_version) {
                    UpdateEvent::Available(manifest)
                } else {
                    UpdateEvent::UpToDate
                }
            }
            Err(error) => UpdateEvent::Failed(error),
        };
        let _ = sender.send(event);
        waker();
    });
    receiver
}

pub fn start_download(manifest_url: String, asset: UpdateAsset, waker: Waker) -> Receiver<UpdateEvent> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let event = match download_asset(&manifest_url, &asset) {
            Ok(path) => UpdateEvent::Downloaded(path),
            Err(error) => UpdateEvent::Failed(error),
        };
        let _ = sender.send(event);
        waker();
    });
    receiver
}

pub fn start_install(path: PathBuf, waker: Waker) -> Receiver<UpdateEvent> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let event = match install_update(&path) {
            Ok(outcome) => UpdateEvent::Installed(outcome),
            Err(error) => UpdateEvent::Failed(error),
        };
        let _ = sender.send(event);
        waker();
    });
    receiver
}

pub fn download_asset(manifest_url: &str, asset: &UpdateAsset) -> Result<PathBuf, String> {
    if !is_valid_sha256_hex(&asset.sha256) {
        return Err("The release asset has an invalid SHA-256 digest.".to_owned());
    }
    let url = absolute_url(manifest_url, &asset.url);
    validate_url(&url)?;
    let agent = ureq::config::Config::builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let response = agent
        .get(&url)
        .header("User-Agent", concat!("Ferret/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|error| error.to_string())?;
    if !(200..300).contains(&response.status().as_u16()) {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let mut body = response;
    let bytes = body
        .body_mut()
        .with_config()
        .limit(256 * 1024 * 1024)
        .read_to_vec()
        .map_err(|error| error.to_string())?;
    if !verify_sha256(&bytes, &asset.sha256) {
        return Err("The downloaded file does not match its SHA-256 checksum.".to_owned());
    }
    let directory = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(ferret_core::settings::APP)
        .join("updates");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let name = Path::new(&asset.name)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
        .unwrap_or("ferret-rs-update");
    let path = directory.join(name);
    let tmp = directory.join(format!(".{name}.{}.part", std::process::id()));
    fs::write(&tmp, &bytes).map_err(|error| error.to_string())?;
    fs::rename(&tmp, &path).map_err(|error| {
        let _ = fs::remove_file(&tmp);
        error.to_string()
    })?;
    Ok(path)
}

pub fn parse_manifest(text: &str) -> Result<UpdateManifest, String> {
    let manifest: UpdateManifest =
        serde_json::from_str(text).map_err(|error| format!("Invalid update manifest: {error}"))?;
    if manifest.version.trim().is_empty() {
        return Err("The update manifest has no version.".to_owned());
    }
    Ok(manifest)
}

pub fn update_is_offered(offered: &str, current: &str) -> bool {
    version_is_newer(offered, current) && (!parse_version(current).1.is_empty() || parse_version(offered).1.is_empty())
}

pub fn version_is_newer(offered: &str, current: &str) -> bool {
    let (offered_core, offered_pre) = parse_version(offered);
    let (current_core, current_pre) = parse_version(current);
    for index in 0..offered_core.len().max(current_core.len()) {
        let left = *offered_core.get(index).unwrap_or(&0);
        let right = *current_core.get(index).unwrap_or(&0);
        if left != right {
            return left > right;
        }
    }
    match (offered_pre.is_empty(), current_pre.is_empty()) {
        (false, true) => false,
        (true, false) => true,
        (false, false) => compare_prerelease(&offered_pre, &current_pre) == Ordering::Greater,
        (true, true) => false,
    }
}

pub(crate) fn parse_version(version: &str) -> (Vec<u64>, Vec<&str>) {
    let trimmed = version.trim().trim_start_matches('v');
    let without_build = trimmed.split('+').next().unwrap_or(trimmed);
    let (core, prerelease) = match without_build.split_once('-') {
        Some((core, prerelease)) => (core, Some(prerelease)),
        None => (without_build, None),
    };
    let core = core.split('.').map(|part| part.parse::<u64>().unwrap_or(0)).collect();
    let prerelease = prerelease
        .map(|value| value.split('.').filter(|part| !part.is_empty()).collect())
        .unwrap_or_default();
    (core, prerelease)
}

fn compare_prerelease(left: &[&str], right: &[&str]) -> Ordering {
    for (left, right) in left.iter().zip(right) {
        let order = match (left.parse::<u64>(), right.parse::<u64>()) {
            (Ok(left), Ok(right)) => left.cmp(&right),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => left.cmp(right),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len())
}

pub fn is_valid_sha256_hex(expected: &str) -> bool {
    let s = expected.trim();
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn verify_sha256(bytes: &[u8], expected: &str) -> bool {
    if !is_valid_sha256_hex(expected) {
        return false;
    }
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    actual.eq_ignore_ascii_case(expected.trim())
}

pub fn validate_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.starts_with("https://")
        || trimmed.starts_with("http://127.0.0.1")
        || trimmed.starts_with("http://localhost")
    {
        Ok(())
    } else {
        Err("Update URLs must use HTTPS.".to_owned())
    }
}

fn absolute_url(manifest_url: &str, asset_url: &str) -> String {
    if asset_url.starts_with("http://") || asset_url.starts_with("https://") {
        return asset_url.to_owned();
    }
    let base = manifest_url
        .rsplit_once('/')
        .map(|(base, _)| base)
        .unwrap_or(manifest_url);
    format!("{base}/{}", asset_url.trim_start_matches('/'))
}

pub fn select_asset(manifest: &UpdateManifest) -> Option<&UpdateAsset> {
    select_asset_for_target(manifest, std::env::consts::OS, std::env::consts::ARCH)
}

pub fn select_asset_for_target<'a>(manifest: &'a UpdateManifest, os: &str, arch: &str) -> Option<&'a UpdateAsset> {
    let suffixes: &[&str] = match (os, arch) {
        ("linux", "x86_64") => &[
            "linux-x86_64.tar.gz",
            "linux-x86_64.AppImage",
            "_amd64.deb",
            ".x86_64.rpm",
            "linux-x86_64.flatpak",
        ],
        ("linux", "aarch64") => &[
            "linux-aarch64.tar.gz",
            "linux-aarch64.AppImage",
            "_arm64.deb",
            ".aarch64.rpm",
        ],
        ("windows", _) => &[
            "windows-x86_64.zip",
            "windows-x86_64.msi",
            "windows-x86_64-setup.exe",
            "windows-x86_64.exe",
        ],
        ("macos", "aarch64") => &["macos-aarch64.zip", "macos-aarch64.dmg", "macos-aarch64.pkg"],
        ("macos", "x86_64") => &["macos-x86_64.zip", "macos-x86_64.dmg", "macos-x86_64.pkg"],
        _ => return None,
    };
    suffixes
        .iter()
        .find_map(|suffix| manifest.assets.iter().find(|asset| asset.name.ends_with(suffix)))
}

/// Whether the downloaded archive can be installed automatically on this OS.
pub fn can_auto_install(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if cfg!(target_os = "linux") {
        name.ends_with(".tar.gz")
    } else if cfg!(target_os = "windows") || cfg!(target_os = "macos") {
        name.ends_with(".zip")
    } else {
        false
    }
}

pub fn install_update(path: &Path) -> Result<InstallOutcome, String> {
    if cfg!(target_os = "macos") {
        let status = Command::new("open")
            .arg(path)
            .status()
            .map_err(|e| format!("Could not open update archive: {e}"))?;
        if !status.success() {
            return Err(format!("open exited with {status}"));
        }
        return Ok(InstallOutcome {
            restart: false,
            restart_exe: None,
            message: "The update archive was extracted. Move Ferret.app to Applications and reopen it.".to_owned(),
        });
    }

    let exe = current_exe_path().map_err(|e| format!("Cannot locate running executable: {e}"))?;
    install_update_to(path, &exe)
}

pub fn install_update_to(path: &Path, exe: &Path) -> Result<InstallOutcome, String> {
    let parent = path.parent().ok_or_else(|| "Invalid update file path.".to_owned())?;
    let stage = parent.join(format!("stage-{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage).map_err(|e| format!("Cannot create staging folder: {e}"))?;

    let result = if cfg!(target_os = "linux") {
        install_linux_tarball(path, &stage, exe)
    } else if cfg!(target_os = "windows") {
        install_windows_zip(path, &stage, exe)
    } else if cfg!(target_os = "macos") {
        install_macos_zip_to(path, &stage, exe)
    } else {
        Err("Automatic installation is not supported on this platform.".to_owned())
    };
    let _ = fs::remove_dir_all(&stage);
    result
}

fn install_linux_tarball(archive: &Path, stage: &Path, exe: &Path) -> Result<InstallOutcome, String> {
    let status = Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(stage)
        .status()
        .map_err(|e| format!("Could not run tar: {e}"))?;
    if !status.success() {
        return Err(format!("tar exited with {status}"));
    }
    let new_bin = find_file_named(stage, "ferret-rs")
        .ok_or_else(|| "The update archive does not contain bin/ferret-rs.".to_owned())?;
    match replace_running_exe(exe, &new_bin) {
        Ok(()) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(exe, fs::Permissions::from_mode(0o755));
            }
            Ok(InstallOutcome {
                restart: true,
                restart_exe: Some(exe.to_path_buf()),
                message: "Update installed. Restart Ferret to use the new version.".to_owned(),
            })
        }
        Err(ReplaceError::PermissionDenied) => install_linux_elevated(exe, &new_bin),
        Err(ReplaceError::Other(msg)) => Err(msg),
    }
}

fn install_linux_elevated(exe: &Path, new_bin: &Path) -> Result<InstallOutcome, String> {
    match Command::new("pkexec")
        .args(["install", "-m", "0755", "--"])
        .arg(new_bin)
        .arg(exe)
        .status()
    {
        Ok(status) if status.success() => Ok(InstallOutcome {
            restart: true,
            restart_exe: Some(exe.to_path_buf()),
            message: "Update installed. Restart Ferret to use the new version.".to_owned(),
        }),
        Ok(status) if status.code() == Some(126) => Err("Administrator authentication was cancelled.".to_owned()),
        _ => Err(format!(
            "Administrator privileges are required to update {}. Install the .deb/.rpm package or run `sudo install -m 0755` from the extracted archive.",
            exe.display()
        )),
    }
}

fn install_windows_zip(archive: &Path, stage: &Path, exe: &Path) -> Result<InstallOutcome, String> {
    let status = Command::new("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(stage)
        .status()
        .map_err(|e| format!("Could not run tar: {e}"))?;
    if !status.success() {
        return Err(format!("tar exited with {status}"));
    }
    let new_bin = find_file_named(stage, "ferret-rs.exe")
        .ok_or_else(|| "The update archive does not contain ferret-rs.exe.".to_owned())?;
    match replace_running_exe(exe, &new_bin) {
        Ok(()) => Ok(InstallOutcome {
            restart: true,
            restart_exe: Some(exe.to_path_buf()),
            message: "Update installed. Restart Ferret to use the new version.".to_owned(),
        }),
        Err(ReplaceError::PermissionDenied) => Err(format!(
            "Administrator privileges are required to update {}. Run Ferret as Administrator or use the .msi / setup.exe installer.",
            exe.display()
        )),
        Err(ReplaceError::Other(msg)) => Err(msg),
    }
}

fn install_macos_zip_to(archive: &Path, stage: &Path, exe: &Path) -> Result<InstallOutcome, String> {
    let status = Command::new("unzip")
        .args(["-q", "-o"])
        .arg(archive)
        .arg("-d")
        .arg(stage)
        .status()
        .map_err(|e| format!("Could not run unzip: {e}"))?;
    if !status.success() {
        return Err(format!("unzip exited with {status}"));
    }
    let new_bin = find_file_named(stage, "ferret-rs")
        .ok_or_else(|| "The update archive does not contain ferret-rs.".to_owned())?;
    match replace_running_exe(exe, &new_bin) {
        Ok(()) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(exe, fs::Permissions::from_mode(0o755));
            }
            Ok(InstallOutcome {
                restart: true,
                restart_exe: Some(exe.to_path_buf()),
                message: "Update installed. Restart Ferret to use the new version.".to_owned(),
            })
        }
        Err(ReplaceError::PermissionDenied) => Err(format!("Permission denied updating {}", exe.display())),
        Err(ReplaceError::Other(msg)) => Err(msg),
    }
}

enum ReplaceError {
    PermissionDenied,
    Other(String),
}

fn replace_running_exe(exe: &Path, new_bin: &Path) -> Result<(), ReplaceError> {
    let backup = exe.with_extension("old");
    let _ = fs::remove_file(&backup);
    if let Err(e) = fs::rename(exe, &backup) {
        return Err(if e.kind() == std::io::ErrorKind::PermissionDenied {
            ReplaceError::PermissionDenied
        } else {
            ReplaceError::Other(format!("Cannot move current executable ({}): {e}", exe.display()))
        });
    }
    if let Err(e) = fs::copy(new_bin, exe) {
        let _ = fs::rename(&backup, exe);
        return Err(if e.kind() == std::io::ErrorKind::PermissionDenied {
            ReplaceError::PermissionDenied
        } else {
            ReplaceError::Other(format!("Cannot write updated executable: {e}"))
        });
    }
    Ok(())
}

fn find_file_named(dir: &Path, name: &str) -> Option<PathBuf> {
    let read = fs::read_dir(dir).ok()?;
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_file() && path.file_name().and_then(|n| n.to_str()) == Some(name) {
            return Some(path);
        }
        if path.is_dir()
            && let Some(found) = find_file_named(&path, name)
        {
            return Some(found);
        }
    }
    None
}

fn current_exe_path() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    #[cfg(unix)]
    if let Some(s) = exe.to_str()
        && let Some(stripped) = s.strip_suffix(" (deleted)")
    {
        return Ok(PathBuf::from(stripped));
    }
    Ok(exe)
}

pub fn spawn_restart(target: Option<&Path>) -> Result<(), String> {
    let fallback;
    let exe = match target {
        Some(path) => path,
        None => {
            fallback = current_exe_path().map_err(|e| format!("Cannot locate executable: {e}"))?;
            &fallback
        }
    };
    Command::new(exe)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Cannot restart Ferret: {e}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn version_comparison_and_prerelease_rules() {
        assert!(version_is_newer("0.2.0", "0.1.0"));
        assert!(version_is_newer("v0.2.0", "0.1.0"));
        assert!(version_is_newer("1.0.0", "1.0.0-rc.1"));
        assert!(!version_is_newer("1.0.0-rc.1", "1.0.0"));
        assert!(!version_is_newer("0.1.0", "0.1.0"));
        assert!(update_is_offered("0.2.0", "0.1.0"));
        assert!(!update_is_offered("0.2.0-rc.1", "0.1.0"));
        assert!(update_is_offered("0.2.0-rc.2", "0.2.0-rc.1"));
    }

    #[test]
    fn sha256_and_url_validation() {
        let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify_sha256(b"abc", digest));
        assert!(!verify_sha256(b"abcd", digest));
        assert!(!verify_sha256(b"abc", ""));
        assert!(!verify_sha256(b"abc", "not-hex"));
        assert!(validate_url("https://github.com/jigonzalez930209/ferret").is_ok());
        assert!(validate_url("http://127.0.0.1:8080/latest.json").is_ok());
        assert!(validate_url("http://example.com/latest.json").is_err());
    }

    #[test]
    fn selects_asset_for_all_targets() {
        let manifest = parse_manifest(
            r#"{
                "version": "0.2.0",
                "assets": [
                    {"name": "ferret-rs-0.2.0-linux-x86_64.tar.gz", "url": "https://x/linux.tar.gz", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"},
                    {"name": "ferret-rs-0.2.0-windows-x86_64.zip", "url": "https://x/win.zip", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"},
                    {"name": "ferret-rs-0.2.0-macos-aarch64.zip", "url": "https://x/mac-arm.zip", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"},
                    {"name": "ferret-rs-0.2.0-macos-x86_64.zip", "url": "https://x/mac-x64.zip", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"}
                ]
            }"#,
        )
        .unwrap();
        assert_eq!(
            select_asset_for_target(&manifest, "linux", "x86_64").unwrap().name,
            "ferret-rs-0.2.0-linux-x86_64.tar.gz"
        );
        assert_eq!(
            select_asset_for_target(&manifest, "windows", "x86_64").unwrap().name,
            "ferret-rs-0.2.0-windows-x86_64.zip"
        );
        assert_eq!(
            select_asset_for_target(&manifest, "macos", "aarch64").unwrap().name,
            "ferret-rs-0.2.0-macos-aarch64.zip"
        );
        assert_eq!(
            select_asset_for_target(&manifest, "macos", "x86_64").unwrap().name,
            "ferret-rs-0.2.0-macos-x86_64.zip"
        );
    }

    #[test]
    fn replace_running_exe_updates_writable_binary() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("ferret-rs");
        let new_bin = dir.path().join("ferret-rs-new");
        fs::write(&exe, b"old-bin").unwrap();
        fs::write(&new_bin, b"new-bin").unwrap();
        assert!(replace_running_exe(&exe, &new_bin).is_ok());
        assert_eq!(fs::read(&exe).unwrap(), b"new-bin");
        assert_eq!(fs::read(exe.with_extension("old")).unwrap(), b"old-bin");
    }

    #[test]
    fn install_update_to_records_restart_exe_target() {
        let dir = tempfile::tempdir().unwrap();
        let exe_name = if cfg!(target_os = "windows") {
            "ferret-rs.exe"
        } else {
            "ferret-rs"
        };
        let exe = dir.path().join(exe_name);
        fs::write(&exe, b"old-bin").unwrap();

        let payload_dir = dir.path().join("payload");
        fs::create_dir_all(&payload_dir).unwrap();
        let packaged = payload_dir.join(exe_name);
        fs::write(&packaged, b"new-bin").unwrap();

        let archive = if cfg!(target_os = "linux") {
            let p = dir.path().join("update.tar.gz");
            let status = Command::new("tar")
                .arg("-czf")
                .arg(&p)
                .arg("-C")
                .arg(&payload_dir)
                .arg(exe_name)
                .status()
                .unwrap();
            assert!(status.success());
            p
        } else if cfg!(target_os = "windows") {
            let p = dir.path().join("update.zip");
            let status = Command::new("tar")
                .arg("-a")
                .arg("-cf")
                .arg(&p)
                .arg("-C")
                .arg(&payload_dir)
                .arg(exe_name)
                .status()
                .unwrap();
            assert!(status.success());
            p
        } else {
            let p = dir.path().join("update.zip");
            let status = Command::new("zip")
                .args(["-q", "-j"])
                .arg(&p)
                .arg(&packaged)
                .status()
                .unwrap();
            assert!(status.success());
            p
        };

        let outcome = install_update_to(&archive, &exe).unwrap();
        assert!(outcome.restart);
        assert_eq!(outcome.restart_exe.as_deref(), Some(exe.as_path()));
        assert_eq!(fs::read(&exe).unwrap(), b"new-bin");
    }
}
