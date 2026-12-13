//! Miller-column chain: folders listed on workers as the selection walks deeper.
use std::path::{Path, PathBuf};

use ferret_core::entry::{self, Entry};
use ferret_core::worker::{self, Job};

use crate::app::App;

pub struct ColumnLoad {
    pub dir: PathBuf,
    pub job: Job<Vec<Entry>>,
}

impl App {
    fn load_column(&mut self, dir: PathBuf) {
        let hidden = self.settings.show_hidden;
        let sort = self.sort();
        let d = dir.clone();
        let job = worker::spawn("column", self.waker.clone(), move |out, _| {
            let mut entries = entry::list_dir(&d, hidden).unwrap_or_default();
            entry::sort_entries(&mut entries, sort.0, sort.1);
            out.send(entries);
        });
        self.column_load = Some(ColumnLoad { dir, job });
    }

    /// Keeps the chain rooted at the single selected folder of the first column.
    pub fn sync_columns(&mut self) {
        self.poll_columns();
        let root = match self.tab().selected_entries().as_slice() {
            [one] if one.is_dir() => Some(one.path.clone()),
            _ => None,
        };
        let first = self.tab().columns.first().map(|(d, _)| d.clone());
        let pending = self.column_load.as_ref().map(|c| c.dir.clone());
        match root {
            Some(root) if first.as_ref() != Some(&root) => {
                self.tab_mut().columns.clear();
                if pending.as_ref() != Some(&root) {
                    self.load_column(root);
                }
            }
            None if first.is_some() => self.tab_mut().columns.clear(),
            _ => {}
        }
    }

    /// A click in a deeper column: cut the chain after it and open the folder.
    pub fn extend_columns(&mut self, entry: &Entry) {
        let parent = entry.path.parent().map(Path::to_path_buf);
        let tab = self.tab_mut();
        if let Some(i) = tab.columns.iter().position(|(d, _)| Some(d) == parent.as_ref()) {
            tab.columns.truncate(i + 1);
        }
        if entry.is_dir() {
            self.load_column(entry.path.clone());
        }
    }

    fn poll_columns(&mut self) {
        let Some(load) = &self.column_load else { return };
        let Some(entries) = load.job.drain().pop() else { return };
        let dir = load.dir.clone();
        self.column_load = None;
        let tab = self.tab_mut();
        let fits = match tab.columns.last() {
            None => true,
            Some((last, _)) => dir.parent() == Some(last.as_path()),
        };
        if fits {
            tab.columns.push((dir, entries));
        }
    }
}
