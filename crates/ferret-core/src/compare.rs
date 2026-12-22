//! Compares two folder listings by name, size and modification time.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::entry::Entry;
use crate::worker::Cancel;

/// How an entry of the left listing relates to the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diff {
    /// Only in the left folder.
    OnlyLeft,
    /// Only in the right folder.
    OnlyRight,
    /// In both; the left one was modified later.
    LeftNewer,
    /// In both; the right one was modified later.
    RightNewer,
    /// In both with different sizes (and no clear newer side).
    SizeDiffers,
    Same,
}

/// Modification times closer than this count as equal (file systems round differently).
const MTIME_SLACK: Duration = Duration::from_secs(2);

/// Compares `left` and `right` by name. Folders only compare by presence.
pub fn compare(left: &[Entry], right: &[Entry]) -> Vec<(String, Diff)> {
    let right_by_name: BTreeMap<&str, &Entry> = right.iter().map(|e| (e.name.as_str(), e)).collect();
    let left_names: BTreeMap<&str, &Entry> = left.iter().map(|e| (e.name.as_str(), e)).collect();
    let mut out = Vec::new();
    for l in left {
        let diff = match right_by_name.get(l.name.as_str()) {
            None => Diff::OnlyLeft,
            Some(r) if l.is_dir() || r.is_dir() => Diff::Same,
            Some(r) => match (l.modified, r.modified) {
                (Some(a), Some(b)) if a > b + MTIME_SLACK => Diff::LeftNewer,
                (Some(a), Some(b)) if b > a + MTIME_SLACK => Diff::RightNewer,
                _ if l.size != r.size => Diff::SizeDiffers,
                _ => Diff::Same,
            },
        };
        out.push((l.name.clone(), diff));
    }
    for r in right {
        if !left_names.contains_key(r.name.as_str()) {
            out.push((r.name.clone(), Diff::OnlyRight));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// What would make the right folder hold everything the left one has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreePlan {
    /// Missing or older on the right, relative to both folders. A folder missing on the
    /// right is one item.
    pub copy: Vec<PathBuf>,
    pub bytes: u64,
    /// Only on the right.
    pub extra: Vec<PathBuf>,
    /// Newer on the right: left as they are.
    pub newer_there: Vec<PathBuf>,
}

impl TreePlan {
    /// The items directly in the left folder that hold something to copy.
    pub fn roots(&self) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = self
            .copy
            .iter()
            .filter_map(|p| p.components().next().map(|c| PathBuf::from(c.as_os_str())))
            .collect();
        roots.dedup();
        roots
    }
}

/// Compares two folders with everything below them. Links are not followed.
pub fn tree(left: &Path, right: &Path, cancel: &Cancel) -> std::io::Result<TreePlan> {
    let mut plan = TreePlan::default();
    let mut queue = vec![PathBuf::new()];
    while let Some(dir) = queue.pop() {
        if cancel.is_cancelled() {
            break;
        }
        let here = crate::entry::list_dir(&left.join(&dir), true).map_err(std::io::Error::other)?;
        let there = crate::entry::list_dir(&right.join(&dir), true).map_err(std::io::Error::other)?;
        let kinds: BTreeMap<&str, (bool, u64)> = here
            .iter()
            .map(|e| (e.name.as_str(), (e.is_dir() && !e.is_symlink, e.size)))
            .collect();
        for (name, diff) in compare(&here, &there) {
            let path = dir.join(&name);
            let (folder, size) = kinds.get(name.as_str()).copied().unwrap_or_default();
            match diff {
                Diff::OnlyLeft | Diff::LeftNewer => {
                    plan.bytes += if folder {
                        crate::cleanup::size_of(&left.join(&path), cancel)
                    } else {
                        size
                    };
                    plan.copy.push(path);
                }
                Diff::OnlyRight => plan.extra.push(path),
                Diff::RightNewer | Diff::SizeDiffers => plan.newer_there.push(path),
                Diff::Same if folder && right.join(&path).is_dir() => queue.push(path),
                Diff::Same => {}
            }
        }
    }
    plan.copy.sort();
    plan.extra.sort();
    plan.newer_there.sort();
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::SystemTime;

    use super::*;
    use crate::entry::EntryKind;

    fn file(name: &str, size: u64, age_secs: u64) -> Entry {
        Entry {
            name: name.into(),
            path: PathBuf::from(name),
            kind: EntryKind::File,
            is_symlink: false,
            size,
            items: None,
            total: None,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age_secs)),
            hidden: false,
            cloud: None,
        }
    }

    #[test]
    fn classifies_every_case() {
        let left = [
            file("a", 1, 0),
            file("b", 1, 100),
            file("c", 1, 0),
            file("d", 1, 0),
            file("same", 5, 0),
        ];
        let right = [
            file("b", 1, 0),
            file("c", 1, 100),
            file("d", 9, 0),
            file("e", 1, 0),
            file("same", 5, 1),
        ];
        let got: BTreeMap<_, _> = compare(&left, &right).into_iter().collect();
        assert_eq!(got["a"], Diff::OnlyLeft);
        assert_eq!(got["b"], Diff::RightNewer);
        assert_eq!(got["c"], Diff::LeftNewer);
        assert_eq!(got["d"], Diff::SizeDiffers);
        assert_eq!(got["e"], Diff::OnlyRight);
        assert_eq!(got["same"], Diff::Same, "1 s apart is within the slack");
    }

    #[test]
    fn trees_plan_only_what_is_missing_or_older() {
        let dir = tempfile::tempdir().unwrap();
        let (l, r) = (dir.path().join("l"), dir.path().join("r"));
        for d in [l.join("sub/new"), r.join("sub"), r.join("old")] {
            fs::create_dir_all(d).unwrap();
        }
        let put = |path: PathBuf, age: u64| {
            fs::write(&path, "x").unwrap();
            let time = SystemTime::now() - Duration::from_secs(age);
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(time)
                .unwrap();
        };
        put(l.join("sub/new/a"), 0);
        put(l.join("sub/b"), 0);
        put(r.join("sub/b"), 1000);
        put(l.join("sub/c"), 1000);
        put(r.join("sub/c"), 0);
        let plan = tree(&l, &r, &Cancel::new()).unwrap();
        assert_eq!(plan.copy, [PathBuf::from("sub/b"), PathBuf::from("sub/new")]);
        assert_eq!(plan.roots(), [PathBuf::from("sub")]);
        assert_eq!(plan.extra, [PathBuf::from("old")]);
        assert_eq!(plan.newer_there, [PathBuf::from("sub/c")]);
        assert_eq!(plan.bytes, 2);
    }
}
