//! Columns that others fill in (the plugins): what they have for the files of the folders in
//! sight, to paint, sort and filter by it.
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

use serde::{Deserialize, Serialize};

/// The name of a column: `plugin/column`. Names are few, and kept for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct ColumnId(&'static str);

impl ColumnId {
    pub fn new(name: &str) -> Self {
        static NAMES: RwLock<BTreeSet<&'static str>> = RwLock::new(BTreeSet::new());
        let mut names = NAMES.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(name) = names.get(name) {
            return Self(name);
        }
        let name: &'static str = Box::leak(name.to_owned().into_boxed_str());
        names.insert(name);
        Self(name)
    }

    pub fn as_str(self) -> &'static str {
        self.0
    }

    /// The plugin that fills it in, and its name there.
    pub fn parts(self) -> (&'static str, &'static str) {
        self.0.split_once('/').unwrap_or(("", self.0))
    }
}

impl<'de> Deserialize<'de> for ColumnId {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        String::deserialize(from).map(|name| Self::new(&name))
    }
}

/// What a column has for a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub text: String,
    /// What it is sorted and compared by, when it is a number.
    pub number: Option<f64>,
}

type Files = HashMap<String, HashMap<ColumnId, Cell>>;

#[derive(Default)]
struct Store {
    /// The columns in use: only these are operators of a filter.
    used: Vec<ColumnId>,
    folders: HashMap<PathBuf, Files>,
}

static STORE: RwLock<Option<Store>> = RwLock::new(None);

fn change(f: impl FnOnce(&mut Store)) {
    f(STORE
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_default());
}

fn look<T>(f: impl FnOnce(&Store) -> Option<T>) -> Option<T> {
    let store = STORE.read().unwrap_or_else(PoisonError::into_inner);
    f(store.as_ref()?)
}

/// Says which columns are in use.
pub fn use_only(columns: &[ColumnId]) {
    change(|s| s.used = columns.to_vec());
}

/// Adds what is known of some files of a folder.
pub fn learn(folder: &Path, found: Files) {
    change(|s| {
        let files = s.folders.entry(folder.to_path_buf()).or_default();
        for (name, cells) in found {
            files.entry(name).or_default().extend(cells);
        }
    });
}

/// Forgets what one column has for a file, which is asked again.
pub fn forget_cell(path: &Path, column: ColumnId) {
    let Some((folder, name)) = path.parent().zip(path.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    change(|s| {
        if let Some(cells) = s.folders.get_mut(folder).and_then(|files| files.get_mut(name)) {
            cells.remove(&column);
        }
    });
}

/// Forgets every folder but these.
pub fn keep_only(folders: &[PathBuf]) {
    change(|s| s.folders.retain(|f, _| folders.contains(f)));
}

/// What a column has for a file, when it is known.
pub fn cell(path: &Path, column: ColumnId) -> Option<Cell> {
    let name = path.file_name()?.to_str()?;
    look(|s| s.folders.get(path.parent()?)?.get(name)?.get(&column).cloned())
}

/// The columns in use that are called `name`, as it is written in a filter.
pub(crate) fn called(name: &str) -> Vec<ColumnId> {
    let of = |s: &Store| {
        let right = s.used.iter().filter(|c| c.parts().1.eq_ignore_ascii_case(name));
        Some(right.copied().collect())
    };
    look(of).unwrap_or_default()
}

/// Numbers before texts. What has nothing is always compared last by who calls.
pub(crate) fn compare(a: &Cell, b: &Cell) -> Ordering {
    match (a.number, b.number) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => crate::entry::natural_cmp(&a.text, &b.text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{Sort, SortDir, SortKey, sort_with};

    #[test]
    fn files_are_sorted_and_filtered_by_a_column() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["a.x", "b.x", "c.x", "d.x"] {
            std::fs::write(tmp.path().join(name), "").unwrap();
        }
        let column = ColumnId::new("p/leaves");
        assert_eq!((column.parts(), column), (("p", "leaves"), ColumnId::new("p/leaves")));
        let one = |name: &str, n: Option<f64>, text: &str| {
            let cell = Cell {
                text: text.into(),
                number: n,
            };
            (name.to_owned(), HashMap::from([(column, cell)]))
        };
        learn(
            tmp.path(),
            HashMap::from([
                one("a.x", Some(30.0), "30"),
                one("b.x", Some(4.0), "4"),
                one("d.x", None, "Ópera"),
            ]),
        );
        use_only(&[column]);
        let mut all = crate::entry::list_dir(tmp.path(), false).unwrap();
        let mut order = |dir| {
            let key = SortKey::Column(column);
            sort_with(
                &mut all,
                Sort {
                    key,
                    dir,
                    folders_first: true,
                },
            );
            all.iter().map(|e| e.name.chars().next().unwrap()).collect::<String>()
        };
        assert_eq!(order(SortDir::Asc), "badc");
        assert_eq!(order(SortDir::Desc), "dabc", "what has nothing is last");
        let has = |q: &str| {
            let found = crate::query::filter(&all, q, std::time::SystemTime::now(), &|_| None);
            found.iter().map(|i| all[*i].name.clone()).collect::<Vec<_>>()
        };
        assert_eq!(has("leaves:>10"), ["a.x"]);
        assert_eq!(has("leaves:opera"), ["d.x"]);
        assert_eq!(crate::query::filters("leaves:4 unknown:4"), ["leaves:4"]);
        forget_cell(&tmp.path().join("a.x"), column);
        assert!(cell(&tmp.path().join("a.x"), column).is_none());
        let kept = toml::to_string(&HashMap::from([("key", SortKey::Column(column))])).unwrap();
        let back: HashMap<String, SortKey> = toml::from_str(&kept).unwrap();
        assert_eq!(back["key"], SortKey::Column(column), "{kept}");
    }
}
