//! Compares two folder listings by name, size and modification time.
use std::collections::BTreeMap;
use std::time::Duration;

use crate::entry::Entry;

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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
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
}
