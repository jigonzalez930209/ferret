//! Recursive search by name, properties and content, streamed in batches.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ignore::WalkState;

use crate::entry::Entry;
use crate::query::{Line, Query};
use crate::worker::{Cancel, Emitter};

pub enum SearchMsg {
    Found(Vec<Entry>),
    /// Where the text that is looked for is, in files already found.
    Lines(Vec<(PathBuf, Line)>),
    /// Nothing is called that: what comes now has a name like it.
    Similar,
    /// Folders visited so far.
    Progress(u64),
    Done,
}

/// How many with a name like the one asked are shown, when none has it.
pub(crate) const MOST_SIMILAR: usize = 200;

/// Gives the color label of a path (for `tag:` in queries).
pub type LabelOf = Arc<dyn Fn(&Path) -> Option<String> + Send + Sync>;

/// What to look for and where.
pub struct Request<'a> {
    pub root: &'a Path,
    pub query: &'a str,
    pub show_hidden: bool,
    /// Skip what `.gitignore` files leave out.
    pub gitignore: bool,
    /// Stop after this many matches.
    pub limit: usize,
    pub label_of: LabelOf,
}

/// Searches below `root` on several threads, with the query language of
/// [`crate::query`]. Does not follow symlinked folders.
pub fn search(request: &Request<'_>, out: &Emitter<SearchMsg>, cancel: &Cancel) {
    let query = Query::parse(request.query);
    let now = std::time::SystemTime::now();
    let visited = AtomicU64::new(0);
    let full = AtomicBool::new(false);
    let (tx, rx) = crossbeam_channel::unbounded::<(Entry, Option<Line>)>();
    let any = AtomicBool::new(false);
    let similar: Mutex<Vec<PathBuf>> = Mutex::default();
    let walker = ignore::WalkBuilder::new(request.root)
        .standard_filters(false)
        .hidden(!request.show_hidden)
        .git_ignore(request.gitignore)
        .git_exclude(request.gitignore)
        .parents(request.gitignore)
        .require_git(false)
        .follow_links(false)
        .threads(std::thread::available_parallelism().map_or(2, |n| n.get().min(8)))
        .build_parallel();
    std::thread::scope(|scope| {
        let (query, visited, full, any, similar) = (&query, &visited, &full, &any, &similar);
        scope.spawn(move || {
            walker.run(|| {
                let tx = tx.clone();
                Box::new(move |item| {
                    if cancel.is_cancelled() || full.load(Ordering::Relaxed) {
                        return WalkState::Quit;
                    }
                    let Ok(item) = item else { return WalkState::Continue };
                    if item.file_type().is_some_and(|t| t.is_dir()) {
                        visited.fetch_add(1, Ordering::Relaxed);
                    }
                    let name = item.file_name().to_string_lossy();
                    let named = item.depth() > 0 && query.matches_name(&name);
                    if !named
                        && item.depth() > 0
                        && !any.load(Ordering::Relaxed)
                        && query.like_name(&name)
                        && let Ok(mut similar) = similar.lock()
                        && similar.len() < MOST_SIMILAR
                    {
                        similar.push(item.path().to_path_buf());
                    }
                    if named
                        && let Ok(entry) = Entry::from_path(item.path(), false)
                        && (request.show_hidden
                            || !entry.hidden && !crate::hidden::by_user_below(&entry.path, request.root))
                        && query.matches(&entry, now, &*request.label_of)
                        && let Some(line) = query.look_inside(&entry, None)
                    {
                        any.store(true, Ordering::Relaxed);
                        if tx.send((entry, line)).is_err() {
                            return WalkState::Quit;
                        }
                    }
                    WalkState::Continue
                })
            });
        });
        let mut batch = Vec::new();
        let mut lines = Vec::new();
        let mut found = 0;
        let mut last = Instant::now();
        loop {
            let ended = match rx.recv_timeout(Duration::from_millis(80)) {
                Ok((entry, line)) => {
                    lines.extend(line.map(|l| (entry.path.clone(), l)));
                    batch.push(entry);
                    found += 1;
                    found >= request.limit
                }
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => cancel.is_cancelled(),
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => true,
            };
            if ended || last.elapsed() >= Duration::from_millis(80) {
                last = Instant::now();
                if !lines.is_empty() {
                    out.send(SearchMsg::Lines(std::mem::take(&mut lines)));
                }
                let gone = !batch.is_empty() && !out.send(SearchMsg::Found(std::mem::take(&mut batch)));
                out.send(SearchMsg::Progress(visited.load(Ordering::Relaxed)));
                if ended || gone {
                    full.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }
    });
    if !any.load(Ordering::Relaxed)
        && let Ok(paths) = similar.into_inner()
    {
        send_similar(paths, &query, request, out, cancel);
    }
    if !cancel.is_cancelled() {
        out.send(SearchMsg::Done);
    }
}

/// Sends those that are right in all but the name.
pub(crate) fn send_similar(
    paths: Vec<PathBuf>,
    query: &Query,
    request: &Request<'_>,
    out: &Emitter<SearchMsg>,
    cancel: &Cancel,
) {
    let now = std::time::SystemTime::now();
    let mut found = Vec::new();
    let mut lines = Vec::new();
    for path in paths {
        if cancel.is_cancelled() {
            return;
        }
        if let Ok(entry) = Entry::from_path(&path, false)
            && (request.show_hidden || !entry.hidden && !crate::hidden::by_user_below(&entry.path, request.root))
            && query.matches_rest(&entry, now, &*request.label_of)
            && let Some(line) = query.look_inside(&entry, None)
        {
            lines.extend(line.map(|l| (path, l)));
            found.push(entry);
        }
    }
    if !found.is_empty() {
        out.send(SearchMsg::Similar);
        out.send(SearchMsg::Lines(lines));
        out.send(SearchMsg::Found(found));
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::worker;

    fn names(root: &Path, query: &str, gitignore: bool, limit: usize) -> Vec<String> {
        let (root, query) = (root.to_path_buf(), query.to_owned());
        let job = worker::spawn("search", worker::noop_waker(), move |o, c| {
            let request = Request {
                root: &root,
                query: &query,
                show_hidden: false,
                gitignore,
                limit,
                label_of: Arc::new(|_| None),
            };
            search(&request, o, c);
        });
        let mut names = Vec::new();
        for msg in job.rx.iter() {
            match msg {
                SearchMsg::Found(v) => names.extend(v.into_iter().map(|e| e.name)),
                SearchMsg::Done => break,
                SearchMsg::Progress(_) | SearchMsg::Lines(_) | SearchMsg::Similar => {}
            }
        }
        names.sort();
        names
    }

    #[test]
    fn finds_nested_by_name_and_content() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("a/b/c")).unwrap();
        fs::write(root.join("a/b/c/Needle.txt"), "The QUICK fox").unwrap();
        fs::write(root.join("a/needle2"), "quick\0fox").unwrap();
        fs::write(root.join("a/other"), "quick").unwrap();
        fs::write(root.join("a/.needle"), "").unwrap();
        fs::write(root.join(".gitignore"), "other\n").unwrap();
        assert_eq!(names(root, "needle", false, 100), ["Needle.txt", "needle2"]);
        assert_eq!(names(root, "content:quick", false, 100), ["Needle.txt", "other"]);
        assert_eq!(names(root, "content:\"quick fox\"", false, 100), ["Needle.txt"]);
        assert_eq!(names(root, "content:quick", true, 100), ["Needle.txt"]);
        assert_eq!(names(root, "e", false, 1).len(), 1);
    }
}
