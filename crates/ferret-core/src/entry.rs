//! Directory entries: listing, sorting and filtering.
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryKind {
    Dir,
    File,
    /// A symbolic link whose target could not be resolved.
    BrokenLink,
}

/// One row of a folder listing.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub kind: EntryKind,
    pub is_symlink: bool,
    /// Bytes for files; 0 for folders.
    pub size: u64,
    /// Number of children for folders (None when unreadable or for files).
    pub items: Option<u64>,
    /// Folders: bytes of everything inside, once measured (see [`crate::dirsize`]).
    pub total: Option<u64>,
    pub modified: Option<SystemTime>,
    pub hidden: bool,
    /// Kept by a cloud service: whether its contents are here.
    pub cloud: Option<crate::cloud::State>,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Dir
    }

    /// Lower-case extension without the dot, or "".
    pub fn extension(&self) -> String {
        self.path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default()
    }

    /// Reads one entry. `count_items` counts folder children (one `read_dir`).
    pub fn from_path(path: &Path, count_items: bool) -> Result<Self> {
        let link_meta = fs::symlink_metadata(path).map_err(|e| Error::io(path, e))?;
        let is_symlink = link_meta.file_type().is_symlink();
        // A link is hidden or not by itself, whatever it goes to.
        let own_meta = Some(link_meta.clone());
        let meta = if is_symlink {
            fs::metadata(path).ok()
        } else {
            Some(link_meta)
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let (kind, size, modified) = match &meta {
            Some(m) if m.is_dir() => (EntryKind::Dir, 0, m.modified().ok()),
            Some(m) => (EntryKind::File, m.len(), m.modified().ok()),
            None => (EntryKind::BrokenLink, 0, None),
        };
        let items = if kind == EntryKind::Dir && count_items {
            fs::read_dir(path).ok().map(|it| it.count() as u64)
        } else {
            None
        };
        Ok(Self {
            hidden: crate::hidden::by_system(&name, own_meta.as_ref()) || crate::hidden::by_user(path),
            cloud: meta.as_ref().and_then(|m| crate::cloud::state(path, m)),
            name,
            path: path.to_path_buf(),
            kind,
            is_symlink,
            size,
            items,
            total: None,
            modified,
        })
    }
}

/// Lists a directory. Unreadable children are skipped (logged), the directory itself
/// must be readable.
pub fn list_dir(dir: &Path, show_hidden: bool) -> Result<Vec<Entry>> {
    list_dir_telling(dir, show_hidden, |_| {})
}

/// [`list_dir`] that says how many items it has so far, for slow disks and servers.
pub fn list_dir_telling(dir: &Path, show_hidden: bool, mut so_far: impl FnMut(usize)) -> Result<Vec<Entry>> {
    if let Some(shares) = crate::network_drives::shares(dir) {
        return Ok(shares.iter().filter_map(|s| Entry::from_path(s, false).ok()).collect());
    }
    // Counting what each folder has inside is one more question to the server for each.
    let count = !crate::remote::is_remote(dir);
    let read = fs::read_dir(dir).map_err(|e| Error::io(dir, e))?;
    let mut out = Vec::new();
    for item in read {
        let Ok(item) = item else { continue };
        let path = item.path();
        // Only Windows has attributes to look at, and there they came with the name.
        let by_system = || {
            let meta = if cfg!(windows) { item.metadata().ok() } else { None };
            crate::hidden::by_system(&item.file_name().to_string_lossy(), meta.as_ref())
        };
        if !show_hidden && (crate::hidden::by_user(&path) || by_system()) {
            continue;
        }
        match Entry::from_path(&path, count) {
            Ok(entry) => {
                out.push(entry);
                so_far(out.len());
            }
            Err(error) => log::debug!("skip {}: {error}", path.display()),
        }
    }
    Ok(out)
}

/// One item as a listing of its folder would have it: `None` when it is gone or not shown.
pub fn look(path: &Path, show_hidden: bool, count: bool) -> Option<Entry> {
    let entry = Entry::from_path(path, count).ok()?;
    (show_hidden || !entry.hidden).then_some(entry)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SortKey {
    #[default]
    Name,
    Size,
    Modified,
    Kind,
    /// By a column that a plugin fills in.
    Column(crate::columns::ColumnId),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SortDir {
    #[default]
    Asc,
    Desc,
}

/// Natural, case-insensitive comparison ("file2" < "file10").
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut a = a.chars().peekable();
    let mut b = b.chars().peekable();
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = a.peek().copied().filter(char::is_ascii_digit) {
                    na.push(c);
                    a.next();
                }
                let mut nb = String::new();
                while let Some(c) = b.peek().copied().filter(char::is_ascii_digit) {
                    nb.push(c);
                    b.next();
                }
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn entry_ord(a: &Entry, b: &Entry, key: SortKey, dir: SortDir) -> Ordering {
    let folders = b.is_dir().cmp(&a.is_dir());
    if folders != Ordering::Equal {
        return folders;
    }
    key_ord(a, b, key, dir)
}

fn key_ord(a: &Entry, b: &Entry, key: SortKey, dir: SortDir) -> Ordering {
    let ord = match key {
        SortKey::Name => Ordering::Equal,
        // Folders by their measured size, then by how many items they hold.
        SortKey::Size if a.is_dir() && b.is_dir() => a.total.cmp(&b.total).then(a.items.cmp(&b.items)),
        SortKey::Size => a.size.cmp(&b.size),
        SortKey::Modified => a.modified.cmp(&b.modified),
        SortKey::Kind => a.extension().cmp(&b.extension()),
        // See `sort_by_column`.
        SortKey::Column(_) => Ordering::Equal,
    }
    .then_with(|| natural_cmp(&a.name, &b.name));
    if dir == SortDir::Desc { ord.reverse() } else { ord }
}

/// How a listing is ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub dir: SortDir,
    pub folders_first: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            key: SortKey::Name,
            dir: SortDir::Asc,
            folders_first: true,
        }
    }
}

/// Files with nothing in the column go last, both ways.
fn sort_by_column(entries: &mut [Entry], column: crate::columns::ColumnId, sort: Sort) {
    use crate::columns::{Cell, cell, compare};
    let filled = |c: &Cell| !c.text.is_empty();
    let known: std::collections::HashMap<std::path::PathBuf, Cell> = entries
        .iter()
        .filter_map(|e| Some((e.path.clone(), cell(&e.path, column).filter(filled)?)))
        .collect();
    entries.sort_by(|a, b| {
        let folders = if sort.folders_first {
            b.is_dir().cmp(&a.is_dir())
        } else {
            Ordering::Equal
        };
        let by_column = || match (known.get(&a.path), known.get(&b.path)) {
            (Some(x), Some(y)) if sort.dir == SortDir::Desc => compare(y, x),
            (Some(x), Some(y)) => compare(x, y),
            (x, y) => y.is_some().cmp(&x.is_some()),
        };
        folders.then_with(by_column).then_with(|| natural_cmp(&a.name, &b.name))
    });
}

/// [`sort_entries`], with folders first only when asked.
pub fn sort_with(entries: &mut [Entry], sort: Sort) {
    use rayon::slice::ParallelSliceMut as _;
    if let SortKey::Column(column) = sort.key {
        return sort_by_column(entries, column, sort);
    }
    if sort.folders_first {
        return sort_entries(entries, sort.key, sort.dir);
    }
    let cmp = |a: &Entry, b: &Entry| key_ord(a, b, sort.key, sort.dir);
    if entries.len() >= 4_096 {
        entries.par_sort_by(cmp);
    } else {
        entries.sort_by(cmp);
    }
}

/// Folders first, then by key; ties broken by name.
///
/// Large folders sort in parallel so a 100k listing does not stall the window.
pub fn sort_entries(entries: &mut [Entry], key: SortKey, dir: SortDir) {
    use rayon::slice::ParallelSliceMut as _;
    let cmp = |a: &Entry, b: &Entry| entry_ord(a, b, key, dir);
    if entries.len() >= 4_096 {
        entries.par_sort_by(cmp);
    } else {
        entries.sort_by(cmp);
    }
}

/// Indices of entries whose name contains `query` (case-insensitive). Empty → all.
pub fn filter_entries(entries: &[Entry], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| q.is_empty() || e.name.to_lowercase().contains(&q))
        .map(|(i, _)| i)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["file10", "File2", "file1", "a"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["a", "file1", "File2", "file10"]);
    }

    #[test]
    fn folders_mix_with_files_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("m")).unwrap();
        for n in ["a", "z"] {
            fs::write(dir.path().join(n), "").unwrap();
        }
        let mut entries = list_dir(dir.path(), false).unwrap();
        let mut order = |sort| {
            sort_with(&mut entries, sort);
            entries.iter().map(|e| e.name.clone()).collect::<String>()
        };
        let mixed = Sort {
            folders_first: false,
            ..Sort::default()
        };
        assert_eq!(order(Sort::default()), "maz");
        assert_eq!(order(mixed), "amz");
        assert_eq!(
            order(Sort {
                dir: SortDir::Desc,
                ..mixed
            }),
            "zma"
        );
    }

    #[test]
    fn list_sort_filter() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("zdir")).unwrap();
        fs::write(dir.path().join("zdir/x"), "x").unwrap();
        fs::write(dir.path().join("b.txt"), "hello").unwrap();
        fs::write(dir.path().join("a.rs"), "hi").unwrap();
        fs::write(dir.path().join(".hidden"), "").unwrap();
        let mut entries = list_dir(dir.path(), false).unwrap();
        assert_eq!(entries.len(), 3);
        sort_entries(&mut entries, SortKey::Name, SortDir::Asc);
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["zdir", "a.rs", "b.txt"]);
        assert_eq!(entries[0].items, Some(1));
        sort_entries(&mut entries, SortKey::Size, SortDir::Desc);
        assert_eq!(entries[1].name, "b.txt");
        assert_eq!(filter_entries(&entries, "RS"), vec![2]);
        assert_eq!(list_dir(dir.path(), true).unwrap().len(), 4);
    }

    fn fake(name: &str) -> Entry {
        Entry {
            name: name.to_owned(),
            path: PathBuf::from(name),
            kind: EntryKind::File,
            is_symlink: false,
            size: 1,
            items: None,
            total: None,
            modified: None,
            hidden: false,
            cloud: None,
        }
    }

    #[test]
    fn sorting_one_hundred_thousand_names_stays_ordered_and_quick() {
        let mut entries: Vec<Entry> = (0..100_000).rev().map(|i| fake(&format!("file{i:06}"))).collect();
        let start = std::time::Instant::now();
        sort_entries(&mut entries, SortKey::Name, SortDir::Asc);
        let took = start.elapsed();
        assert!(took < std::time::Duration::from_secs(2), "sort took {took:?}");
        assert_eq!(entries.first().map(|e| e.name.as_str()), Some("file000000"));
        assert_eq!(entries.last().map(|e| e.name.as_str()), Some("file099999"));
        let found = filter_entries(&entries, "file00001");
        assert!(!found.is_empty());
    }
}
