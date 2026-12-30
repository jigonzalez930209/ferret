//! Two folders that are kept the same: what would have to be done, seen before it is done.
//!
//! What both had the last time is written down. Without it a file that is only on one side
//! could be a new one or one that was deleted on the other, and nobody could tell.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::i18n::tr;
use crate::trf;
use crate::worker::Cancel;

/// A pair of folders, saved in the settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pair {
    pub name: String,
    pub left: PathBuf,
    pub right: PathBuf,
    /// What changes on the right also goes to the left.
    pub both_ways: bool,
    /// What is deleted on one side goes to the trash on the other.
    pub deletions: bool,
}

impl Pair {
    pub fn title(&self) -> String {
        let of = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
        match self.name.trim() {
            "" => {
                let arrow = if self.both_ways { "↔" } else { "→" };
                let [left, right] = [&self.left, &self.right].map(|p| of(p).unwrap_or_default());
                format!("{left} {arrow} {right}")
            }
            name => name.to_owned(),
        }
    }

    /// Why these two folders cannot be a pair.
    pub fn problem(&self) -> Option<&'static str> {
        if !self.left.is_absolute() || !self.right.is_absolute() {
            return Some(tr("Write the two folders, from the beginning of their paths."));
        }
        (self.left.starts_with(&self.right) || self.right.starts_with(&self.left))
            .then(|| tr("One folder is inside the other."))
    }
}

/// How a file was, to know if it has changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    kind: Kind,
    /// Of a link, a number that comes from where it goes.
    size: u64,
    /// Seconds. Zero for what is not a file.
    time: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    File,
    Folder,
    Link,
}

/// Other file systems keep the time with less detail.
const SLACK: i64 = 2;

impl Stamp {
    fn is(&self, other: &Self) -> bool {
        self.kind == other.kind && self.size == other.size && (self.time - other.time).abs() <= SLACK
    }
}

/// What both folders had the last time, with how it was on each side.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Seen(BTreeMap<String, [Stamp; 2]>);

type Side = BTreeMap<PathBuf, Stamp>;

fn key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    ToRight,
    ToLeft,
    TrashLeft,
    TrashRight,
    /// It stays as it is on both sides.
    Leave,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// From both folders. Of a folder, with everything in it.
    pub path: PathBuf,
    pub act: Act,
    pub folder: bool,
    pub bytes: u64,
    /// It changed on both sides: the user says which one stays.
    pub clash: bool,
    /// The left one is the newer.
    pub left_newer: bool,
}

/// Everything below a folder. It fails if some part cannot be read: what is not seen would be
/// taken for deleted.
fn scan(root: &Path, cancel: &Cancel) -> Result<Side, String> {
    let mut side = Side::new();
    let mut left = vec![PathBuf::new()];
    while let Some(dir) = left.pop() {
        let at = root.join(&dir);
        let why = |e: std::io::Error| format!("{}: {e}", at.display());
        for entry in fs::read_dir(&at).map_err(why)? {
            if cancel.is_cancelled() {
                return Err(tr("cancelled").to_owned());
            }
            let entry = entry.map_err(why)?;
            let name = entry.file_name();
            if name.to_string_lossy().ends_with(".ferret-part") {
                continue;
            }
            let path = dir.join(name);
            let meta = entry.metadata().map_err(why)?;
            let stamp = if meta.is_symlink() {
                let target = fs::read_link(entry.path()).map_err(why)?;
                let bytes = target.as_os_str().as_encoded_bytes();
                let size = bytes.iter().fold(7u64, |n, b| n.wrapping_mul(31) ^ u64::from(*b));
                Stamp {
                    kind: Kind::Link,
                    size,
                    time: 0,
                }
            } else if meta.is_dir() {
                left.push(path.clone());
                Stamp {
                    kind: Kind::Folder,
                    size: 0,
                    time: 0,
                }
            } else {
                let time = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
                Stamp {
                    kind: Kind::File,
                    size: meta.len(),
                    time: time.map_or(0, |t| i64::try_from(t.as_secs()).unwrap_or(0)),
                }
            };
            side.insert(path, stamp);
        }
    }
    Ok(side)
}

/// Both sides now. A folder that is suddenly empty is more likely a drive that is not there.
fn sides(pair: &Pair, seen: &Seen, cancel: &Cancel) -> Result<[Side; 2], String> {
    let [left, right] = [&pair.left, &pair.right].map(|root| {
        let side = scan(root, cancel)?;
        if side.is_empty() && !seen.0.is_empty() {
            return Err(trf!(
                "{path} is empty, and it was not the last time. Is its drive connected?",
                path = root.display()
            ));
        }
        Ok(side)
    });
    Ok([left?, right?])
}

/// What has to be done so that both are the same. What they have the same is written down in
/// `config`, for the next time.
pub fn compare(config: &Path, pair: &Pair, cancel: &Cancel) -> Result<Vec<Step>, String> {
    let seen = recall(config, pair);
    let [left, right] = sides(pair, &seen, cancel)?;
    let plan = steps(pair, &seen, &left, &right);
    keep(config, pair, &joined(seen, &left, &right))?;
    Ok(plan)
}

fn act_of(pair: &Pair, l: Option<&Stamp>, r: Option<&Stamp>, seen: Option<&[Stamp; 2]>) -> Option<(Act, bool)> {
    let changed = |now: &Stamp, i: usize| seen.is_none_or(|s| s.get(i).is_none_or(|was| !was.is(now)));
    let sure = |act| Some((act, false));
    match (l, r) {
        (Some(l), Some(r)) if l.is(r) => None,
        // A file on one side and a folder on the other: nobody but the user can join them.
        (Some(l), Some(r)) if l.kind != r.kind => Some((Act::Leave, true)),
        (Some(l), Some(r)) => match (changed(l, 0), changed(r, 1), seen.is_some()) {
            (true, false, _) => sure(Act::ToRight),
            (false, true, _) if pair.both_ways => sure(Act::ToLeft),
            // The first time, the newer one is the good one.
            (_, _, false) if l.time > r.time + SLACK => sure(Act::ToRight),
            (_, _, false) if r.time > l.time + SLACK && pair.both_ways => sure(Act::ToLeft),
            _ => Some((Act::Leave, true)),
        },
        (Some(l), None) => {
            let deleted = pair.both_ways && pair.deletions && !changed(l, 0);
            sure(if deleted { Act::TrashLeft } else { Act::ToRight })
        }
        (None, Some(r)) if pair.both_ways => {
            let deleted = pair.deletions && !changed(r, 1);
            sure(if deleted { Act::TrashRight } else { Act::ToLeft })
        }
        (None, Some(_)) if pair.deletions => sure(Act::TrashRight),
        _ => None,
    }
}

fn steps(pair: &Pair, seen: &Seen, left: &Side, right: &Side) -> Vec<Step> {
    let mut all: BTreeMap<&PathBuf, Option<Step>> = BTreeMap::new();
    for path in left.keys().chain(right.keys()) {
        let (l, r) = (left.get(path), right.get(path));
        let act = act_of(pair, l, r, seen.0.get(&key(path)));
        let of = |s: Option<&Stamp>| s.filter(|s| s.kind == Kind::File).map_or(0, |s| s.size);
        let step = act.map(|(act, clash)| Step {
            path: path.clone(),
            act,
            folder: l.or(r).is_some_and(|s| s.kind == Kind::Folder),
            bytes: match act {
                Act::ToLeft | Act::TrashRight => of(r),
                Act::Leave => of(l).max(of(r)),
                _ => of(l),
            },
            clash,
            left_newer: l.zip(r).is_some_and(|(l, r)| l.time > r.time),
        });
        all.insert(path, step);
    }
    // A whole folder is one thing to do. If something in it needs another one, each goes alone.
    let mut out: Vec<Step> = Vec::new();
    let mut whole: Option<PathBuf> = None;
    for (path, step) in &all {
        if whole.as_ref().is_some_and(|w| path.starts_with(w)) {
            continue;
        }
        let Some(step) = step else { continue };
        let mut step = step.clone();
        if step.folder && !step.clash {
            let inside = all.range::<PathBuf, _>(*path..).skip(1);
            let inside: Vec<_> = inside.take_while(|(p, _)| p.starts_with(path)).collect();
            if !inside
                .iter()
                .all(|(_, s)| s.as_ref().is_some_and(|s| s.act == step.act))
            {
                continue;
            }
            step.bytes = inside.iter().filter_map(|(_, s)| s.as_ref()).map(|s| s.bytes).sum();
            whole = Some((*path).clone());
        }
        out.push(step);
    }
    out
}

/// What was done with a plan before the copies: the folders where they go, and the trash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ready {
    /// From where to where.
    pub to_right: Vec<(PathBuf, PathBuf)>,
    pub to_left: Vec<(PathBuf, PathBuf)>,
    pub trashed: Vec<PathBuf>,
    pub problem: Option<String>,
}

/// Moves to the trash what has to go, and leaves the rest ready to be copied.
pub fn prepare(pair: &Pair, steps: &[Step]) -> Ready {
    let mut ready = Ready::default();
    let mut gone = Vec::new();
    for step in steps {
        let (l, r) = (pair.left.join(&step.path), pair.right.join(&step.path));
        let (from, to, list) = match step.act {
            Act::Leave => continue,
            Act::TrashLeft => {
                gone.push(l);
                continue;
            }
            Act::TrashRight => {
                gone.push(r);
                continue;
            }
            Act::ToRight => (l, r, &mut ready.to_right),
            Act::ToLeft => (r, l, &mut ready.to_left),
        };
        if let Some(folder) = to.parent()
            && let Err(e) = fs::create_dir_all(folder)
        {
            ready.problem = Some(format!("{}: {e}", folder.display()));
            continue;
        }
        list.push((from, to));
    }
    if !gone.is_empty() {
        let done = crate::ops::trash_each(&gone);
        ready.trashed = done.moved;
        ready.problem = done.why.or(ready.problem);
    }
    ready
}

/// Where what both had is written down, in the folder of the settings.
fn memory(config: &Path, pair: &Pair) -> PathBuf {
    let id = format!("{}\n{}", pair.left.display(), pair.right.display());
    let id = blake3::hash(id.as_bytes()).to_hex();
    config
        .join("synchronized")
        .join(format!("{}.json", id.get(..16).unwrap_or_default()))
}

fn recall(config: &Path, pair: &Pair) -> Seen {
    let text = fs::read(memory(config, pair)).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

/// Writes down what both have now. What is still different stays as it was: the next time it
/// is told again.
pub fn remember(config: &Path, pair: &Pair, cancel: &Cancel) -> Result<(), String> {
    compare(config, pair, cancel).map(|_| ())
}

fn keep(config: &Path, pair: &Pair, seen: &Seen) -> Result<(), String> {
    let file = memory(config, pair);
    let text = |e: std::io::Error| e.to_string();
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(text)?;
    }
    let part = file.with_extension("part");
    fs::write(&part, serde_json::to_vec(seen).map_err(|e| e.to_string())?).map_err(text)?;
    fs::rename(&part, &file).map_err(text)
}

fn joined(mut seen: Seen, left: &Side, right: &Side) -> Seen {
    let mut next = Seen::default();
    for path in left.keys().chain(right.keys()) {
        let key = key(path);
        let was = seen.0.remove(&key);
        let now = match (left.get(path), right.get(path)) {
            (Some(l), Some(r)) if l.is(r) => Some([*l, *r]),
            _ => was,
        };
        if let Some(now) = now {
            next.0.insert(key, now);
        }
    }
    next
}

/// Forgets a pair that is removed. Its folders stay.
pub fn forget(config: &Path, pair: &Pair) {
    let _ = fs::remove_file(memory(config, pair));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    struct Two {
        tmp: tempfile::TempDir,
        pair: Pair,
    }

    impl Two {
        fn new(both_ways: bool, deletions: bool) -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let pair = Pair {
                left: tmp.path().join("l"),
                right: tmp.path().join("r"),
                both_ways,
                deletions,
                ..Default::default()
            };
            fs::create_dir_all(&pair.left).unwrap();
            fs::create_dir_all(&pair.right).unwrap();
            Self { tmp, pair }
        }

        /// `age` in minutes.
        fn put(&self, path: &str, text: &str, age: u64) {
            let path = self.tmp.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            let time = SystemTime::now() - Duration::from_secs(age * 60);
            let file = fs::File::options().write(true).open(path).unwrap();
            file.set_modified(time).unwrap();
        }

        fn gone(&self, path: &str) {
            let path = self.tmp.path().join(path);
            if path.is_dir() {
                fs::remove_dir_all(path).unwrap();
            } else {
                fs::remove_file(path).unwrap();
            }
        }

        fn plan(&self) -> Vec<(String, Act)> {
            let steps = compare(self.tmp.path(), &self.pair, &Cancel::new()).unwrap();
            steps
                .into_iter()
                .map(|s| (s.path.to_string_lossy().replace('\\', "/"), s.act))
                .collect()
        }

        fn remember(&self) {
            remember(self.tmp.path(), &self.pair, &Cancel::new()).unwrap();
        }
    }

    fn of(list: &[(&str, Act)]) -> Vec<(String, Act)> {
        list.iter().map(|(p, a)| ((*p).to_owned(), *a)).collect()
    }

    #[test]
    fn the_first_time_nothing_is_deleted_and_the_newer_stays() {
        let two = Two::new(true, true);
        two.put("l/new/deep/a", "a", 0);
        two.put("l/both", "same", 5);
        two.put("r/both", "same", 5);
        two.put("l/old", "1", 50);
        two.put("r/old", "22", 5);
        two.put("r/theirs", "t", 5);
        two.put("l/odd", "1", 5);
        two.put("r/odd", "22", 5);
        assert_eq!(
            two.plan(),
            of(&[
                ("new", Act::ToRight),
                ("odd", Act::Leave),
                ("old", Act::ToLeft),
                ("theirs", Act::ToLeft),
            ])
        );
    }

    #[test]
    fn what_was_deleted_is_told_from_what_is_new() {
        let two = Two::new(true, true);
        for side in ["l", "r"] {
            for name in ["a", "b", "c", "dir/x", "dir/y", "gone/x"] {
                two.put(&format!("{side}/{name}"), "1", 60);
            }
        }
        assert!(two.plan().is_empty());
        two.remember();
        two.gone("l/a");
        two.gone("r/gone");
        two.put("l/b", "changed", 1);
        two.put("r/b", "changed too", 2);
        two.put("r/c", "only here", 1);
        // Deleted on one side and changed on the other: what was changed is not lost.
        two.gone("l/dir");
        two.put("r/dir/x", "changed", 1);
        two.put("l/fresh", "1", 1);
        let expected = of(&[
            ("a", Act::TrashRight),
            ("b", Act::Leave),
            ("c", Act::ToLeft),
            ("dir/x", Act::ToLeft),
            ("dir/y", Act::TrashRight),
            ("fresh", Act::ToRight),
            ("gone", Act::TrashLeft),
        ]);
        assert_eq!(two.plan(), expected);
        two.remember();
        assert_eq!(two.plan(), expected, "what was not done is told again");
        let mut two = two;
        two.pair.deletions = false;
        let acts = two.plan();
        assert!(acts.contains(&("a".into(), Act::ToLeft)) && acts.contains(&("gone".into(), Act::ToRight)));
    }

    #[test]
    fn one_way_never_touches_the_left() {
        let mut two = Two::new(false, false);
        two.put("l/a", "new", 1);
        two.put("r/a", "old", 60);
        two.put("r/extra", "x", 1);
        two.put("l/b", "1", 60);
        two.put("r/b", "changed there", 1);
        assert_eq!(two.plan(), of(&[("a", Act::ToRight), ("b", Act::Leave)]));
        two.pair.deletions = true;
        assert!(two.plan().contains(&("extra".into(), Act::TrashRight)));
    }

    #[test]
    fn a_drive_that_is_not_there_deletes_nothing() {
        let two = Two::new(true, true);
        two.put("l/a", "1", 5);
        two.put("r/a", "1", 5);
        two.remember();
        two.gone("r/a");
        assert!(compare(two.tmp.path(), &two.pair, &Cancel::new()).is_err());
        two.gone("r");
        assert!(compare(two.tmp.path(), &two.pair, &Cancel::new()).is_err());
        assert!(remember(two.tmp.path(), &two.pair, &Cancel::new()).is_err());
    }

    #[test]
    fn ready_to_copy() {
        let two = Two::new(true, false);
        two.put("l/a/b/c", "1", 5);
        two.put("r/a/other", "1", 5);
        let steps = compare(two.tmp.path(), &two.pair, &Cancel::new()).unwrap();
        let ready = prepare(&two.pair, &steps);
        assert_eq!(
            ready.to_right,
            [(two.pair.left.join("a/b"), two.pair.right.join("a/b"))]
        );
        assert_eq!(
            ready.to_left,
            [(two.pair.right.join("a/other"), two.pair.left.join("a/other"))]
        );
        assert!(ready.trashed.is_empty() && ready.problem.is_none());
    }
}
