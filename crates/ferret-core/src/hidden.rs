//! What is not shown until hidden files are: names that start with a dot, what Windows
//! marks as hidden, and what the user hid in Ferret. The last is a list of Ferret's own,
//! kept in the settings: the files are not touched, and other programs see them as always.
use std::collections::BTreeSet;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

/// A copy of the list in the settings, for the listings made in other threads.
static OWN: RwLock<BTreeSet<PathBuf>> = RwLock::new(BTreeSet::new());

/// Makes the listings follow this list.
pub fn sync(list: &BTreeSet<PathBuf>) {
    if *OWN.read().unwrap_or_else(PoisonError::into_inner) != *list {
        OWN.write().unwrap_or_else(PoisonError::into_inner).clone_from(list);
    }
}

/// Whether the user hid exactly this item.
pub fn by_user(path: &Path) -> bool {
    OWN.read().unwrap_or_else(PoisonError::into_inner).contains(path)
}

/// Whether the item, or a folder between it and `root`, was hidden by the user.
pub fn by_user_below(path: &Path, root: &Path) -> bool {
    let own = OWN.read().unwrap_or_else(PoisonError::into_inner);
    !own.is_empty() && path.ancestors().take_while(|p| *p != root).any(|p| own.contains(p))
}

/// Whether the system hides it, by its name or its attributes.
pub fn by_system(name: &str, meta: Option<&Metadata>) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        if meta.is_some_and(|m| m.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0) {
            return true;
        }
    }
    #[cfg(not(windows))]
    let _ = meta;
    name.starts_with('.')
}

/// Keeps hidden what is renamed or moved, and what was hidden inside it.
pub fn follow_move(list: &mut BTreeSet<PathBuf>, from: &Path, to: &Path) {
    let moved: Vec<PathBuf> = list.iter().filter(|p| p.starts_with(from)).cloned().collect();
    for old in moved {
        list.remove(&old);
        if let Ok(rest) = old.strip_prefix(from) {
            // Joining nothing would leave a separator at the end.
            list.insert(if rest.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(rest)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_follows_moves() {
        let mut list: BTreeSet<PathBuf> = ["/a/dir", "/a/dir/x", "/a/dirty"].map(PathBuf::from).into();
        follow_move(&mut list, Path::new("/a/dir"), Path::new("/b/new"));
        let now: BTreeSet<PathBuf> = ["/b/new", "/b/new/x", "/a/dirty"].map(PathBuf::from).into();
        assert_eq!(list, now);
    }

    #[test]
    fn hidden_by_the_user_or_the_system() {
        let dir = tempfile::tempdir().unwrap();
        let (secret, inside) = (dir.path().join("secret"), dir.path().join("secret/a.txt"));
        std::fs::create_dir(&secret).unwrap();
        std::fs::write(&inside, "").unwrap();
        std::fs::write(dir.path().join("seen.txt"), "").unwrap();
        let names = |all| -> Vec<String> {
            let mut names: Vec<String> = crate::entry::list_dir(dir.path(), all)
                .unwrap()
                .into_iter()
                .map(|e| e.name)
                .collect();
            names.sort();
            names
        };
        assert_eq!(names(false), ["secret", "seen.txt"]);
        sync(&[secret.clone()].into());
        assert_eq!(names(false), ["seen.txt"]);
        assert_eq!(names(true), ["secret", "seen.txt"]);
        assert!(by_user(&secret) && !by_user(&inside));
        assert!(by_user_below(&inside, dir.path()));
        assert!(!by_user_below(&inside, &secret), "looking from inside it");
        assert!(by_system(".git", None) && !by_system("git", None));
    }
}
