//! The drawer: files gathered from several folders, to copy or move them all at once.
//! It keeps only their paths; the files stay where they are until then.
use std::path::{Path, PathBuf};

/// Puts files in the drawer and tells how many are new. Those inside a folder that is
/// there already go with it, and a folder takes the place of what it holds.
pub fn add(drawer: &mut Vec<PathBuf>, paths: &[PathBuf]) -> usize {
    let mut added = 0;
    for path in paths {
        if path.as_os_str().is_empty() || drawer.iter().any(|kept| path.starts_with(kept)) {
            continue;
        }
        drawer.retain(|kept| !kept.starts_with(path));
        drawer.push(path.clone());
        added += 1;
    }
    added
}

/// Follows a file that was moved or renamed; what was below a folder moves with it.
pub fn follow(drawer: &mut [PathBuf], from: &Path, to: &Path) {
    for kept in drawer {
        if let Ok(rest) = kept.strip_prefix(from) {
            *kept = if rest.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(rest)
            };
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn nothing_is_gathered_twice() {
        let mut drawer = Vec::new();
        assert_eq!(add(&mut drawer, &paths(&["/a/one", "/b/two", "/a/one"])), 2);
        assert_eq!(add(&mut drawer, &paths(&["/b/two"])), 0);
        // The folder takes its file with it, and later its other files are in already.
        assert_eq!(add(&mut drawer, &paths(&["/a"])), 1);
        assert_eq!(add(&mut drawer, &paths(&["/a/three"])), 0);
        assert_eq!(drawer, paths(&["/b/two", "/a"]));
    }

    #[test]
    fn names_that_start_the_same_are_not_the_same_folder() {
        let mut drawer = paths(&["/a/photo"]);
        assert_eq!(add(&mut drawer, &paths(&["/a/photos"])), 1);
        assert_eq!(drawer.len(), 2);
    }

    #[test]
    fn what_moves_is_followed() {
        let mut drawer = paths(&["/a/one", "/b/deep/two", "/c"]);
        follow(&mut drawer, Path::new("/a/one"), Path::new("/a/uno"));
        follow(&mut drawer, Path::new("/b"), Path::new("/z"));
        assert_eq!(drawer, paths(&["/a/uno", "/z/deep/two", "/c"]));
    }
}
