//! Automation rules: when files appear in a folder (trigger), and they match
//! (conditions), do something with them (action).
//!
//! Every run is planned first ([`plan`]), so the user can see what a rule would do
//! before it does anything (dry run). [`apply`] carries a plan out and returns log
//! entries that can be undone ([`undo`]). Files still being written (recent, or with
//! a partial-download name) are left until they settle.
use crate::i18n::tr;
use crate::trf;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::usage::{FileKind, kind_of};
use crate::worker::Cancel;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub name: String,
    pub enabled: bool,
    /// The folder it watches.
    pub folder: PathBuf,
    /// Run by itself when files appear (otherwise only from "Run now").
    pub watch: bool,
    /// All must match.
    pub conditions: Vec<Condition>,
    pub action: RuleAction,
    /// Do at once what a plugin proposes, without asking, when it stays in the folder.
    pub auto_apply: bool,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            name: tr("New rule").into(),
            enabled: true,
            folder: dirs::download_dir().unwrap_or_default(),
            watch: true,
            conditions: Vec::new(),
            action: RuleAction::OrganizeByType,
            auto_apply: false,
        }
    }
}

/// The files that each rule has already seen, so that the ones that stay in the folder (copied,
/// or given to a plugin) are not done again and again while it is watched.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Seen(HashMap<String, HashMap<PathBuf, (u64, u64)>>);

impl Seen {
    /// The same folder and action are the same rule.
    fn key(rule: &Rule) -> String {
        let what = serde_json::to_string(&(&rule.folder, &rule.action)).unwrap_or_default();
        blake3::hash(what.as_bytes()).to_hex()[..16].to_owned()
    }

    fn stamp(path: &Path) -> Option<(u64, u64)> {
        let meta = std::fs::metadata(path).ok()?;
        let time = meta.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?;
        Some((time.as_secs(), meta.len()))
    }

    /// The steps for files that are new, or that have changed.
    pub fn only_new(&self, rule: &Rule, mut steps: Vec<Step>) -> Vec<Step> {
        if let Some(seen) = self.0.get(&Self::key(rule)) {
            steps.retain(|s| seen.get(&s.src).copied() != Self::stamp(&s.src));
        }
        steps
    }

    /// Those that are done, and forgets the ones that are gone.
    pub fn remember(&mut self, rule: &Rule, steps: &[Step]) {
        let seen = self.0.entry(Self::key(rule)).or_default();
        for step in steps {
            if let Some(stamp) = Self::stamp(&step.src) {
                seen.insert(step.src.clone(), stamp);
            }
        }
        seen.retain(|path, _| path.exists());
    }

    /// Forgets the rules that are not in `rules` any more.
    pub fn keep_only(&mut self, rules: &[Rule]) {
        let keys: Vec<String> = rules.iter().map(Self::key).collect();
        self.0.retain(|key, _| keys.contains(key));
    }
}

/// A new name or place for a file that a plugin proposes, waiting for the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    /// Seconds since 1970.
    pub time: u64,
    pub rule: String,
    /// The plugin and the action of the rule.
    pub action: RuleAction,
    pub from: PathBuf,
    pub to: PathBuf,
    /// Not marked, it stays when the others are accepted.
    pub marked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "type", content = "value")]
pub enum Condition {
    /// Extensions without the dot, any case.
    Extension(Vec<String>),
    /// Part of the name, any case.
    NameContains(String),
    Kind(FileKind),
    LargerThanMb(u64),
    SmallerThanMb(u64),
    OlderThanDays(u32),
}

impl Condition {
    pub fn describe(&self) -> String {
        match self {
            Self::Extension(e) => format!("is .{}", e.join(", .")),
            Self::NameContains(s) => trf!("name contains \"{s}\"", s = s),
            Self::Kind(k) => trf!("is in {what}", what = k.label()),
            Self::LargerThanMb(m) => trf!("is larger than {m} MB", m = m),
            Self::SmallerThanMb(m) => trf!("is smaller than {m} MB", m = m),
            Self::OlderThanDays(d) => trf!("was changed more than {d} days ago", d = d),
        }
    }

    fn matches(&self, path: &Path, meta: &std::fs::Metadata, now: SystemTime) -> bool {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        match self {
            Self::Extension(exts) => {
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                exts.iter()
                    .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(&ext))
            }
            Self::NameContains(s) => !s.is_empty() && name.contains(&s.to_lowercase()),
            Self::Kind(k) => kind_of(path) == *k,
            Self::LargerThanMb(mb) => meta.len() > mb * 1_000_000,
            Self::SmallerThanMb(mb) => meta.len() < mb * 1_000_000,
            Self::OlderThanDays(days) => meta
                .modified()
                .ok()
                .and_then(|m| now.duration_since(m).ok())
                .is_some_and(|age| age > Duration::from_secs(u64::from(*days) * 86_400)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "type", content = "value")]
pub enum RuleAction {
    MoveTo(PathBuf),
    CopyTo(PathBuf),
    /// Into `Pictures/`, `Documents/`, `Video/`… inside the watched folder.
    OrganizeByType,
    /// Archives into a new folder next to them.
    Extract,
    Trash,
    /// A plugin action, run by the app with the file.
    Plugin {
        plugin: String,
        action: String,
    },
}

impl RuleAction {
    pub fn describe(&self) -> String {
        match self {
            Self::MoveTo(d) => trf!("move it to {path}", path = d.display()),
            Self::CopyTo(d) => trf!("copy it to {path}", path = d.display()),
            Self::OrganizeByType => tr("sort it into a folder for its type").into(),
            Self::Extract => tr("extract it").into(),
            Self::Trash => tr("move it to the trash").into(),
            Self::Plugin { plugin, action } => trf!("run {plugin} / {action} on it", plugin = plugin, action = action),
        }
    }
}

/// One thing a rule will do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub src: PathBuf,
    /// Where it goes (moves, copies, extraction); None for trash and plugins.
    pub dest: Option<PathBuf>,
    pub action: RuleAction,
}

/// Names of files still being downloaded or written.
fn is_partial(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        ".part",
        ".crdownload",
        ".download",
        ".tmp",
        ".ferret-part",
        ".partial",
        ".opdownload",
    ]
    .iter()
    .any(|s| lower.ends_with(s))
        || lower.starts_with(".~lock")
}

/// Folder names `OrganizeByType` sorts into.
pub fn type_folder(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Code => "Code",
        FileKind::Documents => "Documents",
        FileKind::Pictures => "Pictures",
        FileKind::Video => "Videos",
        FileKind::Audio => "Music",
        FileKind::Archives => "Archives",
        FileKind::Binaries => "Programs",
        FileKind::Other => "Other",
    }
}

/// What `rule` would do now: files directly in its folder that match, skipping those
/// changed in the last `settle` (still being written).
pub fn plan(rule: &Rule, settle: Duration) -> Vec<Step> {
    let Ok(read) = std::fs::read_dir(&rule.folder) else {
        return Vec::new();
    };
    let now = SystemTime::now();
    let mut files: Vec<(PathBuf, std::fs::Metadata)> = read
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let name = e.file_name().to_string_lossy().into_owned();
            let fresh = meta
                .modified()
                .ok()
                .and_then(|m| now.duration_since(m).ok())
                .is_none_or(|age| age < settle);
            (meta.is_file() && !name.starts_with('.') && !is_partial(&name) && !fresh).then(|| (e.path(), meta))
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
        .into_iter()
        .filter(|(p, m)| rule.conditions.iter().all(|c| c.matches(p, m, now)))
        .filter_map(|(src, _)| step_for(rule, src))
        .collect()
}

fn step_for(rule: &Rule, src: PathBuf) -> Option<Step> {
    let name = src.file_name()?.to_string_lossy().into_owned();
    let dest = match &rule.action {
        RuleAction::MoveTo(d) | RuleAction::CopyTo(d) => {
            // Already there: nothing to do (a rule moving into its own folder).
            if src.parent() == Some(d.as_path()) {
                return None;
            }
            Some(d.join(&name))
        }
        RuleAction::OrganizeByType => Some(rule.folder.join(type_folder(kind_of(&src))).join(&name)),
        RuleAction::Extract => {
            crate::archive::detect(&src)?;
            Some(rule.folder.join(crate::archive::stem_of(&src)))
        }
        RuleAction::Trash | RuleAction::Plugin { .. } => None,
    };
    Some(Step {
        src,
        dest,
        action: rule.action.clone(),
    })
}

/// One done step, kept so it can be undone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    /// Seconds since 1970.
    pub time: u64,
    pub rule: String,
    pub src: PathBuf,
    /// Where it ended up (the real name, after avoiding clashes).
    pub dest: Option<PathBuf>,
    pub action: RuleAction,
    pub error: Option<String>,
    pub undone: bool,
}

impl LogEntry {
    pub fn can_undo(&self) -> bool {
        self.error.is_none() && !self.undone && (self.dest.is_some() || self.action == RuleAction::Trash)
    }

    pub fn describe(&self) -> String {
        let name = self
            .src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let what = match (&self.action, &self.dest) {
            (RuleAction::CopyTo(_), Some(d)) => {
                trf!("Copied {name} to {parent_of}", name = name, parent_of = parent_of(d))
            }
            (RuleAction::Extract, Some(d)) => trf!("Extracted {name} into {path}", name = name, path = d.display()),
            (RuleAction::Trash, _) => trf!("Moved {name} to the trash", name = name),
            (RuleAction::Plugin { .. }, Some(d)) => trf!("{name} is now {path}", name = name, path = d.display()),
            (RuleAction::Plugin { plugin, action }, None) => trf!(
                "Ran {plugin} / {action} on {name}",
                plugin = plugin,
                action = action,
                name = name
            ),
            (_, Some(d)) => trf!("Moved {name} to {parent_of}", name = name, parent_of = parent_of(d)),
            (_, None) => name,
        };
        match &self.error {
            Some(e) => trf!("{what}: failed ({e})", what = what, e = e),
            None => what,
        }
    }
}

fn parent_of(p: &Path) -> String {
    p.parent().map(|d| d.display().to_string()).unwrap_or_default()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Moves `src` into `dest`'s folder under a free name; returns where it landed.
fn move_free(src: &Path, dest: &Path) -> std::io::Result<PathBuf> {
    let dir = dest.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let target = crate::ops::unique_path(dir, &name);
    if std::fs::rename(src, &target).is_err() {
        // Another drive: copy, then remove.
        std::fs::copy(src, &target)?;
        std::fs::remove_file(src)?;
    }
    Ok(target)
}

/// Carries out `steps` (all but plugin steps, which the app runs) and logs each one.
pub fn apply(rule: &str, steps: &[Step], cancel: &Cancel) -> Vec<LogEntry> {
    let mut log = Vec::new();
    for step in steps {
        if cancel.is_cancelled() {
            break;
        }
        if matches!(step.action, RuleAction::Plugin { .. }) {
            continue;
        }
        let result: Result<Option<PathBuf>, String> = match (&step.action, &step.dest) {
            (RuleAction::MoveTo(_) | RuleAction::OrganizeByType, Some(d)) => {
                move_free(&step.src, d).map(Some).map_err(|e| e.to_string())
            }
            (RuleAction::CopyTo(_), Some(d)) => (|| {
                let dir = d.parent().unwrap_or(Path::new("."));
                std::fs::create_dir_all(dir)?;
                let name = d
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let target = crate::ops::unique_path(dir, &name);
                std::fs::copy(&step.src, &target)?;
                Ok(Some(target))
            })()
            .map_err(|e: std::io::Error| e.to_string()),
            (RuleAction::Extract, Some(d)) => {
                let dir = d.parent().unwrap_or(Path::new("."));
                let name = d
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let target = crate::ops::unique_path(dir, &name);
                crate::archive::extract(
                    &step.src,
                    &target,
                    None,
                    None,
                    crate::archive::Limits::default(),
                    cancel,
                    &mut |_, _| {},
                )
                .map(|_| Some(target))
                .map_err(|e| e.to_string())
            }
            (RuleAction::Trash, _) => crate::ops::trash(std::slice::from_ref(&step.src))
                .map(|()| None)
                .map_err(|e| e.to_string()),
            _ => Err(tr("nothing to do").into()),
        };
        let (dest, error) = match result {
            Ok(d) => (d, None),
            Err(e) => (None, Some(e)),
        };
        log.push(LogEntry {
            time: now_secs(),
            rule: rule.to_owned(),
            src: step.src.clone(),
            dest,
            action: step.action.clone(),
            error,
            undone: false,
        });
    }
    log
}

/// Reverses a logged step: moves put back, copies and extractions removed (to the
/// trash), trashed files restored.
pub fn undo(entry: &LogEntry) -> Result<(), String> {
    if !entry.can_undo() {
        return Err(tr("this step cannot be undone").into());
    }
    match (&entry.action, &entry.dest) {
        (RuleAction::MoveTo(_) | RuleAction::OrganizeByType | RuleAction::Plugin { .. }, Some(d)) => {
            if entry.src.exists() {
                return Err(trf!("{path} exists again", path = entry.src.display()));
            }
            if let Some(dir) = entry.src.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::rename(d, &entry.src)
                .or_else(|_| std::fs::copy(d, &entry.src).and_then(|_| std::fs::remove_file(d)))
                .map_err(|e| e.to_string())
        }
        (RuleAction::CopyTo(_) | RuleAction::Extract, Some(d)) => {
            crate::ops::trash(std::slice::from_ref(d)).map_err(|e| e.to_string())
        }
        (RuleAction::Trash, _) => {
            let items = crate::cleanup::trash_list()?;
            let found: Vec<_> = items
                .into_iter()
                .filter(|t| same_place(&t.original, &entry.src))
                .max_by_key(|t| t.deleted)
                .into_iter()
                .collect();
            if found.is_empty() {
                return Err(tr("it is no longer in the trash").into());
            }
            crate::cleanup::trash_restore(&found)
        }
        _ => Err(tr("this step cannot be undone").into()),
    }
}

/// Whether two paths name the same place: the same name in the same folder, with the
/// folder compared as the system resolves it (Windows may give one path in its short
/// 8.3 form and the other in full).
fn same_place(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let folder = |p: &Path| p.parent().map(|d| d.canonicalize().unwrap_or_else(|_| d.to_path_buf()));
    a.file_name() == b.file_name() && folder(a) == folder(b)
}
