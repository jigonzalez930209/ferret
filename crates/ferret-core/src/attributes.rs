//! Permissions, owner and dates of many files at once.
use crate::i18n::tr;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::worker::{Cancel, Emitter};

/// What to change. Everything left at its default stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// Permission bits to turn on and off.
    pub set: u32,
    pub clear: u32,
    pub read_only: Option<bool>,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
    pub modified: Option<SystemTime>,
    pub accessed: Option<SystemTime>,
    /// Also everything inside the folders.
    pub recursive: bool,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        let same = Self {
            recursive: self.recursive,
            ..Self::default()
        };
        *self == same
    }

    /// The permission bits after the change. Turning on "execute" in a whole tree only
    /// makes sense for folders and for files that already are programs.
    fn mode(&self, now: u32, is_dir: bool, inside: bool) -> u32 {
        let mut set = self.set;
        if inside && !is_dir && now & 0o111 == 0 {
            set &= !0o111;
        }
        (now & !self.clear) | set
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    /// Items done so far.
    Progress(u64),
    Done {
        changed: u64,
        errors: Vec<(PathBuf, String)>,
    },
}

/// Applies `change` to `paths`. Links are never followed.
pub fn apply(paths: &[PathBuf], change: &Change, out: &Emitter<Msg>, cancel: &Cancel) {
    let mut errors = Vec::new();
    let mut changed = 0;
    let mut queue: Vec<(PathBuf, bool)> = paths.iter().rev().map(|p| (p.clone(), false)).collect();
    while let Some((path, inside)) = queue.pop() {
        if cancel.is_cancelled() {
            break;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            errors.push((path, tr("it is not there any more").into()));
            continue;
        };
        if meta.is_symlink() {
            continue;
        }
        // Read before the change: it may take away the right to list the folder.
        if change.recursive && meta.is_dir() {
            match std::fs::read_dir(&path) {
                Ok(list) => queue.extend(list.flatten().map(|e| (e.path(), true))),
                Err(e) => errors.push((path.clone(), e.to_string())),
            }
        }
        match one(&path, &meta, change, inside) {
            Ok(()) => changed += 1,
            Err(e) => errors.push((path, e.to_string())),
        }
        if changed % 256 == 0 {
            out.send(Msg::Progress(changed));
        }
    }
    out.send(Msg::Done { changed, errors });
}

fn one(path: &Path, meta: &std::fs::Metadata, change: &Change, inside: bool) -> std::io::Result<()> {
    if change.modified.is_some() || change.accessed.is_some() {
        let mut times = std::fs::FileTimes::new();
        if let Some(t) = change.modified {
            times = times.set_modified(t);
        }
        if let Some(t) = change.accessed {
            times = times.set_accessed(t);
        }
        crate::platform::open_for_times(path)?.set_times(times)?;
    }
    if change.uid.is_some() || change.gid.is_some() {
        crate::platform::set_owner(path, change.uid, change.gid)?;
    }
    if change.set | change.clear != 0 {
        let now = crate::platform::mode(meta);
        let new = change.mode(now, meta.is_dir(), inside);
        if new != now {
            crate::platform::set_mode(path, new)?;
        }
    }
    if let Some(read_only) = change.read_only {
        let mut permissions = std::fs::symlink_metadata(path)?.permissions();
        if permissions.readonly() != read_only {
            if cfg!(windows) {
                permissions.set_readonly(read_only);
                std::fs::set_permissions(path, permissions)?;
            } else {
                let now = crate::platform::mode(&std::fs::symlink_metadata(path)?);
                // Only the owner gets writing back, never everyone.
                let new = if read_only { now & !0o222 } else { now | 0o200 };
                crate::platform::set_mode(path, new)?;
            }
        }
    }
    Ok(())
}

/// "2026-12-22 09:30" or "2026-12-22", local time.
pub fn parse_time(text: &str) -> Option<SystemTime> {
    let text = text.trim();
    let full = if text.contains([':', 'T']) {
        text.replace(' ', "T")
    } else {
        format!("{text}T00:00")
    };
    let when: jiff::civil::DateTime = full.parse().ok()?;
    let at = jiff::tz::TimeZone::system().to_timestamp(when).ok()?;
    let seconds = std::time::Duration::from_secs(at.as_second().unsigned_abs());
    if at.as_second() < 0 {
        SystemTime::UNIX_EPOCH.checked_sub(seconds)
    } else {
        SystemTime::UNIX_EPOCH.checked_add(seconds)
    }
}

/// The number of a user or group: written as such, or looked up by name.
pub fn find_id(name: &str, group: bool) -> Option<u32> {
    let name = name.trim();
    if let Ok(id) = name.parse() {
        return Some(id);
    }
    let text = std::fs::read_to_string(if group { "/etc/group" } else { "/etc/passwd" }).ok()?;
    text.lines().find_map(|line| {
        let mut parts = line.split(':');
        (parts.next()? == name).then(|| parts.nth(1)?.parse().ok()).flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::{noop_waker, spawn};
    use std::fs;

    fn run(paths: Vec<PathBuf>, change: Change) -> (u64, Vec<(PathBuf, String)>) {
        let job = spawn("attributes", noop_waker(), move |out, cancel| {
            apply(&paths, &change, out, cancel)
        });
        job.rx
            .iter()
            .find_map(|m| match m {
                Msg::Done { changed, errors } => Some((changed, errors)),
                Msg::Progress(_) => None,
            })
            .unwrap()
    }

    #[test]
    fn dates_and_read_only_in_a_tree() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        let file = dir.path().join("sub/a");
        fs::write(&file, "a").unwrap();
        let when = parse_time("2020-02-03 04:05").unwrap();
        let change = Change {
            modified: Some(when),
            read_only: Some(true),
            recursive: true,
            ..Default::default()
        };
        assert!(!change.is_empty());
        let (changed, errors) = run(vec![file.clone(), dir.path().join("none")], change);
        assert_eq!((changed, errors.len()), (1, 1));
        let meta = fs::metadata(&file).unwrap();
        assert_eq!(meta.modified().unwrap(), when);
        assert!(meta.permissions().readonly());
        run(
            vec![file.clone()],
            Change {
                read_only: Some(false),
                ..Default::default()
            },
        );
        fs::write(&file, "b").unwrap();
        assert!(parse_time("tomorrow").is_none() && parse_time("2020-13-01").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn modes_in_a_tree_keep_documents_from_becoming_programs() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("doc"), "a").unwrap();
        fs::write(sub.join("tool"), "a").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", sub.join("link")).unwrap();
        fs::set_permissions(sub.join("doc"), fs::Permissions::from_mode(0o600)).unwrap();
        fs::set_permissions(sub.join("tool"), fs::Permissions::from_mode(0o700)).unwrap();
        let change = Change {
            set: 0o055,
            clear: 0o002,
            recursive: true,
            ..Default::default()
        };
        let (changed, errors) = run(vec![sub.clone()], change);
        assert_eq!((changed, errors.len()), (3, 0), "the link is left alone");
        let mode = |n: &str| fs::metadata(sub.join(n)).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode("doc"), mode("tool")), (0o644, 0o755));
        assert_eq!(find_id("root", false), Some(0));
        assert_eq!(find_id("1234", true), Some(1234));
    }
}
