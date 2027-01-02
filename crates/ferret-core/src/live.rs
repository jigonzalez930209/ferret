//! The indexes of names in memory, and kept up to date by what the system tells.
//!
//! While nothing tells, each search looks at the date of every folder, as before. When all
//! the folders are watched, that is not needed, and an answer takes what reading memory takes.
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime};

use crossbeam_channel::{Receiver, RecvTimeoutError};
use notify::event::ModifyKind;
use notify::{EventKind, RecursiveMode, Watcher};
use rayon::prelude::*;

use crate::fold;
use crate::index::{Folder, Index, Options, read, stamp_of};
use crate::worker::Cancel;

type Folders = HashMap<Arc<Path>, Arc<Folder>>;

/// What changes is read once nothing more has changed for this long…
const QUIET: Duration = Duration::from_millis(200);
/// …or, when it does not stop changing, each time this has passed.
const MOST: Duration = Duration::from_millis(1000);
/// How often what has changed is written to the disk.
const SAVE: Duration = Duration::from_secs(300);
/// With more changes than these at once, all is looked at again.
const MANY: usize = 5000;

#[derive(Default)]
struct State {
    index: Index,
    /// The date of the file it was read from: another window may write it too.
    date: Option<SystemTime>,
    live: bool,
}

/// One index, in memory.
#[derive(Default)]
pub(crate) struct Held {
    state: RwLock<State>,
    keeper: Mutex<Option<Keeper>>,
}

struct Keeper {
    root: PathBuf,
    exclude: Vec<String>,
    max_names: usize,
    stop: Cancel,
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

fn date_of(file: &Path) -> Option<SystemTime> {
    std::fs::metadata(file).ok()?.modified().ok()
}

/// The place of the index of `file`, without reading it.
fn place(file: &Path) -> Arc<Held> {
    static ALL: Mutex<Option<HashMap<PathBuf, Arc<Held>>>> = Mutex::new(None);
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    all.get_or_insert_default()
        .entry(file.to_path_buf())
        .or_default()
        .clone()
}

/// The index of `file`, read only when it is not in memory or another has written it.
pub(crate) fn hold(file: &Path) -> Arc<Held> {
    let held = place(file);
    let date = date_of(file);
    let mut state = held.state.write().unwrap_or_else(|e| e.into_inner());
    if !state.live && (date.is_none() || state.date != date) {
        state.index = Index::load(file).unwrap_or_default();
        state.date = date;
    }
    drop(state);
    held
}

/// How the disk is looked at.
pub(crate) struct Walk<'a> {
    pub(crate) root: &'a Path,
    pub(crate) options: &'a Options,
    /// Whether what is hidden is wanted where there is no index to complete.
    pub(crate) hidden: bool,
    pub(crate) cancel: &'a Cancel,
}

impl Held {
    /// What is known now, and whether it is all that there is.
    pub(crate) fn known(&self) -> (Folders, bool) {
        let state = self.state.read().unwrap_or_else(|e| e.into_inner());
        (state.index.folders.clone(), state.live)
    }

    fn set_live(&self, live: bool) {
        self.state.write().unwrap_or_else(|e| e.into_inner()).live = live;
    }

    pub(crate) fn save(&self, file: &Path) {
        let (folders, _) = self.known();
        if date_of(file).is_some() && !self.state.read().unwrap_or_else(|e| e.into_inner()).index.changed {
            return;
        }
        let index = Index {
            folders,
            changed: false,
        };
        match index.save(file) {
            Ok(()) => {
                let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
                state.date = date_of(file);
                state.index.changed = false;
            }
            Err(e) => log::warn!("cannot save the search index: {e}"),
        }
    }

    /// Reads the folders that have changed, beginning by `from` (with whether the index may
    /// keep each one), and forgets those below `start` that are gone. `each` is told of every
    /// folder, with what it has when it was read. Returns those that came and those that went.
    pub(crate) fn refresh(
        &self,
        walk: &Walk<'_>,
        start: &Path,
        from: Vec<(PathBuf, bool)>,
        each: &mut dyn FnMut(&Path, &Path, Option<&Folder>),
    ) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let whole = from.iter().any(|(rel, keep)| *keep && rel == start);
        let (known, _) = self.known();
        let mut kept: usize = known.values().map(|f| f.len()).sum();
        let mut alive: HashSet<PathBuf> = HashSet::new();
        let mut new: Vec<(PathBuf, Option<Arc<Folder>>)> = Vec::new();
        let mut queue = from;
        while let Some((rel, keep)) = queue.pop() {
            if walk.cancel.is_cancelled() {
                break;
            }
            let path = walk.root.join(&rel);
            let old = known.get(rel.as_path()).filter(|_| keep);
            let same = old.filter(|f| f.stamp != 0 && stamp_of(&path) == Some(f.stamp));
            let fresh = if same.is_some() {
                None
            } else {
                read(&path).map(Arc::new)
            };
            each(&rel, &path, fresh.as_deref());
            let Some(folder) = same.or(fresh.as_ref()) else {
                continue;
            };
            // The walk goes on after the limit of matches: the index must end complete.
            for name in folder.dirs() {
                let keep = keep && !crate::archive::excluded(name, &walk.options.exclude);
                // Without an index to complete, hidden folders are of no use here.
                if keep || walk.hidden || !name.starts_with('.') {
                    queue.push((rel.join(name), keep));
                }
            }
            if !keep {
                continue;
            }
            if let Some(folder) = fresh {
                let before = old.map_or(0, |f| f.len());
                if kept - before + folder.len() > walk.options.max_names {
                    // Full: this one is read from the disk every time.
                    if old.is_some() {
                        kept -= before;
                        new.push((rel, None));
                    }
                    continue;
                }
                kept = kept - before + folder.len();
                new.push((rel.clone(), Some(folder)));
            }
            alive.insert(rel);
        }
        let mut gone = Vec::new();
        if whole && !walk.cancel.is_cancelled() {
            let below = known.keys().filter(|rel| rel.starts_with(start));
            gone.extend(
                below
                    .filter(|rel| !alive.contains(&***rel))
                    .map(|rel| rel.to_path_buf()),
            );
        }
        let came = new
            .iter()
            .filter(|(rel, f)| f.is_some() && !known.contains_key(rel.as_path()));
        let came = came.map(|(rel, _)| rel.clone()).collect();
        if !new.is_empty() || !gone.is_empty() {
            let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
            let index = &mut state.index;
            for rel in &gone {
                index.folders.remove(rel.as_path());
            }
            for (rel, folder) in new {
                match folder {
                    Some(folder) => index.folders.insert(rel.into(), folder),
                    None => index.folders.remove(rel.as_path()),
                };
            }
            index.changed = true;
        }
        (came, gone)
    }
}

/// From now on, `file` is kept up to date with what the system tells of `root`. It has to
/// have been read already. Where that cannot be, searches go on looking at the disk.
pub fn keep(root: &Path, file: &Path, options: &Options) {
    let held = place(file);
    let mut keeper = held.keeper.lock().unwrap_or_else(|e| e.into_inner());
    let same = keeper
        .as_ref()
        .is_some_and(|k| k.root == root && k.exclude == options.exclude && k.max_names == options.max_names);
    if same {
        return;
    }
    let stop = Cancel::new();
    let (root, file, options) = (root.to_path_buf(), file.to_path_buf(), options.clone());
    // The old one stops here, before the new one begins.
    *keeper = Some(Keeper {
        root: root.clone(),
        exclude: options.exclude.clone(),
        max_names: options.max_names,
        stop: stop.clone(),
    });
    drop(keeper);
    held.set_live(false);
    let spawned = std::thread::Builder::new().name("ferret-live".into()).spawn(move || {
        if let Err(e) = follow(&held, &root, &file, &options, &stop) {
            log::info!("{} is looked at in each search: {e}", root.display());
        }
        // Another may have taken its place.
        if !stop.is_cancelled() {
            held.set_live(false);
        }
    });
    if let Err(e) = spawned {
        log::warn!("the index is not kept up to date: {e}");
    }
}

/// It is no longer kept up to date, nor in memory.
pub fn forget(file: &Path) {
    let held = place(file);
    *held.keeper.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *held.state.write().unwrap_or_else(|e| e.into_inner()) = State::default();
}

/// Whether `file` is up to date at every moment.
pub fn is_live(file: &Path) -> bool {
    place(file).state.read().unwrap_or_else(|e| e.into_inner()).live
}

/// How many folders may be watched. Linux has a number for all the programs of the user.
fn room() -> usize {
    if cfg!(target_os = "linux") {
        let text = std::fs::read_to_string("/proc/sys/fs/inotify/max_user_watches");
        text.ok().and_then(|t| t.trim().parse::<usize>().ok()).unwrap_or(8192) / 2
    } else {
        usize::MAX
    }
}

/// Linux watches each folder by itself; the others, all that is below one.
const EACH: bool = cfg!(target_os = "linux");

fn follow(held: &Held, root: &Path, file: &Path, options: &Options, stop: &Cancel) -> Result<(), String> {
    let (tx, rx) = crossbeam_channel::unbounded();
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = tx.send(event);
    })
    .map_err(|e| e.to_string())?;
    let mut watched: HashSet<PathBuf> = HashSet::new();
    // Where one watch covers all that is below, it is set once.
    if !EACH {
        watcher
            .watch(root, RecursiveMode::Recursive)
            .map_err(|e| e.to_string())?;
    }
    let mut watch = |came: &[PathBuf], gone: &[PathBuf]| -> Result<(), String> {
        if !EACH {
            return Ok(());
        }
        for rel in gone {
            if watched.remove(rel) {
                let _ = watcher.unwatch(&root.join(rel));
            }
        }
        for rel in came {
            if watched.len() >= room() {
                return Err("there are too many folders to watch".into());
            }
            match watcher.watch(&root.join(rel), RecursiveMode::NonRecursive) {
                Ok(()) => {
                    watched.insert(rel.clone());
                }
                // It is gone already, or is not ours to read: nothing of it is known either.
                Err(e) if matches!(e.kind, notify::ErrorKind::MaxFilesWatch) => return Err(e.to_string()),
                Err(_) => {}
            }
            if stop.is_cancelled() {
                break;
            }
        }
        Ok(())
    };
    let walk = Walk {
        root,
        options,
        hidden: false,
        cancel: stop,
    };
    let all = |held: &Held| {
        // Without those left out of the index: nobody asks for them here.
        held.refresh(&walk, Path::new(""), vec![(PathBuf::new(), true)], &mut |_, _, _| {})
    };
    hold(file);
    let folders: Vec<PathBuf> = held.known().0.keys().map(|k| k.to_path_buf()).collect();
    watch(&folders, &[])?;
    // What has changed between being read and being watched.
    let (came, gone) = all(held);
    watch(&came, &gone)?;
    if stop.is_cancelled() {
        return Ok(());
    }
    held.set_live(true);
    // What changes is told below this one on macOS.
    let told_from = crate::watch::real_path(root);
    let mut saved = Instant::now();
    while !stop.is_cancelled() {
        let Some(dirty) = next(&rx, &told_from) else {
            if saved.elapsed() > SAVE {
                held.save(file);
                saved = Instant::now();
            }
            continue;
        };
        let (came, gone) = match dirty {
            Dirty::All => all(held),
            Dirty::These(paths) => {
                let (mut came, mut gone) = (Vec::new(), Vec::new());
                for rel in paths {
                    // Those that are gone are found as gone, and the new ones are read whole.
                    let (c, g) = held.changed(&walk, &rel);
                    came.extend(c);
                    gone.extend(g);
                }
                (came, gone)
            }
        };
        watch(&came, &gone)?;
    }
    held.save(file);
    Ok(())
}

impl Held {
    /// Looks again at `rel`, that has come, gone or changed its name, and at its folder.
    fn changed(&self, walk: &Walk<'_>, rel: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let (known, _) = self.known();
        let parent = rel.parent().unwrap_or(Path::new(""));
        let nothing = (Vec::new(), Vec::new());
        // In a folder that is not in the index.
        if !known.contains_key(parent) {
            return nothing;
        }
        if let Some(folder) = read(&walk.root.join(parent)) {
            let mut state = self.state.write().unwrap_or_else(|e| e.into_inner());
            state.index.folders.insert(parent.into(), Arc::new(folder));
            state.index.changed = true;
        }
        let is_dir = std::fs::symlink_metadata(walk.root.join(rel)).is_ok_and(|m| m.is_dir());
        let out = rel
            .file_name()
            .is_some_and(|name| crate::archive::excluded(&name.to_string_lossy(), &walk.options.exclude));
        if !known.contains_key(rel) && (!is_dir || out) {
            return nothing;
        }
        // Another folder may have taken its name: what is watched is the old one.
        let below = known.keys().filter(|k| k.starts_with(rel));
        let gone: Vec<PathBuf> = below.map(|k| k.to_path_buf()).collect();
        let (_, _) = self.refresh(walk, rel, vec![(rel.to_path_buf(), true)], &mut |_, _, _| {});
        let now = self.known().0;
        let came = now.keys().filter(|k| k.starts_with(rel)).map(|k| k.to_path_buf());
        (came.collect(), gone)
    }
}

enum Dirty {
    All,
    These(BTreeSet<PathBuf>),
}

/// Waits for changes in names, and for them to rest. None now and then.
fn next(rx: &Receiver<notify::Result<notify::Event>>, root: &Path) -> Option<Dirty> {
    let mut paths = BTreeSet::new();
    let mut all = false;
    let mut first: Option<Instant> = None;
    loop {
        let wait = match first {
            None => Duration::from_millis(500),
            Some(first) => QUIET.min((first + MOST).saturating_duration_since(Instant::now())),
        };
        let event = match rx.recv_timeout(wait) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => {
                std::thread::sleep(MOST);
                break;
            }
        };
        match event {
            Ok(event) if event.need_rescan() => all = true,
            // What is inside a file does not change its name.
            Ok(event)
                if matches!(
                    event.kind,
                    EventKind::Create(_)
                        | EventKind::Remove(_)
                        | EventKind::Modify(ModifyKind::Name(_))
                        | EventKind::Any
                ) =>
            {
                let below = event.paths.iter().filter_map(|p| p.strip_prefix(root).ok());
                paths.extend(below.filter(|p| *p != Path::new("")).map(Path::to_path_buf));
            }
            Ok(_) => continue,
            Err(_) => all = true,
        }
        first.get_or_insert_with(Instant::now);
        if paths.len() > MANY {
            all = true;
        }
    }
    if all {
        return Some(Dirty::All);
    }
    (!paths.is_empty()).then_some(Dirty::These(paths))
}

/// Something with the name that was asked, and how near it is: the least, the nearest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub far: usize,
    pub path: PathBuf,
    pub is_dir: bool,
}

/// How far a folded `name` is from being what `word` asks. None when it does not have it.
pub fn far(word: &str, name: &str) -> Option<usize> {
    let at = name.find(word)?;
    let starts = name.get(..at)?.chars().next_back().is_none_or(|c| !c.is_alphanumeric());
    let kind = match () {
        () if at == 0 && name.len() == word.len() => 0,
        () if at == 0 => 1,
        () if starts => 2,
        () => 3,
    };
    Some(kind * 1000 + name.len().min(255))
}

/// The nearest to `text` among the names in memory, whatever their folder. The words may be
/// in the path, and one at least in the name. If there are none, those that are like it.
pub fn nearest(indexes: &[(PathBuf, PathBuf)], text: &str, limit: usize, cancel: &Cancel) -> Vec<Hit> {
    let words: Vec<String> = text.split_whitespace().map(fold::fold).collect();
    let Some(longest) = words.iter().max_by_key(|w| w.len()) else {
        return Vec::new();
    };
    let mut hits: Vec<Hit> = Vec::new();
    for similar in [false, true] {
        let has = |word: &str, text: &str| {
            if similar {
                fold::similar(word, text)
            } else {
                text.contains(word)
            }
        };
        for (root, file) in indexes {
            let (folders, _) = hold(file).known();
            let found = folders
                .par_iter()
                .filter(|_| !cancel.is_cancelled())
                .flat_map_iter(|(rel, folder)| {
                    let hidden = rel
                        .components()
                        .any(|c| c.as_os_str().as_encoded_bytes().starts_with(b"."));
                    let place = if words.len() > 1 {
                        fold::fold(&rel.to_string_lossy())
                    } else {
                        String::new()
                    };
                    let left: Vec<&String> = words.iter().filter(|w| !place.contains(w.as_str())).collect();
                    let may = !hidden && (similar || left.iter().all(|w| folder.folded().contains(w.as_str())));
                    let depth = rel.components().count();
                    let names = folder.names().zip(folder.folded().split('\0'));
                    let right = names
                        .take(if may { usize::MAX } else { 0 })
                        .filter_map(|((name, is_dir), low)| {
                            let mut near = None;
                            for word in &words {
                                if has(word, low) {
                                    let this = far(word, low).unwrap_or(5000);
                                    near = Some(near.map_or(this, |n: usize| n.min(this)));
                                } else if !place.contains(word.as_str()) {
                                    return None;
                                }
                            }
                            let far = near? + depth * 4 + if is_dir { 0 } else { 2 };
                            (!name.starts_with('.')).then_some((far, name, is_dir))
                        });
                    // Only the best of each folder become paths.
                    let mut best: Vec<_> = right.collect();
                    best.sort_unstable();
                    best.truncate(limit);
                    let path = root.join(rel);
                    best.into_iter().map(move |(far, name, is_dir)| Hit {
                        far,
                        path: path.join(name),
                        is_dir,
                    })
                })
                .fold(Vec::new, |mut all: Vec<Hit>, hit| {
                    all.push(hit);
                    if all.len() > limit * 8 {
                        nearest_first(&mut all, limit);
                    }
                    all
                })
                .reduce(Vec::new, |mut a, b| {
                    a.extend(b);
                    nearest_first(&mut a, limit);
                    a
                });
            hits.extend(found);
        }
        if !hits.is_empty() || longest.chars().count() < 4 {
            break;
        }
    }
    nearest_first(&mut hits, limit);
    hits
}

fn nearest_first(hits: &mut Vec<Hit>, limit: usize) {
    hits.sort_by(|a, b| a.far.cmp(&b.far).then_with(|| a.path.cmp(&b.path)));
    hits.dedup_by(|a, b| a.path == b.path);
    hits.truncate(limit);
}

#[cfg(test)]
mod tests;
