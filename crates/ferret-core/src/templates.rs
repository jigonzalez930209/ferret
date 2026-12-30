//! Files to start from: those in the folder of templates of the system.
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::i18n::tr;
use crate::ops;

/// More than these are not a menu.
const MOST: usize = 100;

/// `~/Templates` and its like, or one of Ferret when the system has none.
pub fn folder() -> Option<PathBuf> {
    // A system without it says that it is the personal folder.
    let of_system = dirs::template_dir().filter(|d| Some(d) != dirs::home_dir().as_ref());
    of_system.or_else(|| dirs::data_dir().map(|d| d.join("ferret-rs").join("templates")))
}

/// The files and folders in `folder`, by name.
pub fn list(folder: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let shown = |p: &PathBuf| p.file_name().is_some_and(|n| !n.to_string_lossy().starts_with('.'));
    let mut all: Vec<PathBuf> = read.flatten().map(|e| e.path()).filter(shown).take(MOST).collect();
    all.sort_by(|a, b| crate::entry::natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
    all
}

/// Those of the system, for a menu: read again when the last time is a while ago.
pub fn known() -> Vec<PathBuf> {
    static LAST: Mutex<Option<(Instant, Vec<PathBuf>)>> = Mutex::new(None);
    let Ok(mut last) = LAST.lock() else {
        return Vec::new();
    };
    if let Some((at, all)) = last.as_ref()
        && at.elapsed() < Duration::from_secs(2)
    {
        return all.clone();
    }
    let all = crate::worker::soon(|| folder().map(|f| list(&f)).unwrap_or_default()).unwrap_or_default();
    *last = Some((Instant::now(), all.clone()));
    all
}

/// A new file (or folder) in `dir`, with what `template` has. Nothing is overwritten.
pub fn make(template: &Path, dir: &Path, name: &str) -> Result<PathBuf> {
    if template.is_dir() {
        let made = ops::create_dir(dir, name)?;
        return fill(template, &made).map(|()| made.clone()).inspect_err(|_| {
            // It was made here a moment ago, and it is not complete.
            let _ = std::fs::remove_dir_all(&made);
        });
    }
    let mut from = std::fs::File::open(template).map_err(|e| Error::io(template, e))?;
    let made = ops::create_file(dir, name)?;
    let written = std::fs::OpenOptions::new()
        .write(true)
        .open(&made)
        .and_then(|mut to| std::io::copy(&mut from, &mut to));
    match written {
        Ok(_) => Ok(made),
        Err(e) => {
            let _ = std::fs::remove_file(&made);
            Err(Error::io(&made, e))
        }
    }
}

fn fill(from: &Path, to: &Path) -> Result<()> {
    for item in std::fs::read_dir(from).map_err(|e| Error::io(from, e))? {
        let item = item.map_err(|e| Error::io(from, e))?;
        let (path, there) = (item.path(), to.join(item.file_name()));
        let kind = item.file_type().map_err(|e| Error::io(&path, e))?;
        if kind.is_dir() {
            std::fs::create_dir(&there).map_err(|e| Error::io(&there, e))?;
            fill(&path, &there)?;
        } else if kind.is_file() {
            std::fs::copy(&path, &there).map_err(|e| Error::io(&path, e))?;
        }
    }
    Ok(())
}

/// Keeps a copy of `file` among the templates.
pub fn add(file: &Path) -> Result<PathBuf> {
    let folder = folder().ok_or_else(|| Error::Invalid(tr("this system has no folder for templates").into()))?;
    add_to(&folder, file)
}

fn add_to(folder: &Path, file: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(folder).map_err(|e| Error::io(folder, e))?;
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned());
    let to = ops::unique_path(folder, &name.unwrap_or_default());
    let name = to.file_name().map(|n| n.to_string_lossy().into_owned());
    make(file, folder, &name.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_new_file_starts_as_its_template() {
        let tmp = tempfile::tempdir().unwrap();
        let (templates, here) = (tmp.path().join("t"), tmp.path().join("here"));
        fs::create_dir(&here).unwrap();
        fs::write(here.join("letter.txt"), "Dear").unwrap();
        fs::create_dir_all(here.join("project/src")).unwrap();
        fs::write(here.join("project/src/main"), "x").unwrap();
        for what in ["letter.txt", "letter.txt", "project"] {
            add_to(&templates, &here.join(what)).unwrap();
        }
        fs::write(templates.join(".hidden"), "").unwrap();
        let names: Vec<_> = list(&templates)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["letter (2).txt", "letter.txt", "project"]);

        let new = make(&templates.join("letter.txt"), &here, "to Ana.txt").unwrap();
        assert_eq!(fs::read_to_string(new).unwrap(), "Dear");
        let new = make(&templates.join("project"), &here, "mine").unwrap();
        assert_eq!(fs::read_to_string(new.join("src/main")).unwrap(), "x");
        // What is there stays.
        fs::write(here.join("to Ana.txt"), "changed").unwrap();
        assert!(make(&templates.join("letter.txt"), &here, "to Ana.txt").is_err());
        assert!(make(&templates.join("project"), &here, "mine").is_err());
        assert_eq!(fs::read_to_string(here.join("to Ana.txt")).unwrap(), "changed");
        assert!(here.join("mine/src/main").exists());
    }
}
