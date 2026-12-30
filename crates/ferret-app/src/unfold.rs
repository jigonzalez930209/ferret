//! Folders that open inside the list, each one below its line, without leaving where you are.
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use ferret_core::entry::{self, Entry, Sort};
use ferret_core::group::GroupBy;
use ferret_core::settings::ViewMode;
use ferret_core::worker::{self, Job, Waker};

use crate::tab::Tab;

/// How far to the right each level goes.
pub(crate) const STEP: f32 = 18.0;
/// Deeper than this it is a folder inside itself.
const DEEPEST: usize = 40;

#[derive(Default)]
pub struct Unfolded {
    /// The folders that are open, with what they have once it has been read.
    open: BTreeMap<PathBuf, Vec<Entry>>,
    jobs: HashMap<PathBuf, Job<Vec<Entry>>>,
    /// The list with what is inside in its place, and how deep each one is. Empty when no
    /// folder is open.
    flat: Vec<Entry>,
    depths: Vec<usize>,
}

impl Unfolded {
    pub(crate) fn flat(&self) -> Option<&[Entry]> {
        (!self.flat.is_empty()).then_some(&self.flat)
    }

    pub fn is_open(&self, dir: &Path) -> bool {
        self.open.contains_key(dir)
    }

    /// Its folders have to be watched too.
    pub(crate) fn dirs(&self) -> impl Iterator<Item = &PathBuf> {
        self.open.keys()
    }

    pub(crate) fn has(&self, path: &Path) -> bool {
        self.open.values().flatten().any(|e| e.path == path)
    }

    pub(crate) fn entries_mut(&mut self) -> impl Iterator<Item = &mut Entry> {
        self.open.values_mut().flatten().chain(&mut self.flat)
    }
}

impl Tab {
    /// Whether folders open inside: only in the plain list, in its own order.
    pub(crate) fn unfolds(&self) -> bool {
        self.view == ViewMode::List
            && self.search.is_none()
            && self.group_by == GroupBy::None
            && self.location.dir().is_some()
    }

    /// Puts what is inside the open folders in its place.
    pub(crate) fn flatten(&mut self) {
        let inside = &mut self.unfolded;
        inside.flat.clear();
        inside.depths.clear();
        if inside.open.is_empty() || !self.unfolds() {
            return;
        }
        let inside = &mut self.unfolded;
        let mut waiting: Vec<(&Entry, usize)> = self.entries.iter().rev().map(|e| (e, 0)).collect();
        while let Some((entry, depth)) = waiting.pop() {
            inside.flat.push(entry.clone());
            inside.depths.push(depth);
            if depth < DEEPEST
                && let Some(children) = inside.open.get(&entry.path)
            {
                waiting.extend(children.iter().rev().map(|e| (e, depth + 1)));
            }
        }
    }

    /// Whether the list has to be made again: another view does not open folders inside.
    pub(crate) fn unfolding_is_old(&self) -> bool {
        let should = self.unfolds() && !self.unfolded.open.is_empty() && !self.entries.is_empty();
        should != self.unfolded.flat().is_some()
    }

    /// How deep the file of a row is: 0 for those of the folder of the tab.
    pub fn depth(&self, row: usize) -> usize {
        let at = self.visible.get(row).filter(|_| self.search.is_none());
        at.and_then(|i| self.unfolded.depths.get(*i)).copied().unwrap_or(0)
    }

    pub(crate) fn unfold(&mut self, dir: &Path, show_hidden: bool, waker: &Waker) {
        self.unfolded.open.entry(dir.to_path_buf()).or_default();
        self.read_inside(dir, show_hidden, waker);
    }

    pub(crate) fn fold(&mut self, dir: &Path) {
        let selected = std::mem::take(&mut self.selected);
        // What is no longer seen is no longer selected: nobody would know it goes along.
        self.selected = selected
            .into_iter()
            .filter(|p| p == dir || !p.starts_with(dir))
            .collect();
        self.staying(|tab| {
            tab.unfolded.open.retain(|open, _| !open.starts_with(dir));
            tab.unfolded.jobs.retain(|open, _| !open.starts_with(dir));
        });
    }

    /// Reads again one of the open folders.
    pub(crate) fn read_inside(&mut self, dir: &Path, show_hidden: bool, waker: &Waker) {
        if !self.unfolded.is_open(dir) {
            return;
        }
        let at = dir.to_path_buf();
        let job = worker::spawn("inside", waker.clone(), move |out, _| {
            out.send(entry::list_dir(&at, show_hidden).unwrap_or_default());
        });
        self.unfolded.jobs.insert(dir.to_path_buf(), job);
    }

    pub(crate) fn read_all_inside(&mut self, show_hidden: bool, waker: &Waker) {
        for dir in self.unfolded.dirs().cloned().collect::<Vec<_>>() {
            self.read_inside(&dir, show_hidden, waker);
        }
    }

    /// Takes what has been read. Whether there was something.
    pub(crate) fn poll_inside(&mut self, sort: Sort) -> bool {
        let read: Vec<(PathBuf, Vec<Entry>)> = self
            .unfolded
            .jobs
            .iter()
            .filter_map(|(dir, job)| Some((dir.clone(), job.drain().pop()?)))
            .collect();
        if read.is_empty() {
            if self.unfolding_is_old() {
                self.staying(|_| {});
            }
            return false;
        }
        self.staying(|tab| {
            for (dir, mut entries) in read {
                tab.unfolded.jobs.remove(&dir);
                entry::sort_with(&mut entries, sort);
                if let Some(old) = tab.unfolded.open.get(&dir) {
                    let gone = |p: &PathBuf| old.iter().any(|e| e.path == *p) && !entries.iter().any(|e| e.path == *p);
                    tab.selected.retain(|p| !gone(p));
                    tab.unfolded.open.insert(dir, entries);
                }
            }
        });
        self.sized = false;
        true
    }

    pub(crate) fn sort_inside(&mut self, sort: Sort) {
        for entries in self.unfolded.open.values_mut() {
            entry::sort_with(entries, sort);
        }
    }

    /// → opens the folder of the cursor, or enters it; ← closes it, or goes to the one it is in.
    pub(crate) fn unfold_key(&mut self, right: bool, show_hidden: bool, waker: &Waker) {
        let Some(row) = self.cursor.filter(|_| self.unfolds()) else {
            return;
        };
        let Some((path, is_dir)) = self.visible_entry(row).map(|e| (e.path.clone(), e.is_dir())) else {
            return;
        };
        let open = self.unfolded.is_open(&path);
        match (right, is_dir && open) {
            (true, false) if is_dir => self.unfold(&path, show_hidden, waker),
            (true, true) if self.depth(row + 1) > self.depth(row) => self.move_cursor(1, false),
            (false, true) => self.fold(&path),
            (false, false) if self.depth(row) > 0 => {
                let above = path.parent().and_then(|p| self.row_of(p));
                if let Some(above) = above {
                    self.move_cursor(above as isize - row as isize, false);
                }
            }
            _ => {}
        }
    }
}
