//! The undo journal: what each file operation did, and how to take it back. Steps are
//! only recorded when undoing them cannot touch anything that was there before.
use crate::i18n::tr;
use crate::trf;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::rename::{self, Plan};

/// Steps kept, also across restarts.
pub const MAX_STEPS: usize = 100;

/// One finished operation. Pairs are `(before, after)` paths.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum Step {
    Rename {
        pairs: Vec<(PathBuf, PathBuf)>,
    },
    /// Whole items moved to names that were free.
    Move {
        pairs: Vec<(PathBuf, PathBuf)>,
    },
    /// Whole items copied to names that were free.
    Copy {
        pairs: Vec<(PathBuf, PathBuf)>,
    },
    /// New files and folders.
    Create {
        paths: Vec<PathBuf>,
    },
    Trash {
        paths: Vec<PathBuf>,
        /// Seconds since 1970, to tell it from an older item with the same path.
        at: i64,
    },
    /// Color labels before and after, by path.
    Label {
        before: Vec<(PathBuf, Option<String>)>,
        after: Option<String>,
    },
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

impl Step {
    /// "Moved 3 items", "Renamed a.txt": for the history and the toasts.
    pub fn describe(&self) -> String {
        let (verb, first, n) = match self {
            Self::Rename { pairs } => (tr("Renamed"), pairs.first().map(|p| &p.0), pairs.len()),
            Self::Move { pairs } => (tr("Moved"), pairs.first().map(|p| &p.0), pairs.len()),
            Self::Copy { pairs } => (tr("Copied"), pairs.first().map(|p| &p.0), pairs.len()),
            Self::Create { paths } => (tr("Created"), paths.first(), paths.len()),
            Self::Trash { paths, .. } => (tr("Moved to trash:"), paths.first(), paths.len()),
            Self::Label { before, .. } => (tr("Labelled"), before.first().map(|p| &p.0), before.len()),
        };
        match (first, n) {
            (Some(p), 1) => format!("{verb} {}", name(p)),
            _ => trf!("{verb} {n} items", verb = verb, n = n),
        }
    }

    /// Takes the operation back. Nothing is overwritten: when an original name is in use
    /// again, it stops with a message. Labels live in the settings, so the app undoes them.
    pub fn undo(&self) -> Result<(), String> {
        match self {
            Self::Rename { pairs } => rename::apply(&rename::steps(&rename::reverse(pairs))).map_err(|e| e.to_string()),
            Self::Move { pairs } => move_all(pairs.iter().map(|(from, to)| (to.as_path(), from.as_path()))),
            Self::Copy { pairs } => trash_existing(pairs.iter().map(|(_, to)| to.clone()).collect()),
            Self::Create { paths } => trash_existing(paths.clone()),
            Self::Trash { paths, at } => restore(paths, *at),
            Self::Label { .. } => Ok(()),
        }
    }

    /// Does it again after an undo.
    pub fn redo(&self) -> Result<(), String> {
        match self {
            Self::Rename { pairs } => {
                let plans: Vec<Plan> = pairs
                    .iter()
                    .map(|(from, to)| Plan {
                        from: from.clone(),
                        new_name: name(to),
                        problem: None,
                    })
                    .collect();
                rename::apply(&rename::steps(&plans)).map_err(|e| e.to_string())
            }
            Self::Move { pairs } => move_all(pairs.iter().map(|(from, to)| (from.as_path(), to.as_path()))),
            // The undo sent these to the trash: bring them back.
            Self::Copy { pairs } => {
                let paths: Vec<PathBuf> = pairs.iter().map(|(_, to)| to.clone()).collect();
                restore(&paths, 0)
            }
            Self::Create { paths } => restore(paths, 0),
            Self::Trash { paths, .. } => trash_existing(paths.clone()),
            Self::Label { .. } => Ok(()),
        }
    }
}

fn trash_existing(paths: Vec<PathBuf>) -> Result<(), String> {
    let there: Vec<PathBuf> = paths.into_iter().filter(|p| exists(p)).collect();
    if there.is_empty() {
        return Err(tr("the files are not there any more").into());
    }
    crate::ops::trash(&there).map_err(|e| e.to_string())
}

/// Brings `paths` back from the trash: for each, the last deletion not older than `since`.
fn restore(paths: &[PathBuf], since: i64) -> Result<(), String> {
    let listed = crate::cleanup::trash_list()?;
    let mut items = Vec::new();
    for path in paths {
        if exists(path) {
            return Err(trf!("{path} exists again", path = path.display()));
        }
        // Newest first in the listing. Trash times have whole seconds.
        match listed
            .iter()
            .find(|e| same_original(&e.original, path) && e.deleted + 2 >= since)
        {
            Some(item) => items.push(item.clone()),
            None => return Err(trf!("{name} is not in the trash any more", name = name(path))),
        }
    }
    crate::cleanup::trash_restore(&items)
}

/// The trash stores the resolved folder, which differs when a parent is a link.
fn same_original(stored: &Path, path: &Path) -> bool {
    stored == path
        || (stored.file_name() == path.file_name()
            && match (stored.parent(), path.parent()) {
                (Some(a), Some(b)) => match (a.canonicalize(), b.canonicalize()) {
                    (Ok(a), Ok(b)) => a == b,
                    _ => false,
                },
                _ => false,
            })
}

/// Moves and renames whole items to free names, all or none: what was done is taken back
/// when one fails. The step to undo it.
pub fn rearrange(pairs: Vec<(PathBuf, PathBuf)>) -> Result<Step, String> {
    let targets: std::collections::BTreeSet<&PathBuf> = pairs.iter().map(|(_, to)| to).collect();
    if targets.len() != pairs.len() {
        return Err(tr("Two files would have the same name").into());
    }
    if let Err(e) = move_all(pairs.iter().map(|(from, to)| (from.as_path(), to.as_path()))) {
        for (from, to) in pairs.iter().rev() {
            if !exists(from) && exists(to) {
                let _ = move_one(to, from);
            }
        }
        return Err(e);
    }
    Ok(Step::Move { pairs })
}

/// Moves every item, checking all of them before touching the first.
fn move_all<'a>(pairs: impl Iterator<Item = (&'a Path, &'a Path)> + Clone) -> Result<(), String> {
    for (from, to) in pairs.clone() {
        if !exists(from) {
            return Err(trf!("{path} is not there any more", path = from.display()));
        }
        if exists(to) {
            return Err(trf!("{path} exists again", path = to.display()));
        }
    }
    for (from, to) in pairs {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        move_one(from, to).map_err(|e| format!("{}: {e}", from.display()))?;
    }
    Ok(())
}

/// A rename, or a copy then delete between drives.
fn move_one(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            copy_tree(from, to)?;
            if fs::symlink_metadata(from)?.is_dir() {
                fs::remove_dir_all(from)
            } else {
                fs::remove_file(from)
            }
        }
        other => other,
    }
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.is_dir() {
        fs::create_dir(to)?;
        for item in fs::read_dir(from)? {
            let item = item?;
            copy_tree(&item.path(), &to.join(item.file_name()))?;
        }
        return Ok(());
    }
    #[cfg(unix)]
    if meta.file_type().is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
    }
    fs::copy(from, to)?;
    if let Ok(time) = meta.modified() {
        fs::File::options().write(true).open(to)?.set_modified(time)?;
    }
    Ok(())
}

/// The steps that can be undone and redone, newest last.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Journal {
    pub undo: Vec<Step>,
    pub redo: Vec<Step>,
}

impl Journal {
    pub fn record(&mut self, step: Step) {
        self.undo.push(step);
        self.redo.clear();
        if self.undo.len() > MAX_STEPS {
            self.undo.remove(0);
        }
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
    fn rearranging_is_all_or_nothing_and_can_be_undone() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |n: &str| tmp.path().join(n);
        for n in ["a", "b", "taken"] {
            fs::write(at(n), n).unwrap();
        }
        let step = rearrange(vec![(at("a"), at("new/a")), (at("b"), at("bee"))]).unwrap();
        assert!(at("new/a").is_file() && at("bee").is_file() && !at("a").exists());
        step.undo().unwrap();
        assert!(at("a").is_file() && at("b").is_file());
        // Nothing is overwritten, and nothing is left half done.
        assert!(rearrange(vec![(at("a"), at("c")), (at("b"), at("taken"))]).is_err());
        assert!(rearrange(vec![(at("a"), at("c")), (at("b"), at("c"))]).is_err());
        assert!(rearrange(vec![(at("a"), at("c")), (at("b"), at("taken/x"))]).is_err());
        assert!(at("a").is_file() && at("b").is_file() && !at("c").exists());
    }

    #[test]
    fn move_back_and_again_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        fs::create_dir_all(a.join("sub")).unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(a.join("sub/x"), "x").unwrap();
        fs::rename(a.join("sub"), b.join("sub")).unwrap();
        let step = Step::Move {
            pairs: vec![(a.join("sub"), b.join("sub"))],
        };
        step.undo().unwrap();
        assert!(a.join("sub/x").exists() && !b.join("sub").exists());
        step.redo().unwrap();
        assert!(b.join("sub/x").exists());
        fs::write(a.join("sub"), "new").unwrap();
        assert!(step.undo().unwrap_err().contains("exists again"));
        assert!(b.join("sub/x").exists(), "nothing moved");
    }

    #[test]
    fn copies_whole_trees_between_drives() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        fs::create_dir_all(from.join("empty")).unwrap();
        fs::write(from.join("f"), "data").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("f", from.join("link")).unwrap();
        let to = dir.path().join("to");
        copy_tree(&from, &to).unwrap();
        assert_eq!(fs::read_to_string(to.join("f")).unwrap(), "data");
        assert!(to.join("empty").is_dir());
        #[cfg(unix)]
        assert_eq!(fs::read_link(to.join("link")).unwrap(), Path::new("f"));
    }

    #[test]
    fn journal_is_bounded_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut journal = Journal::default();
        for i in 0..MAX_STEPS + 5 {
            journal.record(Step::Create {
                paths: vec![PathBuf::from(format!("/{i}"))],
            });
        }
        assert_eq!(journal.undo.len(), MAX_STEPS);
        assert_eq!(journal.undo[0].describe(), "Created 5");
        let file = dir.path().join("undo.json");
        journal.save(&file).unwrap();
        assert_eq!(Journal::load(&file), journal);
        fs::write(&file, "broken").unwrap();
        assert_eq!(Journal::load(&file), Journal::default());
    }
}
