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
    trash::delete_all(paths).map_err(|e| Error::Trash(why_not_trashed(&e, paths)))
}

/// What became of the items sent to the trash.
#[derive(Debug, Default)]
pub struct Trashed {
    pub moved: Vec<PathBuf>,
    /// Still where they were, and why.
    pub left: Vec<PathBuf>,
    pub why: Option<String>,
    /// Another program has it: it can work later.
    pub in_use: bool,
}

/// [`trash`], that says what was moved when not everything could be.
pub fn trash_each(paths: &[PathBuf]) -> Trashed {
    let there = |p: &PathBuf| fs::symlink_metadata(p).is_ok();
    let before: Vec<PathBuf> = paths.iter().filter(|p| there(p)).cloned().collect();
    let why = trash(paths).err().map(|e| match e {
        Error::Trash(why) => why,
        other => other.to_string(),
    });
    let (left, moved) = match why {
        Some(_) => before.into_iter().partition(there),
        None => (Vec::new(), before),
    };
    let in_use = why.is_some() && !users_of(&left).is_empty();
    Trashed {
        moved,
        left,
        why,
        in_use,
    }
}

/// In plain words. The system often gives only a number.
fn why_not_trashed(error: &trash::Error, paths: &[PathBuf]) -> String {
    let programs = users_of(paths);
    if !programs.is_empty() {
        return trf!("it is in use by {programs}", programs = programs.join(", "));
    }
    let trash::Error::Os { code, .. } = error else {
        return error.to_string();
    };
    #[cfg(windows)]
    if let Some(known) = windows_reason(*code) {
        return known.to_owned();
    }
    log::warn!("not moved to the trash ({code:#010x}): {error}");
    tr("the system does not say why. The drive may have no trash, or another program may be using it").to_owned()
}

/// The codes of the shell of Windows (`sherrors.h`) that people meet.
#[cfg(windows)]
fn windows_reason(code: i32) -> Option<&'static str> {
    Some(match code as u32 {
        0x8027_0021 | 0x8027_0022 | 0x8007_0005 => tr("Access denied"),
        0x8027_0027 | 0x8027_0028 | 0x8007_0020 => tr("The file is in use by another program"),
        0x8027_0036 | 0x8027_003A => tr("this drive has no recycle bin"),
        0x8027_0037 => tr("it is too large for the recycle bin"),
        0x8027_0038 => tr("its path is too long for the recycle bin"),
        _ => return None,
    })
}

/// The programs that have any of these files open, or one inside of these folders. Only
/// Windows refuses to delete them, so it is only asked there.
pub fn users_of(paths: &[PathBuf]) -> Vec<String> {
    #[cfg(windows)]
    {
        const ENOUGH: usize = 500;
        let mut files = Vec::new();
        let mut folders: Vec<PathBuf> = Vec::new();
        for path in paths {
            match fs::symlink_metadata(path) {
                Ok(meta) if meta.is_dir() => folders.push(path.clone()),
                Ok(_) => files.push(path.clone()),
                Err(_) => {}
            }
        }
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                    Ok(kind) if kind.is_file() => files.push(entry.path()),
                    _ => {}
                }
            }
            if files.len() >= ENOUGH {
                break;
            }
        }
        files.truncate(ENOUGH);
        let mut names: Vec<String> = ferret_confine::drives::users_of(&files)
            .unwrap_or_default()
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        names.sort();
        names.dedup();
        names
    }
    #[cfg(not(windows))]
    {
        let _ = paths;
        Vec::new()
    }
}

/// Windows does not delete what is marked as read-only on some drives, and folders of Google
/// Drive come with that mark. It was already said to delete them.
#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false)] // Only the mark of Windows.
fn take_marks_off(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else { return };
    // Never what a link goes to.
    if meta.is_symlink() {
        return;
    }
    let mut marks = meta.permissions();
    if marks.readonly() {
        marks.set_readonly(false);
        if let Err(e) = fs::set_permissions(path, marks) {
            log::warn!("still read-only: {}: {e}", path.display());
        }
    }
    if meta.is_dir() {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            take_marks_off(&entry.path());
        }
    }
}

fn delete_one(path: &Path, folder: bool) -> std::io::Result<()> {
    let delete = || {
        if folder {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        }
    };
    let first = delete();
    #[cfg(windows)]
    if first
        .as_ref()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
    {
        take_marks_off(path);
        // A program that synchronizes the folder holds it for a moment.
        for wait in [0, 150, 500] {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            if delete().is_ok() || fs::symlink_metadata(path).is_err() {
                return Ok(());
            }
        }
    }
    first
}

/// Deletes for good. Folders recursively; symlinks themselves, never their target.
pub fn delete_permanently(paths: &[PathBuf]) -> Result<()> {
    for path in paths {
        if path.parent().is_none() {
            return Err(Error::Invalid(tr("cannot delete a filesystem root").into()));
        }
        let meta = fs::symlink_metadata(path).map_err(|e| Error::io(path, e))?;
        if let Err(e) = delete_one(path, meta.is_dir()) {
            let programs = users_of(std::slice::from_ref(path));
            if programs.is_empty() {
                return Err(Error::io(path, e));
            }
            return Err(Error::Invalid(trf!(
                "{path}: it is in use by {programs}",
                path = path.display(),
                programs = programs.join(", ")
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cannot_go_to_the_trash_is_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("never was");
        let there = dir.path().join("there.txt");
        fs::write(&there, "x").unwrap();
        // One that is not there makes the library refuse them all.
        let done = trash_each(&[gone.clone(), there.clone()]);
        assert!(done.why.is_some());
        assert!(!done.moved.contains(&gone), "it was not moved: it never was");
        assert_eq!(done.left.contains(&there), there.exists());
        assert_eq!(done.moved.contains(&there), !there.exists());
    }

    /// `FERRET_FAT` is a folder on a drive with FAT, where Windows minds the mark.
    #[cfg(windows)]
    #[test]
    fn read_only_is_deleted_for_good() {
        let on_fat = std::env::var_os("FERRET_FAT").map(PathBuf::from);
        for base in on_fat.into_iter().chain([std::env::temp_dir()]) {
            let dir = tempfile::tempdir_in(base).unwrap();
            let folder = dir.path().join("shared");
            fs::create_dir_all(folder.join("inside")).unwrap();
            let files = [folder.join("desktop.ini"), folder.join("inside").join("a.txt")];
            for f in &files {
                fs::write(f, "x").unwrap();
            }
            for p in files.iter().chain([&folder.join("inside"), &folder]) {
                let mut marks = fs::metadata(p).unwrap().permissions();
                marks.set_readonly(true);
                fs::set_permissions(p, marks).unwrap();
            }
            println!("without help on {}: {:?}", folder.display(), fs::remove_file(&files[1]));
            delete_permanently(std::slice::from_ref(&folder)).unwrap();
            assert!(!folder.exists());
        }
    }

    /// `FERRET_NO_BIN` is a folder on a drive without a recycle bin.
    #[cfg(windows)]
    #[test]
    fn without_a_bin_nothing_is_lost_and_it_is_said() {
        let Some(base) = std::env::var_os("FERRET_NO_BIN") else {
            return;
        };
        let dir = tempfile::tempdir_in(base).unwrap();
        let folder = dir.path().join("mlkk  k");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a.txt"), "x").unwrap();
        let done = trash_each(std::slice::from_ref(&folder));
        println!("without a bin: {done:?}");
        assert!(folder.join("a.txt").exists(), "deleted for good without asking");
        assert_eq!(done.left, std::slice::from_ref(&folder));
        let why = done.why.unwrap();
        assert!(!why.contains("0x"), "a number says nothing: {why}");
        delete_permanently(std::slice::from_ref(&folder)).unwrap();
        assert!(!folder.exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_file_in_use_says_who_has_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("busy");
        fs::create_dir(&folder).unwrap();
        let file = folder.join("open.txt");
        fs::write(&file, "x").unwrap();
        // Others can read it, and not delete it.
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
        let done = trash_each(std::slice::from_ref(&folder));
        println!("{done:?}");
        assert_eq!(done.left, std::slice::from_ref(&folder));
        assert!(done.in_use);
        assert!(done.why.unwrap().contains("in use by"));
        let error = delete_permanently(std::slice::from_ref(&folder))
            .unwrap_err()
            .to_string();
        assert!(error.contains("in use by"), "{error}");
        drop(held);
        delete_permanently(std::slice::from_ref(&folder)).unwrap();
    }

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
