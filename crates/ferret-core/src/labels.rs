//! Color labels for files. Stored by absolute path in the settings (a sidecar store:
//! works on every file system, unlike extended attributes).
use crate::i18n::later;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The seven labels; the id is what is stored and what `tag:` matches.
pub const LABELS: [(&str, &str, [u8; 3]); 7] = [
    ("red", later("Red"), [0xe5, 0x53, 0x4b]),
    ("orange", later("Orange"), [0xe0, 0x8a, 0x2b]),
    ("yellow", later("Yellow"), [0xd4, 0xb1, 0x06]),
    ("green", later("Green"), [0x3f, 0xb9, 0x50]),
    ("blue", later("Blue"), [0x4c, 0x9a, 0xff]),
    ("purple", later("Purple"), [0xa3, 0x71, 0xf7]),
    ("gray", later("Gray"), [0x8b, 0x94, 0x9e]),
];

pub fn color_of(id: &str) -> Option<[u8; 3]> {
    LABELS.iter().find(|(i, ..)| *i == id).map(|l| l.2)
}

/// Sets (or, with `None`, clears) the label of every path.
pub fn set(labels: &mut BTreeMap<String, String>, paths: &[PathBuf], label: Option<&str>) {
    for p in paths {
        let key = p.to_string_lossy().into_owned();
        match label {
            Some(id) if color_of(id).is_some() => {
                labels.insert(key, id.to_owned());
            }
            _ => {
                labels.remove(&key);
            }
        }
    }
}

/// Moves labels when `from` is renamed or moved to `to` (also for everything below it).
pub fn follow_move(labels: &mut BTreeMap<String, String>, from: &Path, to: &Path) {
    let moved: Vec<(String, String)> = labels
        .iter()
        .filter(|(k, _)| Path::new(k).starts_with(from))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for (key, id) in moved {
        labels.remove(&key);
        if let Ok(rest) = Path::new(&key).strip_prefix(from) {
            // Joining nothing would leave a "/" at the end, and the label out of reach.
            let new = if rest.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(rest)
            };
            labels.insert(new.to_string_lossy().into_owned(), id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_clear_and_follow_moves() {
        let mut m = BTreeMap::new();
        set(&mut m, &["/a/x".into(), "/a/dir/y".into()], Some("red"));
        set(&mut m, &["/a/x".into()], Some("nonsense"));
        assert_eq!(m.len(), 1, "an unknown label clears");
        follow_move(&mut m, Path::new("/a/dir"), Path::new("/b/dir2"));
        let moved = Path::new("/b/dir2").join("y").to_string_lossy().into_owned();
        assert_eq!(m.get(&moved).map(String::as_str), Some("red"));
        assert!(!m.contains_key("/a/dir/y"));
        follow_move(&mut m, Path::new(&moved), Path::new("/b/z"));
        assert!(m.contains_key("/b/z"), "the file itself: {m:?}");
    }
}
