//! File names of chosen folders, kept on disk so searching there answers at once.
//!
//! The index is only a head start: every search also looks at the date of each folder
//! and reads again those that changed, so nothing is missing and nothing is stale. What
//! is left out of the index (excluded names, folders past the size limit) is searched on
//! disk as always.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::entry::Entry;
use crate::query::Query;
use crate::search::{Request, SearchMsg};
use crate::worker::{Cancel, Emitter};

const MAGIC: &str = "ferret-index-1";
/// A folder read this soon after it changed may change again within the same instant.
const RACY: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Folder {
    /// Nanoseconds since 1970; 0 = read it again next time.
    stamp: u128,
    /// Names, and whether they are folders.
    names: Vec<(String, bool)>,
}

/// How to build an index.
#[derive(Clone, Debug)]
pub struct Options {
    /// Names not kept in the index (`node_modules`, `*.tmp`).
    pub exclude: Vec<String>,
    /// The most names to keep.
    pub max_names: usize,
}

/// The names below one folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    /// By path relative to the root, "" for the root itself.
    folders: HashMap<PathBuf, Folder>,
}

impl Index {
    pub fn names(&self) -> usize {
        self.folders.values().map(|f| f.names.len()).sum()
    }

    pub fn load(file: &Path) -> Option<Self> {
        let text = fs::read_to_string(file).ok()?;
        let mut parts = text.split('\0');
        if parts.next()? != MAGIC {
            return None;
        }
        let mut folders = HashMap::new();
        while let Some(path) = parts.next().filter(|p| *p != "end") {
            let path = path.strip_prefix('/')?;
            let stamp = parts.next()?.parse().ok()?;
            let count: usize = parts.next()?.parse().ok()?;
            let mut names = Vec::with_capacity(count.min(1 << 16));
            for _ in 0..count {
                let name = parts.next()?;
                let (kind, name) = name.split_at_checked(1)?;
                names.push((name.to_owned(), kind == "d"));
            }
            folders.insert(PathBuf::from(path), Folder { stamp, names });
        }
        Some(Self { folders })
    }

    /// Written aside and renamed, readable only by the user.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let dir = file.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(dir)?;
        let mut out = io::BufWriter::new(tempfile::NamedTempFile::new_in(dir)?);
        write!(out, "{MAGIC}")?;
        for (path, folder) in &self.folders {
            let Some(path) = path.to_str() else { continue };
            write!(out, "\0/{path}\0{}\0{}", folder.stamp, folder.names.len())?;
            for (name, is_dir) in &folder.names {
                write!(out, "\0{}{name}", if *is_dir { 'd' } else { 'f' })?;
            }
        }
        write!(out, "\0end")?;
        let temp = out.into_inner().map_err(|e| e.into_error())?;
        temp.persist(file).map_err(|e| e.error)?;
        Ok(())
    }
}

/// Where the index of `root` lives inside `dir`.
pub fn file_for(dir: &Path, root: &Path) -> PathBuf {
    let key = blake3::hash(root.as_os_str().as_encoded_bytes()).to_hex();
    dir.join(format!("{}.names", &key.as_str()[..24]))
}

/// The folder with the indexes.
pub fn default_dir() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join(crate::settings::APP).join("index"))
}

fn stamp_of(path: &Path) -> Option<u128> {
    let time = fs::symlink_metadata(path).ok()?.modified().ok()?;
    Some(time.duration_since(UNIX_EPOCH).ok()?.as_nanos())
}

/// The folder as it is on disk, and whether every name could be kept.
fn read(path: &Path) -> Option<Folder> {
    let before = stamp_of(path).unwrap_or(0);
    let mut names = Vec::new();
    let mut whole = true;
    for item in fs::read_dir(path).ok()?.flatten() {
        let is_dir = item.file_type().is_ok_and(|t| t.is_dir());
        match item.file_name().into_string() {
            Ok(name) => names.push((name, is_dir)),
            Err(_) => whole = false,
        }
    }
    let settled = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .is_ok_and(|now| now.as_nanos() > before + RACY.as_nanos());
    names.sort_unstable();
    Some(Folder {
        stamp: if whole && settled { before } else { 0 },
        names,
    })
}

/// Tests names and sends what matches, each path once.
struct Finder<'a> {
    query: Query,
    request: &'a Request<'a>,
    now: SystemTime,
    out: &'a Emitter<SearchMsg>,
    sent: HashSet<PathBuf>,
    batch: Vec<Entry>,
    last: Instant,
    visited: u64,
}

impl Finder<'_> {
    fn full(&self) -> bool {
        self.sent.len() >= self.request.limit
    }

    fn test(&mut self, folder: &Path, name: &str) {
        if self.full() || self.query.is_empty() || !self.query.matches_name(name) {
            return;
        }
        let path = folder.join(name);
        if self.sent.contains(&path) {
            return;
        }
        if let Ok(entry) = Entry::from_path(&path, false)
            && (self.request.show_hidden
                || !entry.hidden && !crate::hidden::by_user_below(&entry.path, self.request.root))
            && self.query.matches(&entry, self.now, &*self.request.label_of)
            && self.query.matches_content(&entry)
        {
            self.sent.insert(path);
            self.batch.push(entry);
        }
        self.flush(false);
    }

    fn flush(&mut self, force: bool) {
        if force || self.last.elapsed() >= Duration::from_millis(80) {
            self.last = Instant::now();
            if !self.batch.is_empty() {
                self.out.send(SearchMsg::Found(std::mem::take(&mut self.batch)));
            }
            self.out.send(SearchMsg::Progress(self.visited));
        }
    }
}

/// Searches `request.root`, which is `root` or below it, and leaves the index in `file`
/// up to date. With an empty query it only updates the index.
pub fn search(
    root: &Path,
    file: &Path,
    options: &Options,
    request: &Request<'_>,
    out: &Emitter<SearchMsg>,
    cancel: &Cancel,
) {
    let Ok(start) = request.root.strip_prefix(root) else {
        return crate::search::search(request, out, cancel);
    };
    let mut index = Index::load(file).unwrap_or_default();
    let mut finder = Finder {
        query: Query::parse(request.query),
        request,
        now: SystemTime::now(),
        out,
        sent: HashSet::new(),
        batch: Vec::new(),
        last: Instant::now(),
        visited: 0,
    };
    let shown = |rel: &Path| {
        request.show_hidden
            || !rel
                .components()
                .any(|c| c.as_os_str().as_encoded_bytes().starts_with(b"."))
    };
    let below = |rel: &Path| rel.strip_prefix(start).is_ok_and(shown);

    // At once, from what is known.
    for (rel, folder) in index.folders.iter().filter(|(rel, _)| below(rel)) {
        if cancel.is_cancelled() || finder.full() {
            break;
        }
        let path = root.join(rel);
        for (name, _) in &folder.names {
            finder.test(&path, name);
        }
    }
    finder.flush(true);

    // Then what changed since.
    let mut kept = index.names();
    let mut alive: HashSet<PathBuf> = HashSet::new();
    let mut changed = false;
    // Whether each folder is one the index may keep.
    let mut queue = vec![(start.to_path_buf(), true)];
    while let Some((rel, keep)) = queue.pop() {
        if cancel.is_cancelled() {
            break;
        }
        finder.visited += 1;
        finder.flush(false);
        let path = root.join(&rel);
        let known = index
            .folders
            .get(&rel)
            .filter(|f| keep && f.stamp != 0 && stamp_of(&path) == Some(f.stamp));
        let fresh = if known.is_some() { None } else { read(&path) };
        let Some(folder) = known.or(fresh.as_ref()) else {
            continue;
        };
        if fresh.is_some() && shown(&rel) {
            for (name, _) in &folder.names {
                finder.test(&path, name);
            }
        }
        // The walk goes on after the limit of matches: the index must end complete.
        for (name, _) in folder.names.iter().filter(|(_, is_dir)| *is_dir) {
            let keep = keep && !crate::archive::excluded(name, &options.exclude);
            // Without an index to complete, hidden folders are of no use here.
            if keep || request.show_hidden || !name.starts_with('.') {
                queue.push((rel.join(name), keep));
            }
        }
        if !keep {
            continue;
        }
        if let Some(folder) = fresh {
            let old = index.folders.get(&rel).map_or(0, |f| f.names.len());
            if kept - old + folder.names.len() > options.max_names {
                // Full: this one is read from the disk every time.
                if index.folders.remove(&rel).is_some() {
                    kept -= old;
                    changed = true;
                }
                continue;
            }
            kept = kept - old + folder.names.len();
            changed = true;
            index.folders.insert(rel.clone(), folder);
        }
        alive.insert(rel);
    }
    finder.flush(true);
    if cancel.is_cancelled() {
        return;
    }
    let before = index.folders.len();
    index
        .folders
        .retain(|rel, _| !rel.starts_with(start) || alive.contains(rel));
    if (changed || index.folders.len() != before)
        && let Err(e) = index.save(file)
    {
        log::warn!("cannot save the search index: {e}");
    }
    out.send(SearchMsg::Done);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker;
    use std::sync::Arc;

    fn find(root: &Path, at: &Path, file: &Path, query: &str, max: usize) -> Vec<String> {
        let (root, at, file, query) = (
            root.to_path_buf(),
            at.to_path_buf(),
            file.to_path_buf(),
            query.to_owned(),
        );
        let job = worker::spawn("index", worker::noop_waker(), move |out, cancel| {
            let request = Request {
                root: &at,
                query: &query,
                show_hidden: false,
                gitignore: false,
                limit: 1000,
                label_of: Arc::new(|_| None),
            };
            let options = Options {
                exclude: vec!["skip".into()],
                max_names: max,
            };
            search(&root, &file, &options, &request, out, cancel);
        });
        let mut names: Vec<String> = job
            .rx
            .iter()
            .filter_map(|m| match m {
                SearchMsg::Found(entries) => Some(entries),
                _ => None,
            })
            .flatten()
            .map(|e| e.name)
            .collect();
        names.sort();
        names
    }

    #[test]
    fn always_agrees_with_the_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("r");
        let file = tmp.path().join("index/x.names");
        for d in ["a/b", "skip/deep", ".cache"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        for f in ["note1", "a/note2", "a/b/note3", "skip/deep/note4", ".cache/note5"] {
            fs::write(root.join(f), "x").unwrap();
        }
        let all = ["note1", "note2", "note3", "note4"];
        assert_eq!(find(&root, &root, &file, "note", 1000), all, "first time");
        let index = Index::load(&file).unwrap();
        assert!(!index.folders.contains_key(Path::new("skip")));
        assert!(index.folders.contains_key(Path::new(".cache")));
        assert_eq!(find(&root, &root, &file, "note", 1000), all, "from the index");

        fs::remove_file(root.join("note1")).unwrap();
        fs::rename(root.join("a/b"), root.join("c")).unwrap();
        fs::write(root.join("c/note6"), "x").unwrap();
        assert_eq!(
            find(&root, &root, &file, "note", 1000),
            ["note2", "note3", "note4", "note6"]
        );
        assert!(!Index::load(&file).unwrap().folders.contains_key(Path::new("a/b")));
        assert_eq!(find(&root, &root.join("c"), &file, "note", 1000), ["note3", "note6"]);

        // A tiny limit loses speed, not results.
        assert_eq!(
            find(&root, &root, &file, "note", 2),
            ["note2", "note3", "note4", "note6"]
        );
        assert!(Index::load(&file).unwrap().names() <= 9);
        fs::write(&file, "ferret-index-1\0/x\0y").unwrap();
        assert!(Index::load(&file).is_none(), "a damaged file is ignored");
        assert_eq!(find(&root, &root, &file, "note6", 1000), ["note6"]);
    }
}
