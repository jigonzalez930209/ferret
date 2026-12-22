//! Files opened and folders visited in Ferret, for Recent and the frequent folders. Kept
//! in one local file; the user can turn it off or clear it.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const MAX_FILES: usize = 200;
const MAX_FOLDERS: usize = 300;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit {
    pub path: PathBuf,
    /// Seconds since 1970 of the last visit.
    pub last: u64,
    pub count: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    pub files: Vec<Visit>,
    pub folders: Vec<Visit>,
}

fn add(list: &mut Vec<Visit>, path: &Path, now: u64, max: usize) {
    match list.iter_mut().find(|v| v.path == path) {
        Some(v) => {
            v.last = now;
            v.count = v.count.saturating_add(1);
        }
        None => list.push(Visit {
            path: path.to_path_buf(),
            last: now,
            count: 1,
        }),
    }
    if list.len() > max
        && let Some(oldest) = (0..list.len()).min_by_key(|&i| list.get(i).map(|v| v.last))
    {
        list.remove(oldest);
    }
}

impl History {
    pub fn opened(&mut self, file: &Path, now: u64) {
        add(&mut self.files, file, now, MAX_FILES);
    }

    pub fn visited(&mut self, folder: &Path, now: u64) {
        add(&mut self.folders, folder, now, MAX_FOLDERS);
    }

    /// Files, last opened first.
    pub fn recent_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<&Visit> = self.files.iter().collect();
        files.sort_by_key(|v| std::cmp::Reverse(v.last));
        files.into_iter().map(|v| v.path.clone()).collect()
    }

    /// Folders by how often and how lately they were visited: a visit loses half its
    /// weight every two weeks.
    pub fn frequent_folders(&self, now: u64, limit: usize) -> Vec<PathBuf> {
        let score = |v: &Visit| {
            let days = now.saturating_sub(v.last) as f64 / 86_400.0;
            f64::from(v.count) * 0.5f64.powf(days / 14.0)
        };
        let mut folders: Vec<&Visit> = self.folders.iter().collect();
        folders.sort_by(|a, b| score(b).total_cmp(&score(a)));
        folders.into_iter().take(limit).map(|v| v.path.clone()).collect()
    }

    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        crate::settings::write_atomic(path, &serde_json::to_vec(self).map_err(io::Error::other)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_frequent_and_bounded() {
        let day = 86_400;
        let mut h = History::default();
        for _ in 0..5 {
            h.visited(Path::new("/old"), day);
        }
        h.visited(Path::new("/new"), 60 * day);
        h.visited(Path::new("/new"), 60 * day);
        assert_eq!(h.frequent_folders(60 * day, 1), [PathBuf::from("/new")]);
        for i in 0..MAX_FILES as u64 + 3 {
            h.opened(Path::new(&format!("/f{i}")), i);
        }
        assert_eq!(h.files.len(), MAX_FILES);
        assert_eq!(h.recent_files()[0], PathBuf::from("/f202"));
        assert!(!h.recent_files().contains(&PathBuf::from("/f0")));
    }
}
