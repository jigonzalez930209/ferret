//! Tells what changes in the folders that are open, as the system says it.
//!
//! One thread has it all: nothing here waits for a disk in the thread of the window. Folders
//! whose system does not tell (servers, some drives) are asked for their date now and then.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use notify::event::{MetadataKind, ModifyKind};
use notify::{EventKind, RecursiveMode, Watcher};

use crate::worker::Waker;

/// It is told once nothing more has changed for this long…
const QUIET: Duration = Duration::from_millis(200);
/// …or, when it does not stop changing, each time this has passed.
const MOST: Duration = Duration::from_millis(1000);
/// How often the folders that do not tell are asked.
const ASK: Duration = Duration::from_millis(2000);
/// With more than these, reading the folder again costs less than looking at each one.
const MANY: usize = 2000;

/// Whether a drive cannot be taken out while one of its folders is watched.
pub const HOLDS_DRIVES: bool = cfg!(windows);

/// What has changed in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub folder: PathBuf,
    /// What has come, gone or changed in it. `None`: any of it, it has to be read again.
    pub paths: Option<BTreeSet<PathBuf>>,
}

impl Change {
    /// Whether `path` may have changed: the folder itself, or something in it.
    pub fn touches(&self, path: &Path) -> bool {
        self.folder == path
            || match &self.paths {
                Some(paths) => paths.contains(path),
                None => path.parent() == Some(&self.folder),
            }
    }

    /// Adds what `other`, of the same folder, says.
    pub fn join(&mut self, other: Self) {
        self.paths = match (self.paths.take(), other.paths) {
            (Some(mut a), Some(b)) => {
                a.extend(b);
                (a.len() <= MANY).then_some(a)
            }
            _ => None,
        };
    }
}

enum Msg {
    /// The folders to watch, and whether they have to be asked.
    Follow(BTreeMap<PathBuf, bool>),
    Told(notify::Result<notify::Event>),
    Date(PathBuf, Option<SystemTime>),
}

pub struct FolderWatch {
    orders: Sender<Msg>,
    changes: Receiver<Change>,
    following: BTreeMap<PathBuf, bool>,
}

impl FolderWatch {
    pub fn start(waker: Waker) -> Self {
        let (orders, inbox) = unbounded();
        let (outbox, changes) = unbounded();
        let own = orders.clone();
        let spawned = std::thread::Builder::new()
            .name("ferret-watch".into())
            .spawn(move || serve(&own, &inbox, &outbox, &waker));
        if let Err(e) = spawned {
            log::warn!("folders are not watched: {e}");
        }
        Self {
            orders,
            changes,
            following: BTreeMap::new(),
        }
    }

    /// Watches these folders and no others; `true` for those that have to be asked.
    pub fn follow(&mut self, folders: BTreeMap<PathBuf, bool>) {
        if folders != self.following {
            self.following.clone_from(&folders);
            let _ = self.orders.send(Msg::Follow(folders));
        }
    }

    /// What has changed since the last time, one for each folder.
    pub fn poll(&self) -> Vec<Change> {
        self.changes.try_iter().collect()
    }
}

/// The path without links, as macOS tells it; elsewhere, what changes is told as it was followed.
pub(crate) fn real_path(path: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    }
}

/// `path`, or what is directly in it, with the name of the folder that was followed.
fn as_followed(path: PathBuf, real: &[(PathBuf, PathBuf)]) -> PathBuf {
    for (there, followed) in real {
        if path == *there {
            return followed.clone();
        }
        if path.parent() == Some(there) {
            return path
                .file_name()
                .map_or_else(|| path.clone(), |name| followed.join(name));
        }
    }
    path
}

/// Whether what is told of a followed folder, and not of something in it, is worth reading it all.
fn tells_of_itself(kind: EventKind) -> bool {
    if cfg!(target_os = "macos") {
        // It also tells of the folder when only what is in it changes, and that is told apart.
        matches!(
            kind,
            EventKind::Remove(_)
                | EventKind::Modify(ModifyKind::Name(_) | ModifyKind::Metadata(MetadataKind::Ownership))
        )
    } else {
        !matches!(kind, EventKind::Modify(ModifyKind::Any))
    }
}

struct Waiting {
    change: Change,
    first: Instant,
    last: Instant,
}

#[derive(Default)]
struct Asked {
    date: Option<Option<SystemTime>>,
    /// Asked at, and whether it has not answered yet.
    at: Option<Instant>,
    out: bool,
}

fn serve(own: &Sender<Msg>, inbox: &Receiver<Msg>, outbox: &Sender<Change>, waker: &Waker) {
    let teller = own.clone();
    let mut system = notify::recommended_watcher(move |event| {
        let _ = teller.send(Msg::Told(event));
    })
    .inspect_err(|e| log::warn!("the system does not tell what changes: {e}"))
    .ok();
    let mut told: BTreeSet<PathBuf> = BTreeSet::new();
    // macOS names what changes by its real path, that is not always the one that was followed.
    let mut real: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut asked: HashMap<PathBuf, Asked> = HashMap::new();
    let mut waiting: HashMap<PathBuf, Waiting> = HashMap::new();
    loop {
        let now = Instant::now();
        let mut wait = Duration::from_secs(3600);
        waiting.retain(|_, w| {
            let due = (w.last + QUIET).min(w.first + MOST);
            if due <= now {
                let _ = outbox.send(w.change.clone());
                waker();
                return false;
            }
            wait = wait.min(due - now);
            true
        });
        for (folder, a) in &mut asked {
            if a.out {
                continue;
            }
            let due = a.at.map_or(now, |at| at + ASK);
            if due <= now {
                a.at = Some(now);
                a.out = true;
                // A thread for each: a server that does not answer must not stop the others.
                let (folder, own) = (folder.clone(), own.clone());
                let _ = std::thread::Builder::new().name("ferret-ask".into()).spawn(move || {
                    let date = std::fs::metadata(&folder).and_then(|m| m.modified()).ok();
                    let _ = own.send(Msg::Date(folder, date));
                });
            } else {
                wait = wait.min(due - now);
            }
        }
        let mut changed = |folder: &Path, path: Option<PathBuf>| {
            let now = Instant::now();
            let new = Change {
                folder: folder.to_path_buf(),
                paths: path.map(|p| BTreeSet::from([p])),
            };
            match waiting.get_mut(folder) {
                Some(w) => {
                    w.change.join(new);
                    w.last = now;
                }
                None => {
                    let w = Waiting {
                        change: new,
                        first: now,
                        last: now,
                    };
                    waiting.insert(folder.to_path_buf(), w);
                }
            }
        };
        match inbox.recv_timeout(wait) {
            Ok(Msg::Follow(folders)) => {
                if let Some(system) = &mut system {
                    told.retain(|f| {
                        let stays = folders.get(f) == Some(&false);
                        if !stays {
                            // It fails when the folder is gone, that is no longer watched.
                            let _ = system.unwatch(f);
                        }
                        stays
                    });
                }
                asked.retain(|f, _| folders.contains_key(f) && !told.contains(f));
                for (folder, ask) in folders {
                    if told.contains(&folder) || asked.contains_key(&folder) {
                        continue;
                    }
                    let watched = !ask
                        && system.as_mut().is_some_and(|s| {
                            s.watch(&folder, RecursiveMode::NonRecursive)
                                .inspect_err(|e| log::debug!("asked and not told, {}: {e}", folder.display()))
                                .is_ok()
                        });
                    if watched {
                        // Something may have changed between reading it and watching it.
                        let date = std::fs::metadata(&folder).and_then(|m| m.modified()).ok();
                        let just_now = date.and_then(|d| d.elapsed().ok()).is_some_and(|e| e < 2 * MOST);
                        if just_now {
                            changed(&folder, None);
                        }
                        told.insert(folder);
                    } else {
                        asked.insert(folder, Asked::default());
                    }
                }
                waiting.retain(|f, _| told.contains(f) || asked.contains_key(f));
                real = told
                    .iter()
                    .map(|f| (real_path(f), f.clone()))
                    .filter(|(r, f)| r != f)
                    .collect();
            }
            Ok(Msg::Told(Ok(event))) => {
                // Reading is not changing, and Ferret reads because of what is told here.
                let only_read = matches!(
                    event.kind,
                    EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(MetadataKind::AccessTime))
                );
                if event.need_rescan() {
                    for folder in &told {
                        changed(folder, None);
                    }
                } else if !only_read {
                    for path in event.paths {
                        let path = as_followed(path, &real);
                        if let Some(folder) = path.parent().filter(|f| told.contains(*f)) {
                            changed(folder, Some(path.clone()));
                        }
                        // The folder itself: its rights, or it is gone.
                        if told.contains(&path) && tells_of_itself(event.kind) {
                            changed(&path, None);
                        }
                    }
                }
            }
            Ok(Msg::Told(Err(e))) => {
                log::debug!("watching: {e}");
                for folder in e.paths.iter().filter(|p| told.contains(*p)) {
                    changed(folder, None);
                }
            }
            Ok(Msg::Date(folder, date)) => {
                if let Some(a) = asked.get_mut(&folder) {
                    a.out = false;
                    a.at = Some(Instant::now());
                    if a.date.replace(date).is_some_and(|before| before != date) {
                        changed(&folder, None);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            // It has a sender of its own, so this does not happen.
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn next(watch: &FolderWatch) -> Option<Change> {
        watch.changes.recv_timeout(Duration::from_secs(5)).ok()
    }

    /// A folder that was made long ago, for the watcher.
    fn old_folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        fs::File::open(dir.path()).unwrap().set_modified(old).unwrap();
        dir
    }

    #[test]
    fn what_is_told_by_its_real_path_has_the_name_that_was_followed() {
        let real = [(PathBuf::from("/private/var/a"), PathBuf::from("/var/a"))];
        let named = |p: &str| as_followed(PathBuf::from(p), &real);
        assert_eq!(named("/private/var/a"), Path::new("/var/a"));
        assert_eq!(named("/private/var/a/x.txt"), Path::new("/var/a/x.txt"));
        assert_eq!(named("/private/var/b/x.txt"), Path::new("/private/var/b/x.txt"));
    }

    #[cfg(unix)]
    #[test]
    fn it_tells_what_comes_changes_and_goes_and_not_what_is_read() {
        let dir = old_folder();
        let root = dir.path().to_path_buf();
        let mut watch = FolderWatch::start(crate::worker::noop_waker());
        watch.follow(BTreeMap::from([(root.clone(), false)]));
        std::thread::sleep(Duration::from_millis(200));
        let (a, b) = (root.join("a.txt"), root.join("b.txt"));
        fs::write(&a, "x").unwrap();
        fs::write(&b, "x").unwrap();
        let change = next(&watch).unwrap();
        assert_eq!(change.folder, root);
        assert_eq!(change.paths, Some(BTreeSet::from([a.clone(), b.clone()])));
        fs::read(&a).unwrap();
        fs::read_dir(&root).unwrap().count();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(watch.poll(), []);
        fs::write(&a, "longer").unwrap();
        fs::remove_file(&b).unwrap();
        assert_eq!(next(&watch).unwrap().paths, Some(BTreeSet::from([a, b])));
        // No longer watched.
        watch.follow(BTreeMap::new());
        std::thread::sleep(Duration::from_millis(200));
        fs::write(root.join("c.txt"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(watch.poll(), []);
    }

    #[test]
    fn one_that_does_not_tell_is_asked() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let mut watch = FolderWatch::start(crate::worker::noop_waker());
        watch.follow(BTreeMap::from([(root.clone(), true)]));
        std::thread::sleep(Duration::from_millis(500));
        fs::write(root.join("a.txt"), "x").unwrap();
        let change = next(&watch).unwrap();
        assert_eq!((change.folder, change.paths), (root, None));
    }

    #[test]
    fn one_that_never_stops_is_told_now_and_then() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let mut watch = FolderWatch::start(crate::worker::noop_waker());
        watch.follow(BTreeMap::from([(root.clone(), false)]));
        let start = Instant::now();
        let mut n = 0;
        while start.elapsed() < Duration::from_secs(3) {
            fs::write(root.join(format!("{n}.txt")), "x").unwrap();
            n += 1;
            std::thread::sleep(Duration::from_millis(5));
        }
        let told = watch.poll().len();
        assert!((2..=5).contains(&told), "told {told} times");
    }
}
