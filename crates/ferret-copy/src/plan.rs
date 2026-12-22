//! Expands sources into a flat list of work items.
use ferret_core::trf;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Create this folder (before its children).
    Dir,
    File,
    /// Recreate a symlink with this target.
    Link(PathBuf),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub kind: Kind,
    pub size: u64,
}

/// Appends `src` (recursively) to `items`; unreadable paths become log lines.
pub fn walk(src: &Path, dst: &Path, items: &mut Vec<Item>, errors: &mut Vec<String>) {
    let meta = match fs::symlink_metadata(src) {
        Ok(m) => m,
        Err(e) => {
            errors.push(format!("{}: {e}", src.display()));
            return;
        }
    };
    let ft = meta.file_type();
    if ft.is_symlink() {
        match fs::read_link(src) {
            Ok(target) => items.push(Item {
                src: src.into(),
                dst: dst.into(),
                kind: Kind::Link(target),
                size: 0,
            }),
            Err(e) => errors.push(format!("{}: {e}", src.display())),
        }
    } else if ft.is_dir() {
        items.push(Item {
            src: src.into(),
            dst: dst.into(),
            kind: Kind::Dir,
            size: 0,
        });
        match fs::read_dir(src) {
            Ok(read) => {
                let mut children: Vec<_> = read.flatten().map(|e| e.path()).collect();
                children.sort();
                for child in children {
                    if let Some(name) = child.file_name() {
                        walk(&child, &dst.join(name), items, errors);
                    }
                }
            }
            Err(e) => errors.push(format!("{}: {e}", src.display())),
        }
    } else if ft.is_file() {
        items.push(Item {
            src: src.into(),
            dst: dst.into(),
            kind: Kind::File,
            size: meta.len(),
        });
    } else {
        errors.push(trf!("{path}: special file skipped", path = src.display()));
    }
}
