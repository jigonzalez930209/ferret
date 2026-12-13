//! Recursive name search, streamed in batches.
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::entry::Entry;
use crate::worker::{Cancel, Emitter};

pub enum SearchMsg {
    Found(Vec<Entry>),
    /// Folders visited so far.
    Progress(u64),
    Done,
}

/// Breadth-first search below `root` for names containing `query` (case-insensitive).
/// Does not follow symlinked folders. Stops after `limit` matches.
pub fn search(root: PathBuf, query: &str, show_hidden: bool, limit: usize, out: &Emitter<SearchMsg>, cancel: &Cancel) {
    let q = query.to_lowercase();
    let mut queue = std::collections::VecDeque::from([root]);
    let mut batch = Vec::new();
    let mut found = 0usize;
    let mut visited = 0u64;
    let mut last = Instant::now();
    while let Some(dir) = queue.pop_front() {
        if cancel.is_cancelled() {
            return;
        }
        visited += 1;
        let Ok(read) = fs::read_dir(&dir) else { continue };
        for item in read.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if !show_hidden && name.starts_with('.') {
                continue;
            }
            let path = item.path();
            if item.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                queue.push_back(path.clone());
            }
            if name.to_lowercase().contains(&q)
                && let Ok(entry) = Entry::from_path(&path, false)
            {
                batch.push(entry);
                found += 1;
                if found >= limit {
                    out.send(SearchMsg::Found(std::mem::take(&mut batch)));
                    out.send(SearchMsg::Done);
                    return;
                }
            }
        }
        if last.elapsed() >= Duration::from_millis(80) {
            last = Instant::now();
            if !batch.is_empty() && !out.send(SearchMsg::Found(std::mem::take(&mut batch))) {
                return;
            }
            out.send(SearchMsg::Progress(visited));
        }
    }
    if !batch.is_empty() {
        out.send(SearchMsg::Found(batch));
    }
    out.send(SearchMsg::Done);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker;

    #[test]
    fn finds_nested() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/b/c")).unwrap();
        fs::write(dir.path().join("a/b/c/Needle.txt"), "").unwrap();
        fs::write(dir.path().join("a/needle2"), "").unwrap();
        fs::write(dir.path().join("a/other"), "").unwrap();
        let root = dir.path().to_path_buf();
        let job = worker::spawn("search", worker::noop_waker(), move |o, c| {
            search(root, "needle", false, 100, o, c)
        });
        let mut names = Vec::new();
        for msg in job.rx.iter() {
            match msg {
                SearchMsg::Found(v) => names.extend(v.into_iter().map(|e| e.name)),
                SearchMsg::Done => break,
                SearchMsg::Progress(_) => {}
            }
        }
        names.sort();
        assert_eq!(names, ["Needle.txt", "needle2"]);
    }
}
