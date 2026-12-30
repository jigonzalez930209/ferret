//! Links to files and folders: making them, and where they go.
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::i18n::tr;
use crate::ops;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It says where the other is. Windows only lets some people make them: the others get
    /// a shortcut.
    Symbolic,
    /// One more name for the same file, in the same disk.
    Hard,
}

/// A link to `target` in `dir`, with a name that is free.
pub fn make(target: &Path, dir: &Path, kind: Kind) -> Result<PathBuf> {
    let meta = fs::symlink_metadata(target).map_err(|e| Error::io(target, e))?;
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or_else(|| Error::Invalid(tr("a whole drive cannot have a link").into()))?;
    let link = ops::unique_path(dir, &name);
    match kind {
        Kind::Hard if meta.is_dir() => return Err(Error::Invalid(tr("a folder cannot have a hard link").into())),
        Kind::Hard => fs::hard_link(target, &link).map_err(|e| match e.kind() {
            std::io::ErrorKind::CrossesDevices => {
                Error::Invalid(tr("a hard link has to be in the same drive as its file").into())
            }
            _ => Error::io(&link, e),
        })?,
        Kind::Symbolic => {
            let made = crate::platform::symlink(target, &link);
            #[cfg(windows)]
            {
                // ERROR_PRIVILEGE_NOT_HELD: only administrators and developers.
                if made.as_ref().is_err_and(|e| e.raw_os_error() == Some(1314)) {
                    return shortcut(target, dir, &name);
                }
            }
            made.map_err(|e| Error::io(&link, e))?;
        }
    }
    Ok(link)
}

/// A `.lnk`, made by Windows itself.
#[cfg(windows)]
fn shortcut(target: &Path, dir: &Path, name: &str) -> Result<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let link = ops::unique_path(dir, &format!("{name}.lnk"));
    // The paths go apart from the code, so nothing in a name can be read as code.
    let script = "$ErrorActionPreference='Stop'; \
        $s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:FERRET_LINK); \
        $s.TargetPath=$env:FERRET_TARGET; $s.Save()";
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("FERRET_LINK", &link)
        .env("FERRET_TARGET", target)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| Error::io(&link, e))?;
    if out.status.success() && link.exists() {
        return Ok(link);
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(Error::Invalid(why.lines().next().unwrap_or_default().to_owned()))
}

/// Where a link or a shortcut goes, one step. It may not be there.
pub fn target(link: &Path) -> Option<PathBuf> {
    if let Ok(to) = fs::read_link(link) {
        return Some(match link.parent() {
            Some(dir) if to.is_relative() => tidy(&dir.join(to)),
            _ => to,
        });
    }
    crate::shortcut::target(link)
}

/// Without `..`, when what is before them is a real folder.
fn tidy(path: &Path) -> PathBuf {
    let whole = path
        .parent()
        .and_then(|p| fs::canonicalize(p).ok())
        .zip(path.file_name())
        .map(|(dir, name)| dir.join(name));
    whole.unwrap_or_else(|| path.to_path_buf())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn links_are_made_and_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir(root.join("there")).unwrap();
        fs::write(root.join("a.txt"), "x").unwrap();
        let (file, there) = (root.join("a.txt"), root.join("there"));

        let link = make(&file, &there, Kind::Symbolic).unwrap();
        assert_eq!((link.clone(), target(&link)), (there.join("a.txt"), Some(file.clone())));
        // Beside the original it takes another name.
        let hard = make(&file, &root, Kind::Hard).unwrap();
        assert_eq!(hard, root.join("a (2).txt"));
        fs::write(&hard, "both").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "both");
        assert_eq!(target(&hard), None);

        assert!(make(&there, &root, Kind::Hard).is_err());
        assert!(make(&root.join("none"), &there, Kind::Symbolic).is_err());
        assert!(make(Path::new("/"), &there, Kind::Symbolic).is_err());

        std::os::unix::fs::symlink("../a.txt", there.join("near")).unwrap();
        assert_eq!(target(&there.join("near")), Some(file.clone()));
        // It says where it went also when that is gone.
        fs::remove_file(&file).unwrap();
        assert_eq!(target(&link), Some(file));
    }
}
