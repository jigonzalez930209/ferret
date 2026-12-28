//! Folder sizes for the views, measured on one background thread.
//!
//! The thread owns the [`SizeIndex`] (the database of folder records), so measuring a
//! folder again is cheap: only folders that changed are read. On top of that, this
//! side keeps what it learnt in memory for the session:
//!
//! - each folder's totals, and which sub-folders it has (for the map);
//! - which roots were measured and when, so going back to a folder does not measure it
//!   again for [`FRESH`] unless something was changed through Ferret ([`Sizes::forget`]).
//!
//! What is left out ([`Sizes::set_exclusions`]) is left out everywhere sizes are shown.
//!
//! Only the newest request matters: asking for another folder cancels the one being
//! measured (its records read so far are kept), so browsing never waits behind an old
//! walk.
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use ferret_core::dirsize::{Measure, SizeIndex, Totals};
use ferret_core::usage::{Exclusions, Rules};
use ferret_core::worker::Waker;

/// A measured root is not measured again for this long (unless forgotten).
pub const FRESH: Duration = Duration::from_secs(60);

/// What is known about a folder's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeState {
    Known(Totals),
    /// Being measured (or waiting to be).
    Measuring,
    Unknown,
}

struct Request {
    root: PathBuf,
    depth: usize,
    force: bool,
    rules: Arc<Rules>,
    generation: u64,
}

struct Reply {
    generation: u64,
    what: Answer,
}

enum Answer {
    Found {
        path: PathBuf,
        parent: Option<PathBuf>,
        totals: Totals,
    },
    Done {
        root: PathBuf,
        depth: usize,
        complete: bool,
    },
}

pub struct Sizes {
    requests: Sender<Request>,
    replies: Receiver<Reply>,
    generation: Arc<AtomicU64>,
    /// Cleared by the thread when the database could not be opened.
    persistent: Arc<AtomicBool>,
    known: HashMap<PathBuf, Totals>,
    children: HashMap<PathBuf, Vec<PathBuf>>,
    /// Roots measured, to which depth and when.
    measured: HashMap<PathBuf, (usize, Instant)>,
    /// Roots asked for and not finished.
    running: HashSet<PathBuf>,
    /// The patterns left out, and the same ready to use.
    patterns: Vec<String>,
    rules: Arc<Rules>,
    /// Answers to requests older than this were measured with other rules.
    valid_from: u64,
}

impl Sizes {
    /// Starts the measuring thread over the index at `index_path` (no path: nothing is
    /// remembered between runs). The thread opens the index too: that can take seconds
    /// (a big file, a busy disk, a repair after a crash) and the window must not wait.
    pub fn start(index_path: Option<PathBuf>, waker: Waker) -> Self {
        let persistent = index_path.is_some();
        let open = move || match &index_path {
            Some(path) => SizeIndex::open(path),
            None => SizeIndex::in_memory(),
        };
        Self::start_with(open, persistent, waker)
    }

    fn start_with(open: impl FnOnce() -> SizeIndex + Send + 'static, persistent: bool, waker: Waker) -> Self {
        let (requests, inbox) = unbounded::<Request>();
        let (outbox, replies) = unbounded::<Reply>();
        let generation = Arc::new(AtomicU64::new(0));
        let persistent = Arc::new(AtomicBool::new(persistent));
        let opened = persistent.clone();
        let current = generation.clone();
        let spawned = std::thread::Builder::new().name("ferret-sizes".into()).spawn(move || {
            let index = open();
            opened.store(index.is_persistent(), Ordering::SeqCst);
            serve(&index, &inbox, &outbox, &current, &waker);
        });
        if let Err(error) = spawned {
            log::warn!("folder sizes disabled: {error}");
        }
        Self {
            requests,
            replies,
            generation,
            persistent,
            known: HashMap::new(),
            children: HashMap::new(),
            measured: HashMap::new(),
            running: HashSet::new(),
            patterns: Vec::new(),
            rules: Arc::default(),
            valid_from: 0,
        }
    }

    /// Leaves out what matches `patterns` from now on. When they are not the ones in use,
    /// everything known is dropped and the answer is true: measure again.
    pub fn set_exclusions(&mut self, patterns: &[String]) -> bool {
        if self.patterns == patterns {
            return false;
        }
        self.patterns = patterns.to_vec();
        let exclusions = Exclusions {
            patterns: self.patterns.clone(),
            one_filesystem: true,
        };
        self.rules = Arc::new(exclusions.rules());
        // Stops what is being measured; its answers no longer count.
        self.valid_from = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.known.clear();
        self.children.clear();
        self.measured.clear();
        self.running.clear();
        true
    }

    /// What is left out while looking inside `dir`.
    pub fn rules_inside(&self, dir: &Path) -> Rules {
        self.rules.inside(dir)
    }

    /// Whether sizes are remembered between runs. Assumed until the thread has tried to
    /// open the database.
    pub fn is_persistent(&self) -> bool {
        self.persistent.load(Ordering::SeqCst)
    }

    /// Measures `root` reporting folders `depth` levels below it, unless that was done
    /// recently. Cancels any other measure. `force` reads every folder again.
    pub fn measure(&mut self, root: &Path, depth: usize, force: bool) {
        let recent = self
            .measured
            .get(root)
            .is_some_and(|(d, at)| *d >= depth && at.elapsed() < FRESH);
        if !force && (recent || self.running.contains(root)) {
            return;
        }
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.running.clear();
        self.running.insert(root.to_path_buf());
        if force {
            self.known.retain(|p, _| !p.starts_with(root));
        }
        let _ = self.requests.send(Request {
            root: root.to_path_buf(),
            depth,
            force,
            rules: self.rules.clone(),
            generation,
        });
    }

    /// Something changed through Ferret (copy, move, delete, rename…): measure again
    /// when asked. The values stay shown until the new ones arrive.
    pub fn forget(&mut self) {
        self.measured.clear();
    }

    /// Applies the thread's results. Returns the roots that finished, completely.
    pub fn poll(&mut self) -> (bool, Vec<PathBuf>) {
        let mut changed = false;
        let mut finished = Vec::new();
        for reply in self.replies.try_iter() {
            if reply.generation < self.valid_from {
                continue;
            }
            changed = true;
            match reply.what {
                Answer::Found { path, parent, totals } => {
                    if let Some(parent) = parent {
                        let list = self.children.entry(parent).or_default();
                        if !list.contains(&path) {
                            list.push(path.clone());
                        }
                    }
                    self.known.insert(path, totals);
                }
                Answer::Done { root, depth, complete } => {
                    self.running.remove(&root);
                    if complete {
                        self.measured.insert(root.clone(), (depth, Instant::now()));
                        finished.push(root);
                    }
                }
            }
        }
        (changed, finished)
    }

    pub fn state(&self, path: &Path) -> SizeState {
        if let Some(t) = self.known.get(path) {
            return SizeState::Known(*t);
        }
        if self.running.iter().any(|root| path.starts_with(root)) {
            SizeState::Measuring
        } else {
            SizeState::Unknown
        }
    }

    pub fn totals(&self, path: &Path) -> Option<Totals> {
        self.known.get(path).copied()
    }

    /// Whether `path` (or a folder above it) is being measured.
    pub fn is_measuring(&self, path: &Path) -> bool {
        self.running
            .iter()
            .any(|root| path.starts_with(root) || root.starts_with(path))
    }

    /// Whether the folder a tab shows is being measured.
    pub fn is_measuring_dir(&self, tab: &crate::tab::Tab) -> bool {
        tab.location.dir().is_some_and(|d| self.running.contains(d))
    }

    pub fn busy(&self) -> bool {
        !self.running.is_empty()
    }

    /// Sub-folders of `path` seen while measuring, with their totals.
    pub fn subfolders(&self, path: &Path) -> Vec<(PathBuf, Totals)> {
        self.children
            .get(path)
            .map(|list| {
                list.iter()
                    .filter_map(|p| self.known.get(p).map(|t| (p.clone(), *t)))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The measuring thread: newest request first, older ones dropped.
fn serve(index: &SizeIndex, inbox: &Receiver<Request>, outbox: &Sender<Reply>, current: &AtomicU64, waker: &Waker) {
    let mut queue: VecDeque<Request> = VecDeque::new();
    loop {
        if queue.is_empty() {
            match inbox.recv() {
                Ok(request) => queue.push_back(request),
                Err(_) => return,
            }
        }
        queue.extend(inbox.try_iter());
        let newest = current.load(Ordering::SeqCst);
        // Requests that are no longer the newest are answered as unfinished.
        for old in queue.iter().filter(|r| r.generation < newest) {
            let _ = outbox.send(Reply {
                generation: old.generation,
                what: Answer::Done {
                    root: old.root.clone(),
                    depth: old.depth,
                    complete: false,
                },
            });
        }
        queue.retain(|r| r.generation >= newest);
        let Some(request) = queue.pop_front() else { continue };
        let generation = request.generation;
        let cancelled = || current.load(Ordering::SeqCst) != generation;
        let mut last_wake = Instant::now();
        let how = Measure {
            report_depth: request.depth,
            force: request.force,
            rules: Some(&request.rules),
        };
        let result = index.measure(&request.root, how, &cancelled, &mut |found| {
            let _ = outbox.send(Reply {
                generation,
                what: Answer::Found {
                    path: found.path.to_path_buf(),
                    parent: found.parent.map(Path::to_path_buf),
                    totals: found.totals,
                },
            });
            // Wake the window at most every 50 ms: a folder with thousands of
            // sub-folders must not cause thousands of repaints.
            if last_wake.elapsed() >= Duration::from_millis(50) {
                last_wake = Instant::now();
                waker();
            }
        });
        let _ = outbox.send(Reply {
            generation,
            what: Answer::Done {
                root: request.root,
                depth: request.depth,
                complete: result.is_some(),
            },
        });
        waker();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn wait(sizes: &mut Sizes) -> Vec<PathBuf> {
        let mut finished = Vec::new();
        // A busy computer can take seconds to make the database.
        for _ in 0..6000 {
            finished.extend(sizes.poll().1);
            if !sizes.busy() {
                return finished;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        finished
    }

    #[test]
    fn measures_reports_children_and_skips_recent_roots() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("r");
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/b/f"), vec![0u8; 300]).unwrap();
        std::fs::write(root.join("g"), vec![0u8; 7]).unwrap();
        let mut sizes = Sizes::start(Some(tmp.path().join("idx.redb")), ferret_core::worker::noop_waker());
        assert!(sizes.is_persistent());
        sizes.measure(&root, 2, false);
        assert_eq!(sizes.state(&root.join("a")), SizeState::Measuring);
        assert_eq!(wait(&mut sizes), vec![root.clone()]);
        assert_eq!(sizes.totals(&root).unwrap().bytes, 307);
        assert_eq!(sizes.totals(&root.join("a")).unwrap().bytes, 300);
        assert_eq!(sizes.subfolders(&root.join("a")).len(), 1);
        assert_eq!(sizes.state(tmp.path()), SizeState::Unknown);

        // Measured a moment ago: not again, unless forgotten or forced.
        sizes.measure(&root, 1, false);
        assert!(!sizes.busy());
        sizes.forget();
        sizes.measure(&root, 1, false);
        assert!(sizes.busy());
        wait(&mut sizes);
        std::fs::write(root.join("a/more"), vec![0u8; 10]).unwrap();
        sizes.measure(&root, 1, true);
        wait(&mut sizes);
        assert_eq!(sizes.totals(&root).unwrap().bytes, 317);
    }

    #[test]
    fn other_exclusions_drop_what_was_known() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("r");
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        std::fs::write(root.join("node_modules/f"), vec![0u8; 300]).unwrap();
        std::fs::write(root.join("g"), vec![0u8; 7]).unwrap();
        let mut sizes = Sizes::start(None, ferret_core::worker::noop_waker());
        assert!(!sizes.set_exclusions(&[]), "nothing new");
        // Its answers arrive after the change, and are not used.
        sizes.measure(&root, 1, false);
        std::thread::sleep(Duration::from_millis(50));
        let patterns = ["node_modules".to_owned()];
        assert!(sizes.set_exclusions(&patterns));
        assert!(!sizes.set_exclusions(&patterns));
        assert!(!sizes.busy());
        assert_eq!(sizes.poll(), (false, Vec::new()));
        sizes.measure(&root, 1, false);
        wait(&mut sizes);
        assert_eq!(sizes.totals(&root).unwrap().bytes, 7);
        assert_eq!(sizes.totals(&root.join("node_modules")), None);
        assert!(sizes.subfolders(&root).is_empty());
    }

    #[test]
    fn a_slow_index_does_not_hold_the_caller() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("f"), vec![0u8; 9]).unwrap();
        let (release, held) = unbounded::<()>();
        // Would never return if the index were opened by the caller.
        let open = move || {
            held.recv().unwrap();
            SizeIndex::in_memory()
        };
        let mut sizes = Sizes::start_with(open, true, ferret_core::worker::noop_waker());
        sizes.measure(tmp.path(), 1, false);
        assert_eq!(sizes.state(tmp.path()), SizeState::Measuring);
        release.send(()).unwrap();
        assert_eq!(wait(&mut sizes), vec![tmp.path().to_path_buf()]);
        assert_eq!(sizes.totals(tmp.path()).unwrap().bytes, 9);
        assert!(!sizes.is_persistent());
    }

    #[test]
    fn a_newer_request_cancels_the_older_one() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..40 {
            std::fs::create_dir_all(tmp.path().join(format!("big/{i}/x/y"))).unwrap();
        }
        std::fs::create_dir_all(tmp.path().join("small")).unwrap();
        let mut sizes = Sizes::start(None, ferret_core::worker::noop_waker());
        sizes.measure(&tmp.path().join("big"), 1, false);
        sizes.measure(&tmp.path().join("small"), 1, false);
        let finished = wait(&mut sizes);
        assert!(finished.contains(&tmp.path().join("small")));
        assert!(!sizes.busy());
    }
}
