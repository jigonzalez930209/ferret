//! Small questions about paths, for the thread of the window: it waits a moment for the answer
//! and no more. A server that has gone never answers, and what does not answer is not there.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::worker::soon;

/// An answer is good for this long: these questions are made in each picture of the window.
const GOOD: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
struct Known {
    /// `None` while it has not answered.
    is_dir: Option<Option<bool>>,
    at: Instant,
}

static KNOWN: LazyLock<Arc<Mutex<HashMap<PathBuf, Known>>>> = LazyLock::new(Arc::default);

/// `Some(true)` for a folder, `Some(false)` for something else, `None` when it is not there or
/// does not answer.
fn look(path: &Path) -> Option<bool> {
    let known = KNOWN.lock().ok()?.get(path).copied();
    if let Some(k) = known {
        match k.is_dir {
            Some(answer) if k.at.elapsed() < GOOD => return answer,
            // Still asking: one question at a time.
            None => return None,
            Some(_) => {}
        }
    }
    let keep = |path: PathBuf, is_dir| {
        if let Ok(mut all) = KNOWN.lock() {
            all.retain(|_, k| k.is_dir.is_none() || k.at.elapsed() < GOOD);
            let at = Instant::now();
            all.insert(path, Known { is_dir, at });
        }
    };
    keep(path.to_path_buf(), None);
    let path = path.to_path_buf();
    soon(move || {
        let there = std::fs::metadata(&path).or_else(|_| std::fs::symlink_metadata(&path));
        let answer = there.ok().map(|m| m.is_dir());
        if answer.is_some() {
            keep(path, Some(answer));
        } else if let Ok(mut all) = KNOWN.lock() {
            // It can be made at any moment.
            all.remove(&path);
        }
        answer
    })
    .flatten()
}

pub fn is_dir(path: &Path) -> bool {
    look(path) == Some(true)
}

/// Whether there is something there that answers, also a link that goes nowhere.
pub fn exists(path: &Path) -> bool {
    look(path).is_some()
}

/// Whether it is sure that this is not a folder: one that does not answer in time may be.
pub fn is_no_folder(path: &Path) -> bool {
    let path = path.to_path_buf();
    soon(move || !path.is_dir()) == Some(true)
}

/// The real path of each one, without links. Those that do not answer stay as they are.
pub fn real(paths: &[PathBuf]) -> Vec<PathBuf> {
    let asked = paths.to_vec();
    soon(move || asked.iter().filter_map(|p| std::fs::canonicalize(p).ok()).collect()).unwrap_or_else(|| paths.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_made_later_is_seen() {
        let tmp = tempfile::tempdir().unwrap();
        let (file, folder) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::write(&file, "x").unwrap();
        assert!(exists(&file) && !is_dir(&file) && is_dir(tmp.path()));
        assert!(!exists(&folder));
        std::fs::create_dir(&folder).unwrap();
        assert!(is_dir(&folder));
    }
}
