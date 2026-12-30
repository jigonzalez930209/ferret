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
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rayon::prelude::*;

use crate::entry::Entry;
use crate::facts::Facts;
use crate::query::Query;
use crate::search::{Request, SearchMsg};
use crate::worker::{Cancel, Emitter};

const MAGIC: &str = "ferret-index-1";
/// A folder read this soon after it changed may change again within the same instant.
const RACY: Duration = Duration::from_secs(2);
/// Files opened at the same time.
const AT_ONCE: usize = 64;

/// What a folder has. The names are one text, which takes less memory and is looked through
/// faster: a search among a million is a search in some tens of megabytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Folder {
    /// Nanoseconds since 1970; 0 = read it again next time.
    pub(crate) stamp: u128,
    count: usize,
    /// How many are folders. They go first.
    dirs: usize,
    names: Box<str>,
    /// As [`crate::fold::fold`] leaves them, when that is not the same.
    folded: Option<Box<str>>,
}

impl Folder {
    fn new(stamp: u128, mut names: Vec<(String, bool)>) -> Self {
        names.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let joined = names.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join("\0");
        let folded = crate::fold::fold(&joined);
        Self {
            stamp,
            count: names.len(),
            dirs: names.iter().filter(|(_, is_dir)| *is_dir).count(),
            folded: (folded != joined).then(|| folded.into()),
            names: joined.into(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.count
    }

    /// Each name, and whether it is a folder.
    pub(crate) fn names(&self) -> impl Iterator<Item = (&str, bool)> {
        let split = self.names.split('\0').take(self.count).enumerate();
        split.map(|(i, name)| (name, i < self.dirs))
    }

    pub(crate) fn dirs(&self) -> impl Iterator<Item = &str> {
        self.names.split('\0').take(self.dirs)
    }

    /// The names, folded and in the same order.
    pub(crate) fn folded(&self) -> &str {
        self.folded.as_deref().unwrap_or(&self.names)
    }
}

/// How to build an index.
#[derive(Clone, Debug)]
pub struct Options {
    /// Names not kept in the index (`node_modules`, `*.tmp`).
    pub exclude: Vec<String>,
    /// The most names to keep.
    pub max_names: usize,
    /// Keep also what is inside the files, to look there quickly.
    pub contents: bool,
}

/// The names below one folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    /// By path relative to the root, "" for the root itself.
    pub(crate) folders: HashMap<Arc<Path>, Arc<Folder>>,
    /// It is not as it was saved.
    pub(crate) changed: bool,
}

impl Index {
    pub fn names(&self) -> usize {
        self.folders.values().map(|f| f.len()).sum()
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
            folders.insert(Path::new(path).into(), Arc::new(Folder::new(stamp, names)));
        }
        Some(Self {
            folders,
            changed: false,
        })
    }

    /// Written aside and renamed, readable only by the user.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let dir = file.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(dir)?;
        let mut out = io::BufWriter::new(tempfile::NamedTempFile::new_in(dir)?);
        write!(out, "{MAGIC}")?;
        for (path, folder) in &self.folders {
            let Some(path) = path.to_str() else { continue };
            write!(out, "\0/{path}\0{}\0{}", folder.stamp, folder.len())?;
            for (name, is_dir) in folder.names() {
                write!(out, "\0{}{name}", if is_dir { 'd' } else { 'f' })?;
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

/// What is inside those files, next to their names.
pub fn facts_for(index: &Path) -> PathBuf {
    index.with_extension("inside")
}

/// The folder with the indexes.
pub fn default_dir() -> Option<PathBuf> {
    Some(crate::settings::cache_dir()?.join("index"))
}

pub(crate) fn stamp_of(path: &Path) -> Option<u128> {
    let time = fs::symlink_metadata(path).ok()?.modified().ok()?;
    Some(time.duration_since(UNIX_EPOCH).ok()?.as_nanos())
}

/// The folder as it is on disk, and whether every name could be kept.
pub(crate) fn read(path: &Path) -> Option<Folder> {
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
    Some(Folder::new(if whole && settled { before } else { 0 }, names))
}

/// Tests names and sends what matches, each path once.
struct Finder<'a> {
    query: Query,
    request: &'a Request<'a>,
    now: SystemTime,
    out: &'a Emitter<SearchMsg>,
    sent: HashSet<PathBuf>,
    found: usize,
    batch: Vec<Entry>,
    /// Those that have to be opened, some at the same time.
    to_open: Vec<Entry>,
    facts: Option<Arc<Facts>>,
    cancel: &'a Cancel,
    last: Instant,
    visited: u64,
}

impl Finder<'_> {
    fn full(&self) -> bool {
        self.found >= self.request.limit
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
        {
            self.sent.insert(path);
            if self.query.reads_content() {
                self.to_open.push(entry);
                if self.to_open.len() >= AT_ONCE {
                    self.open();
                }
            } else {
                self.found += 1;
                self.batch.push(entry);
            }
        }
        self.flush(false);
    }

    /// Looks inside those that wait for it.
    fn open(&mut self) {
        let entries = std::mem::take(&mut self.to_open);
        let (query, facts, cancel) = (&self.query, self.facts.as_deref(), self.cancel);
        let look = |entry: Entry| {
            let line = if cancel.is_cancelled() {
                None
            } else {
                query.look_inside(&entry, facts)
            };
            line.map(|line| (entry, line))
        };
        let right: Vec<_> = entries.into_par_iter().filter_map(look).collect();
        let mut lines = Vec::new();
        for (entry, line) in right.into_iter().take(self.request.limit.saturating_sub(self.found)) {
            self.found += 1;
            lines.extend(line.map(|l| (entry.path.clone(), l)));
            self.batch.push(entry);
        }
        if !lines.is_empty() {
            self.out.send(SearchMsg::Lines(lines));
        }
    }

    fn flush(&mut self, force: bool) {
        if force && !self.to_open.is_empty() {
            self.open();
        }
        if force || self.last.elapsed() >= Duration::from_millis(80) {
            self.last = Instant::now();
            if !self.batch.is_empty() {
                self.out.send(SearchMsg::Found(std::mem::take(&mut self.batch)));
            }
            self.out.send(SearchMsg::Progress(self.visited));
        }
    }
}

/// Reads what is new in the folders of the index: texts, and measures of pictures and videos.
/// Slowly: with a single thread, and resting.
fn learn(root: &Path, index: &Index, facts: &Facts, cancel: &Cancel) {
    for (rel, folder) in &index.folders {
        for (name, _) in folder.names().filter(|(_, is_dir)| !is_dir) {
            if cancel.is_cancelled() {
                return facts.flush();
            }
            let Ok(entry) = Entry::from_path(&root.join(rel).join(name), false) else {
                continue;
            };
            let since = Instant::now();
            // Something in the cloud would be brought here.
            if entry.is_symlink || entry.cloud.is_some() {
                continue;
            }
            if crate::query::media_kind(&entry.path).is_some() {
                facts.measures(&entry);
            } else if crate::query::may_be_text(&entry) && facts.may_contain(&entry, &[]).is_none() {
                let text = crate::query::read_text(&entry).map(|t| t.to_lowercase());
                facts.learn_text(&entry, text.as_deref());
            }
            let took = since.elapsed();
            if took > Duration::from_millis(1) {
                std::thread::sleep(took.min(Duration::from_millis(200)));
            }
        }
    }
    facts.flush();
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
    let held = crate::live::hold(file);
    let (known, live) = held.known();
    let mut finder = Finder {
        query: Query::parse(request.query),
        request,
        now: SystemTime::now(),
        out,
        sent: HashSet::new(),
        found: 0,
        batch: Vec::new(),
        to_open: Vec::new(),
        facts: options.contents.then(|| Facts::open(&facts_for(file))),
        cancel,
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
    let here: Vec<_> = known.iter().filter(|(rel, _)| below(rel)).collect();
    if !finder.query.is_empty() {
        let mut rest = &here[..];
        let mut size = 256;
        while !rest.is_empty() {
            let some;
            (some, rest) = rest.split_at(size.min(rest.len()));
            // The first ones are seen soon, and what is rare is looked for in large pieces.
            size *= 4;
            if cancel.is_cancelled() || finder.full() {
                break;
            }
            let query = &finder.query;
            let named: Vec<(&Arc<Path>, &str)> = some
                .par_iter()
                .filter(|(_, folder)| query.may_be_among(folder.folded()))
                .flat_map_iter(|&(rel, folder)| {
                    let right = folder.names().filter(|(name, _)| query.matches_name(name));
                    right.map(move |(name, _)| (rel, name))
                })
                .collect();
            for (rel, name) in named {
                finder.test(&root.join(rel), name);
            }
        }
    }
    finder.flush(true);

    // Then what changed since; and when the system tells what changes, only what is not known.
    let from = if live && finder.query.is_empty() {
        Vec::new()
    } else if live {
        let unknown = |rel: &Path, name: &str| Some(rel.join(name)).filter(|p| !known.contains_key(p.as_path()));
        here.par_iter()
            .flat_map_iter(|(rel, folder)| folder.dirs().filter_map(|name| unknown(rel, name)))
            .map(|rel| (rel, false))
            .collect()
    } else {
        vec![(start.to_path_buf(), true)]
    };
    let walk = crate::live::Walk {
        root,
        options,
        hidden: request.show_hidden,
        cancel,
    };
    held.refresh(&walk, start, from, &mut |rel, path, fresh| {
        finder.visited += 1;
        finder.flush(false);
        if let Some(folder) = fresh.filter(|_| shown(rel)) {
            for (name, _) in folder.names() {
                finder.test(path, name);
            }
        }
    });
    finder.flush(true);
    if cancel.is_cancelled() {
        return;
    }
    if !live {
        held.save(file);
    }
    if finder.sent.is_empty() && !finder.query.is_empty() {
        let (known, _) = held.known();
        let query = &finder.query;
        let like: Vec<PathBuf> = known
            .par_iter()
            .filter(|(rel, _)| below(rel))
            .flat_map_iter(|(rel, folder)| {
                let like = folder.names().filter(|(name, _)| query.like_name(name));
                like.map(move |(name, _)| root.join(rel).join(name))
            })
            .take_any(crate::search::MOST_SIMILAR)
            .collect();
        crate::search::send_similar(like, query, request, out, cancel);
    }
    // Only when nobody waits for an answer.
    if finder.query.is_empty()
        && let Some(facts) = &finder.facts
    {
        let folders = held.known().0;
        learn(
            root,
            &Index {
                folders,
                changed: false,
            },
            facts,
            cancel,
        );
    }
    out.send(SearchMsg::Done);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker;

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
                contents: true,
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
    fn looks_inside_what_it_knows_and_what_has_changed() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, file) = (tmp.path().join("r"), tmp.path().join("index/x.names"));
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(root.join("one.txt"), "green Kiwi").unwrap();
        fs::write(root.join("a/two.txt"), "red apple").unwrap();
        image::RgbImage::new(40, 30).save(root.join("a/p.png")).unwrap();
        // Nobody asks: it only learns.
        assert!(find(&root, &root, &file, "", 1000).is_empty());
        let facts = Facts::open(&facts_for(&file));
        let known = |f: &str| {
            // With the separator of the system, as the search writes them.
            let path = root.join(f.split('/').collect::<PathBuf>());
            facts.may_contain(&Entry::from_path(&path, false).unwrap(), &["kiwi".into()])
        };
        assert_eq!((known("one.txt"), known("a/two.txt")), (Some(true), Some(false)));
        assert_eq!(find(&root, &root, &file, "content:kiwi", 1000), ["one.txt"]);
        assert_eq!(find(&root, &root, &file, "width:>30", 1000), ["p.png"]);
        fs::write(root.join("a/two.txt"), "two kiwis, not an apple").unwrap();
        assert_eq!(find(&root, &root, &file, "content:kiwi", 1000), ["one.txt", "two.txt"]);
        assert_eq!(
            find(&root, &root, &file, "content:kiwi content:apple", 1000),
            ["two.txt"]
        );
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
