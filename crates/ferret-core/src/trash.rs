//! The trash of the system: what goes to it, what is in it, and bringing it back.
use std::fs;
use std::path::PathBuf;

use crate::error::Error;
use crate::i18n::tr;
use crate::ops::users_of;
use crate::trf;

/// Its files, where the trash is a folder that can be browsed. Without one, Ferret shows its list.
pub fn folder() -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    Some(dirs::data_local_dir()?.join("Trash/files"))
}

/// Moves items to the desktop trash (freedesktop spec on Linux).
pub fn put(paths: &[PathBuf]) -> Result<(), Error> {
    ::trash::delete_all(paths).map_err(|e| Error::Trash(why_not_trashed(&e, paths)))
}

/// What became of the items sent to the trash.
#[derive(Debug, Default)]
pub struct Moved {
    pub moved: Vec<PathBuf>,
    /// Still where they were, and why.
    pub left: Vec<PathBuf>,
    pub why: Option<String>,
    /// Another program has it: it can work later.
    pub in_use: bool,
}

/// [`put`], that says what was moved when not everything could be.
pub fn put_each(paths: &[PathBuf]) -> Moved {
    let there = |p: &PathBuf| fs::symlink_metadata(p).is_ok();
    let before: Vec<PathBuf> = paths.iter().filter(|p| there(p)).cloned().collect();
    let why = put(paths).err().map(|e| match e {
        Error::Trash(why) => why,
        other => other.to_string(),
    });
    let (left, moved) = match why {
        Some(_) => before.into_iter().partition(there),
        None => (Vec::new(), before),
    };
    let in_use = why.is_some() && !users_of(&left).is_empty();
    Moved {
        moved,
        left,
        why,
        in_use,
    }
}

/// In plain words. The system often gives only a number.
fn why_not_trashed(error: &::trash::Error, paths: &[PathBuf]) -> String {
    let programs = users_of(paths);
    if !programs.is_empty() {
        return trf!("it is in use by {programs}", programs = programs.join(", "));
    }
    let ::trash::Error::Os { code, .. } = error else {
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

/// One item in the trash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub original: PathBuf,
    /// Seconds since 1970.
    pub deleted: i64,
    /// Bytes for files, entries for folders.
    pub size: Option<u64>,
    pub is_dir: bool,
    item: Handle,
}

#[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
type Handle = ::trash::TrashItem;
#[cfg(not(any(target_os = "windows", all(unix, not(target_os = "macos")))))]
type Handle = ();

/// Whether the trash can be listed and restored on this system.
pub const CAN_LIST: bool = cfg!(any(target_os = "windows", all(unix, not(target_os = "macos"))));

#[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
mod system {
    use super::*;
    use ::trash::TrashItemSize;
    use ::trash::os_limited as os;

    pub fn list() -> Result<Vec<Entry>, String> {
        let mut out: Vec<Entry> = os::list()
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|item| {
                let meta = os::metadata(&item).ok();
                let (size, is_dir) = match meta.map(|m| m.size) {
                    Some(TrashItemSize::Bytes(b)) => (Some(b), false),
                    Some(TrashItemSize::Entries(n)) => (Some(n as u64), true),
                    None => (None, false),
                };
                Entry {
                    name: item.name.to_string_lossy().into_owned(),
                    original: item.original_path(),
                    deleted: item.time_deleted,
                    size,
                    is_dir,
                    item,
                }
            })
            .collect();
        out.sort_by_key(|e| std::cmp::Reverse(e.deleted));
        Ok(out)
    }

    pub fn restore(items: &[Entry]) -> Result<(), String> {
        os::restore_all(items.iter().map(|e| e.item.clone())).map_err(|e| match e {
            ::trash::Error::RestoreCollision { path, .. } => {
                trf!("{path} already exists: move it away first", path = path.display())
            }
            other => other.to_string(),
        })
    }

    pub fn purge(items: &[Entry]) -> Result<(), String> {
        os::purge_all(items.iter().map(|e| &e.item)).map_err(|e| e.to_string())
    }
}

#[cfg(not(any(target_os = "windows", all(unix, not(target_os = "macos")))))]
mod system {
    use super::*;
    pub fn list() -> Result<Vec<Entry>, String> {
        Err(tr("listing the trash is not supported on this system").into())
    }
    pub fn restore(_: &[Entry]) -> Result<(), String> {
        Err(tr("restoring from the trash is not supported on this system").into())
    }
    pub fn purge(_: &[Entry]) -> Result<(), String> {
        Err(tr("emptying the trash is not supported on this system").into())
    }
}

pub fn list() -> Result<Vec<Entry>, String> {
    system::list()
}

/// Puts items back where they were deleted from.
pub fn restore(items: &[Entry]) -> Result<(), String> {
    system::restore(items)
}

/// Deletes items from the trash for good.
pub fn purge(items: &[Entry]) -> Result<(), String> {
    system::purge(items)
}

/// Items deleted more than `days` ago (`now` in seconds since 1970).
pub fn older_than(items: &[Entry], days: u32, now: i64) -> Vec<Entry> {
    let cutoff = now - i64::from(days) * 86_400;
    items.iter().filter(|e| e.deleted < cutoff).cloned().collect()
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
        let done = put_each(&[gone.clone(), there.clone()]);
        assert!(done.why.is_some());
        assert!(!done.moved.contains(&gone), "it was not moved: it never was");
        assert_eq!(done.left.contains(&there), there.exists());
        assert_eq!(done.moved.contains(&there), !there.exists());
    }
}
