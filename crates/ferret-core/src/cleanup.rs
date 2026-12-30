//! Storage cleanup: build outputs and caches that can be recreated, empty folders,
//! broken links, and the trash (list, restore, empty old items).
use crate::i18n::{later, tr};
use std::fs;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use crate::worker::Cancel;

/// Something that can be deleted to win space back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub path: PathBuf,
    /// What it is, in a few words ("Rust build output").
    pub what: &'static str,
    pub bytes: u64,
}

/// A folder name that marks recreatable content, and when it counts.
struct Rule {
    name: &'static str,
    what: &'static str,
    /// A file next to the folder that proves what it is (`Cargo.toml` for `target`).
    beside: Option<&'static [&'static str]>,
}

const RULES: &[Rule] = &[
    Rule {
        name: "target",
        what: later("Rust build output"),
        beside: Some(&["Cargo.toml"]),
    },
    Rule {
        name: "node_modules",
        what: later("JavaScript packages (npm install restores them)"),
        beside: None,
    },
    Rule {
        name: "__pycache__",
        what: later("Python bytecode cache"),
        beside: None,
    },
    Rule {
        name: ".pytest_cache",
        what: later("pytest cache"),
        beside: None,
    },
    Rule {
        name: ".mypy_cache",
        what: later("mypy cache"),
        beside: None,
    },
    Rule {
        name: ".ruff_cache",
        what: later("Ruff cache"),
        beside: None,
    },
    Rule {
        name: ".gradle",
        what: later("Gradle project cache"),
        beside: Some(&[
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ]),
    },
    Rule {
        name: "build",
        what: later("Gradle build output"),
        beside: Some(&["build.gradle", "build.gradle.kts"]),
    },
    Rule {
        name: ".next",
        what: later("Next.js build output"),
        beside: Some(&["package.json"]),
    },
    Rule {
        name: ".parcel-cache",
        what: later("Parcel cache"),
        beside: None,
    },
    Rule {
        name: ".tox",
        what: later("tox environments"),
        beside: None,
    },
    Rule {
        name: "zig-cache",
        what: later("Zig build cache"),
        beside: None,
    },
    Rule {
        name: ".zig-cache",
        what: later("Zig build cache"),
        beside: None,
    },
];

/// Caches of package managers and apps in the home folder.
fn home_caches() -> Vec<(PathBuf, &'static str)> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let mut out = vec![
        (home.join(".cargo/registry/cache"), tr("Cargo download cache")),
        (home.join(".npm/_cacache"), tr("npm download cache")),
        (home.join(".cache/pip"), tr("pip download cache")),
        (home.join(".cache/yarn"), tr("Yarn cache")),
        (home.join(".cache/pnpm"), tr("pnpm cache")),
        (home.join(".gradle/caches"), tr("Gradle caches")),
        (home.join(".cache/go-build"), tr("Go build cache")),
        (home.join(".cache/thumbnails"), tr("Desktop thumbnails")),
    ];
    if let Some(cache) = dirs::cache_dir() {
        out.push((cache.join("ms-playwright"), tr("Playwright browsers")));
        out.push((cache.join("electron"), tr("Electron downloads")));
    }
    out.into_iter().filter(|(p, _)| p.is_dir()).collect()
}

/// Bytes under `path` (hard links once), stopping when cancelled.
pub fn size_of(path: &Path, cancel: &Cancel) -> u64 {
    let opts = crate::usage::ScanOptions {
        top: 1,
        ..Default::default()
    };
    crate::usage::scan(path, &opts, cancel, &|_, _| {}).map_or(0, |r| r.bytes)
}

/// Build outputs and caches under `root` (not inside each other), plus the known
/// caches in the home folder when `with_home_caches`. Biggest first.
pub fn suggestions(root: &Path, with_home_caches: bool, cancel: &Cancel) -> Vec<Suggestion> {
    let mut found: Vec<(PathBuf, &'static str)> = Vec::new();
    fn walk(dir: &Path, depth: usize, cancel: &Cancel, found: &mut Vec<(PathBuf, &'static str)>) {
        if depth > 12 || cancel.is_cancelled() {
            return;
        }
        let Ok(read) = fs::read_dir(dir) else { return };
        for entry in read.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if !ft.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let path = entry.path();
            let rule = RULES
                .iter()
                .find(|r| r.name == name && r.beside.is_none_or(|files| files.iter().any(|f| dir.join(f).is_file())));
            match rule {
                // Its insides are not searched: deleting it removes them all.
                Some(r) => found.push((path, r.what)),
                None if name == ".git" => {}
                None => walk(&path, depth + 1, cancel, found),
            }
        }
    }
    walk(root, 0, cancel, &mut found);
    if with_home_caches {
        for (p, what) in home_caches() {
            if !found.iter().any(|(f, _)| p.starts_with(f) || f.starts_with(&p)) {
                found.push((p, what));
            }
        }
    }
    let mut out: Vec<Suggestion> = found
        .into_par_iter()
        .map(|(path, what)| Suggestion {
            bytes: size_of(&path, cancel),
            path,
            what,
        })
        .filter(|s| s.bytes > 0)
        .collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.bytes));
    out
}

/// Empty folders (also those holding only empty folders) and links whose target is
/// gone, under `root`. The root itself is never listed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leftovers {
    pub empty_dirs: Vec<PathBuf>,
    pub broken_links: Vec<PathBuf>,
}

pub fn leftovers(root: &Path, hidden: bool, cancel: &Cancel) -> Leftovers {
    let mut out = Leftovers::default();
    // Returns whether `dir` ends up empty.
    fn walk(dir: &Path, hidden: bool, cancel: &Cancel, out: &mut Leftovers, top: bool) -> bool {
        if cancel.is_cancelled() {
            return false;
        }
        let Ok(read) = fs::read_dir(dir) else { return false };
        let mut empty = true;
        let mut inner_empty = Vec::new();
        for entry in read.flatten() {
            let name = entry.file_name();
            let skip_hidden = !hidden && name.to_string_lossy().starts_with('.');
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                empty = false;
                continue;
            };
            if ft.is_symlink() {
                if fs::metadata(&path).is_err() && !skip_hidden {
                    out.broken_links.push(path);
                }
                empty = false;
            } else if ft.is_dir() && !skip_hidden {
                if walk(&path, hidden, cancel, out, false) {
                    inner_empty.push(path);
                } else {
                    empty = false;
                }
            } else {
                empty = false;
            }
        }
        if empty && !top {
            // Report the outermost empty folder only.
            true
        } else {
            out.empty_dirs.extend(inner_empty);
            false
        }
    }
    walk(root, hidden, cancel, &mut out, true);
    out.empty_dirs.sort();
    out.broken_links.sort();
    out
}

/// Bytes of files and folders, for "moved 1.2 GB to the trash" (folders measured).
pub fn bytes_of(paths: &[PathBuf], cancel: &Cancel) -> u64 {
    paths
        .par_iter()
        .map(|p| match fs::symlink_metadata(p) {
            Ok(m) if m.is_dir() => size_of(p, cancel),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}
