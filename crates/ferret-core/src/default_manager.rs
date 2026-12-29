//! Ferret as the program that opens the folders of a Linux desktop.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::i18n::tr;

const DESKTOP: &str = "ferret-rs.desktop";
const FOLDER: &str = "inode/directory";

fn ask(tool: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new(tool)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Where the desktop looks for programs.
fn data_dirs() -> Vec<PathBuf> {
    let system = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let system = if system.is_empty() {
        "/usr/local/share:/usr/share".to_owned()
    } else {
        system
    };
    let shared = system.split(':').filter(|s| !s.is_empty()).map(PathBuf::from);
    dirs::data_dir().into_iter().chain(shared).collect()
}

/// Whether folders are opened with Ferret already.
pub fn is_default() -> bool {
    ask(Path::new("xdg-mime"), &["query", "default", FOLDER]).is_ok_and(|now| now == DESKTOP)
}

/// Opens the folders with Ferret from now on.
pub fn make_default() -> Result<(), String> {
    make_with(Path::new("xdg-mime"), &data_dirs())
}

fn make_with(tool: &Path, dirs: &[PathBuf]) -> Result<(), String> {
    // Without its entry the desktop would be left with no program for the folders.
    if !dirs.iter().any(|d| d.join("applications").join(DESKTOP).is_file()) {
        return Err(tr("Install Ferret first (.deb, .rpm or AUR): this copy is not in the menu of programs.").into());
    }
    ask(tool, &["default", DESKTOP, FOLDER])?;
    let now = ask(tool, &["query", "default", FOLDER])?;
    if now == DESKTOP {
        Ok(())
    } else {
        Err(tr("The desktop kept its own file manager.").into())
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn asks_the_desktop_only_when_ferret_is_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let tool = tmp.path().join("xdg-mime");
        let kept = tmp.path().join("kept");
        let script = format!(
            "#!/bin/sh\nif [ \"$1\" = default ]; then echo \"$2\" > '{0}'; else cat '{0}'; fi\n",
            kept.display()
        );
        std::fs::write(&tool, script).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let dirs = [tmp.path().join("share")];
        assert!(make_with(&tool, &dirs).is_err());
        assert!(!kept.exists(), "nothing was changed");
        std::fs::create_dir_all(dirs[0].join("applications")).unwrap();
        std::fs::write(dirs[0].join("applications").join(DESKTOP), "").unwrap();
        make_with(&tool, &dirs).unwrap();
        assert_eq!(std::fs::read_to_string(kept).unwrap().trim(), DESKTOP);
    }
}
