//! What keeps an update from leaving anyone without Ferret: the signature of the
//! manifest, a trial run of the new program before it replaces the old one, and the way
//! back when the new one does not start.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Ed25519 public key of the releases, in hexadecimal. Anything else = releases are not
/// signed yet. Made by `scripts/update-key.sh`.
const RELEASE_KEY: &str = include_str!("../../../packaging/update-key.pub");

/// The same for the plugin catalog (`plugins.json.sig`), kept by the plugin repository.
const PLUGIN_KEY: &str = include_str!("../../../packaging/plugin-key.pub");

const MARKER: &str = "update-pending";
/// Starts that may fail before going back.
const TRIES: u32 = 2;

/// The key the manifest must be signed with, if releases are signed.
pub fn release_key() -> Option<Vec<u8>> {
    from_hex(RELEASE_KEY).filter(|k| k.len() == 32)
}

/// The key the plugin catalog must be signed with, if it is signed.
pub fn plugin_key() -> Option<Vec<u8>> {
    from_hex(PLUGIN_KEY).filter(|k| k.len() == 32)
}

/// The key of somebody else, as it is written.
pub fn public_key(text: &str) -> Option<Vec<u8>> {
    from_hex(text).filter(|k| k.len() == 32)
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// Checks the signature (hexadecimal) of a manifest.
pub fn verify_signature(manifest: &str, signature: &str, key: &[u8]) -> Result<(), String> {
    let bad = || tr("The update is not signed by the Ferret project, so it was not used.").to_owned();
    let signature = from_hex(signature).ok_or_else(bad)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(manifest.as_bytes(), &signature)
        .map_err(|_| bad())
}

/// Runs a new program with `--version`: a broken download or one for another system
/// fails here, before anything is replaced.
pub fn probe(program: &Path) -> Result<(), String> {
    let mut command = Command::new(program);
    command
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    ferret_core::platform::hide_console(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        // Temporary folders where nothing may run: it cannot be tried there.
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Ok(()),
        Err(e) => {
            return Err(trf!(
                "The new version does not run here ({e}). Nothing was changed.",
                e = e
            ));
        }
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                return Err(trf!(
                    "The new version does not run here ({status}). Nothing was changed.",
                    status = status
                ));
            }
            Ok(None) if start.elapsed() < Duration::from_secs(20) => std::thread::sleep(Duration::from_millis(30)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(tr("The new version did not answer. Nothing was changed.").to_owned());
            }
        }
    }
}

/// Where the replaced program is kept.
pub fn backup_of(exe: &Path) -> PathBuf {
    exe.with_extension("old")
}

/// Puts the previous program back; the current one takes its place as the backup.
pub fn rollback(exe: &Path) -> Result<(), String> {
    let backup = backup_of(exe);
    if !backup.is_file() {
        return Err(tr("The previous version is no longer here.").to_owned());
    }
    let aside = exe.with_extension("new");
    let explain = |e: std::io::Error| trf!("Cannot put the previous version back: {e}", e = e);
    let _ = fs::remove_file(&aside);
    fs::rename(exe, &aside).map_err(explain)?;
    if let Err(e) = fs::rename(&backup, exe) {
        let _ = fs::rename(&aside, exe);
        return Err(explain(e));
    }
    let _ = fs::rename(&aside, &backup);
    Ok(())
}

/// Notes in the settings folder that a new version has not started yet.
pub fn note_installed(dir: &Path) {
    if let Err(e) = fs::write(dir.join(MARKER), "0") {
        log::warn!("update: cannot note the installation: {e}");
    }
}

/// Counts a start after an update. True when the new version failed to start before and
/// the previous one was put back: start that instead.
pub fn on_start(dir: &Path, exe: &Path) -> bool {
    let marker = dir.join(MARKER);
    let Ok(text) = fs::read_to_string(&marker) else {
        return false;
    };
    let failed: u32 = text.trim().parse().unwrap_or(0);
    if failed < TRIES {
        let _ = fs::write(&marker, (failed + 1).to_string());
        return false;
    }
    let _ = fs::remove_file(&marker);
    match rollback(exe) {
        Ok(()) => true,
        Err(e) => {
            log::error!("update: {e}");
            false
        }
    }
}

/// The window is up: the new version works.
pub fn started_well(dir: &Path) {
    let _ = fs::remove_file(dir.join(MARKER));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use ring::signature::KeyPair as _;

    #[test]
    fn only_the_right_key_signs() {
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let signature = hex(pair.sign(b"{\"version\":\"1\"}").as_ref());
        let key = pair.public_key().as_ref();
        assert!(verify_signature("{\"version\":\"1\"}", &signature, key).is_ok());
        assert!(verify_signature("{\"version\":\"2\"}", &signature, key).is_err());
        assert!(verify_signature("{\"version\":\"1\"}", &signature, &[1; 32]).is_err());
        assert!(verify_signature("{\"version\":\"1\"}", "", key).is_err());
        assert!(from_hex("zz").is_none() && from_hex("añb").is_none());
    }

    /// A typo in `packaging/*.pub` would turn signing off without a word: the files
    /// hold either `unsigned` or a valid 32-byte Ed25519 key, nothing else.
    #[test]
    fn shipped_keys_are_unsigned_or_valid() {
        for (name, text, key) in [
            ("update-key.pub", RELEASE_KEY, release_key()),
            ("plugin-key.pub", PLUGIN_KEY, plugin_key()),
        ] {
            let text = text.trim();
            assert!(
                text == "unsigned" || key.is_some(),
                "packaging/{name} is neither `unsigned` nor a 64-digit hexadecimal key"
            );
            if text == "unsigned" {
                assert!(key.is_none());
            }
        }
        assert!(from_hex("unsigned").is_none());
        assert_eq!(from_hex(" 0aff\n"), Some(vec![0x0a, 0xff]));
    }

    /// The `.sig` files come from the release workflow with a final newline.
    #[test]
    fn signatures_with_spaces_around_still_verify() {
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[9; 32]).unwrap();
        let body = "{\"plugins\":[]}";
        let signature: String = pair
            .sign(body.as_bytes())
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let key = pair.public_key().as_ref();
        assert!(verify_signature(body, &format!("{signature}\n"), key).is_ok());
        assert!(
            verify_signature(&format!("{body} "), &signature, key).is_err(),
            "tampered body"
        );
        let mut flipped = signature.clone().into_bytes();
        flipped[0] = if flipped[0] == b'0' { b'1' } else { b'0' };
        assert!(verify_signature(body, &String::from_utf8(flipped).unwrap(), key).is_err());
    }

    #[test]
    fn goes_back_after_failed_starts() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("ferret-rs");
        fs::write(&exe, "new").unwrap();
        fs::write(backup_of(&exe), "previous").unwrap();
        assert!(!on_start(dir.path(), &exe), "no update pending");
        note_installed(dir.path());
        assert!(!on_start(dir.path(), &exe));
        assert!(!on_start(dir.path(), &exe));
        assert!(on_start(dir.path(), &exe));
        assert_eq!(fs::read_to_string(&exe).unwrap(), "previous");
        assert_eq!(fs::read_to_string(backup_of(&exe)).unwrap(), "new");
        assert!(!on_start(dir.path(), &exe), "only once");
        note_installed(dir.path());
        started_well(dir.path());
        assert!(!on_start(dir.path(), &exe));
        fs::remove_file(backup_of(&exe)).unwrap();
        assert!(rollback(&exe).is_err());
        assert!(exe.is_file());
    }

    #[test]
    fn a_program_that_does_not_run_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join(if cfg!(windows) { "bad.exe" } else { "bad" });
        fs::write(&bad, [0u8; 64]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&bad, fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(probe(&bad).is_err());
        assert!(probe(&dir.path().join("missing")).is_err());
    }
}
