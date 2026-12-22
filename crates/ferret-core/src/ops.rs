//! Single-item file operations. Bulk copy/move lives in `ferret-copy`.
use crate::i18n::tr;
use crate::trf;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

fn validate_name(name: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
        || name.contains(':')
        || name.ends_with('.')
        || name.chars().any(char::is_control)
    {
        return Err(Error::Invalid(trf!("\"{name}\" is not a valid file name", name = name)));
    }
    let stem = name.split('.').next().unwrap_or(name);
    let upper = stem.to_ascii_uppercase();
    let reserved = matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if reserved {
        return Err(Error::Invalid(trf!("\"{name}\" is a reserved file name", name = name)));
    }
    Ok(())
}

/// `dir/name`, or `dir/name (2).ext`, `(3)`… when taken.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if fs::symlink_metadata(&first).is_err() {
        return first;
    }
    let path = Path::new(name);
    let (stem, ext) = match (
        path.file_stem().and_then(|s| s.to_str()),
        path.extension().and_then(|s| s.to_str()),
    ) {
        (Some(stem), Some(ext)) if !stem.is_empty() => (stem.to_owned(), format!(".{ext}")),
        _ => (name.to_owned(), String::new()),
    };
    (2u32..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| fs::symlink_metadata(p).is_err())
        .unwrap_or(first)
}

pub fn create_dir(parent: &Path, name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    let path = parent.join(name.trim());
    fs::create_dir(&path).map_err(|e| Error::io(&path, e))?;
    Ok(path)
}

/// Creates an empty file; fails if it exists.
pub fn create_file(parent: &Path, name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    let path = parent.join(name.trim());
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| Error::io(&path, e))?;
    Ok(path)
}

/// Renames within the same folder; refuses to overwrite.
pub fn rename(path: &Path, new_name: &str) -> Result<PathBuf> {
    validate_name(new_name)?;
    let parent = path
        .parent()
        .ok_or_else(|| Error::Invalid(tr("cannot rename the root").into()))?;
    let target = parent.join(new_name.trim());
    if target == path {
        return Ok(target);
    }
    // A case-only rename on a case-insensitive FS points at the same file: allow it.
    if fs::symlink_metadata(&target).is_ok() && !same_file(path, &target) {
        return Err(Error::Invalid(trf!(
            "\"{trim}\" already exists",
            trim = new_name.trim()
        )));
    }
    fs::rename(path, &target).map_err(|e| Error::io(path, e))?;
    Ok(target)
}

fn same_file(a: &Path, b: &Path) -> bool {
    crate::platform::same_file(a, b)
}

/// Moves items to the desktop trash (freedesktop spec on Linux).
pub fn trash(paths: &[PathBuf]) -> Result<()> {
    trash::delete_all(paths).map_err(|e| Error::Trash(e.to_string()))
}

/// Deletes for good. Folders recursively; symlinks themselves, never their target.
pub fn delete_permanently(paths: &[PathBuf]) -> Result<()> {
    for path in paths {
        if path.parent().is_none() {
            return Err(Error::Invalid(tr("cannot delete a filesystem root").into()));
        }
        let meta = fs::symlink_metadata(path).map_err(|e| Error::io(path, e))?;
        if meta.is_dir() {
            fs::remove_dir_all(path).map_err(|e| Error::io(path, e))?;
        } else {
            fs::remove_file(path).map_err(|e| Error::io(path, e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_rename_delete() {
        let dir = tempfile::tempdir().unwrap();
        let d = create_dir(dir.path(), "sub").unwrap();
        assert!(d.is_dir());
        assert!(create_dir(dir.path(), "sub").is_err());
        assert!(create_dir(dir.path(), "a/b").is_err());
        let f = create_file(&d, "x.txt").unwrap();
        assert!(create_file(&d, "x.txt").is_err());
        let r = rename(&f, "y.txt").unwrap();
        assert!(r.exists() && !f.exists());
        create_file(&d, "z.txt").unwrap();
        assert!(rename(&r, "z.txt").is_err());
        assert_eq!(unique_path(&d, "z.txt"), d.join("z (2).txt"));
        assert_eq!(unique_path(&d, "new"), d.join("new"));
        delete_permanently(std::slice::from_ref(&d)).unwrap();
        assert!(!d.exists());
    }

    #[cfg(unix)]
    #[test]
    fn delete_symlink_keeps_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("t");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep"), "1").unwrap();
        let link = dir.path().join("l");
        crate::platform::symlink(&target, &link).unwrap();
        delete_permanently(std::slice::from_ref(&link)).unwrap();
        assert!(target.join("keep").exists());
        assert!(fs::symlink_metadata(&link).is_err());
    }

    #[test]
    fn rejects_unsafe_names_and_root_deletion() {
        let dir = tempfile::tempdir().unwrap();
        for bad in [
            "", ".", "..", "a/b", "a\\b", "a\0b", "a\nb", "foo:", "bar.", "CON", "nul.txt", "lpt1",
        ] {
            assert!(create_file(dir.path(), bad).is_err(), "expected {bad:?} to be rejected");
            assert!(
                create_dir(dir.path(), bad).is_err(),
                "expected {bad:?} dir to be rejected"
            );
        }
        assert!(delete_permanently(&[PathBuf::from("/")]).is_err());
    }
}
