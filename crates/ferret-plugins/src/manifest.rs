//! Plugin manifests (`plugin.toml` / `plugin.api3.toml` / `plugin.api4.toml`), actions, permissions and widgets.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::api5::{Column, Converter, PluginPlace};
use crate::form::{self, Field};
use crate::listener::Listener;
use crate::protocol::{BadgeKind, Control, ControlKind};

/// Protocol version spoken by this build.
pub const API_VERSION: u32 = 5;
/// Oldest protocol version still accepted.
pub const MIN_API_VERSION: u32 = 1;
/// What this build can do for a plugin; a manifest may `require` any of them.
pub const CAPABILITIES: &[&str] = &[
    "actions",
    "previewers",
    "blocks",
    "frames",
    "pages",
    "toolbar",
    "widgets",
    "batch",
    "permissions",
    "sandbox",
    "directories",
    "input",
    "repository",
    "marks",
    "graph",
    "result-actions",
    "next-previewer",
    "beside",
    "selected",
    "next-to-folders",
    "progress",
    "choices",
    "changes",
    "data",
    "scene",
    "session",
    "lazy-pages",
    "controls",
    "forms",
    "datagrid",
    "listeners",
    "scene-v2",
    "overlay",
    "arrange",
    "fill",
    "outline",
    "picture",
    "listener-cards",
    "columns",
    "thumbnails",
    "text",
    "places",
    "convert",
];
/// The manifests of a plugin, the newest first. An older Ferret reads `plugin.toml` and
/// refuses keys it does not know, so a plugin that wants to work on several leaves the new
/// keys in a whole second manifest.
/// The names that a manifest may have: the first that this Ferret understands is used.
pub const MANIFESTS: [&str; 4] = [
    "plugin.api5.toml",
    "plugin.api4.toml",
    "plugin.api3.toml",
    "plugin.toml",
];
/// The most controls in the header of a preview.
pub(crate) const MAX_CONTROLS: usize = 8;
/// The longest an action may ask to run.
pub(crate) const MAX_ACTION_SECS: u64 = 600;
/// Maximum `plugin.toml` manifest size.
pub(crate) const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
/// The help of a plugin is a page or two.
pub(crate) const MAX_HELP_BYTES: u64 = 256 * 1024;

pub(crate) fn is_valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum When {
    /// One or more files selected.
    #[default]
    File,
    /// One or more folders selected.
    Dir,
    /// Anything selected.
    Any,
    /// The folder background (no selection): receives the current folder.
    Background,
    /// A row of a `graph` block, whose id is sent as `target` (API 3).
    Row,
    /// A badge of a `graph` block, whose id is sent as `target` (API 3).
    Badge,
    /// Only a button above what the plugin shows, when the answer asks for it (API 3).
    Result,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub when: When,
    /// Only for these extensions (lower case, no dot); empty = all. One with a dot is the
    /// whole name of a file: `compose.yml`.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Only offered in a folder that has one of these files (API 3).
    #[serde(default)]
    pub beside: Vec<String>,
    /// Only offered with exactly this many items selected (API 3).
    #[serde(default)]
    pub selected: Option<usize>,
    /// Lucide icon name, for a toolbar button.
    #[serde(default)]
    pub icon: Option<String>,
    /// Also show it as a toolbar button (API 2).
    #[serde(default)]
    pub toolbar: bool,
    /// Called once per selected file, with a progress bar and Cancel (API 2).
    #[serde(default)]
    pub batch: bool,
    /// Ask for a text first, with this label; sent as `input` (API 3).
    #[serde(default)]
    pub input: Option<String>,
    /// Only offered inside, or outside, a Git repository. Inside, the write permission
    /// covers the whole repository (API 3).
    #[serde(default)]
    pub repository: Option<Side>,
    /// Ask "are you sure?" first, with this text (API 3). `{name}` is the badge or the row.
    #[serde(default)]
    pub confirm: Option<String>,
    /// It only shows something: its window is brought up to date after changes (API 3).
    #[serde(default)]
    pub reads: bool,
    /// For `when = "badge"`: only for badges of these kinds (API 3).
    #[serde(default)]
    pub badges: Vec<BadgeKind>,
    /// How long it may take, when 30 seconds are not enough (API 3).
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    /// The title, input label and question in other languages, by code: `{ es = "…" }` (API 3).
    #[serde(default)]
    pub titles: BTreeMap<String, String>,
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    #[serde(default)]
    pub confirms: BTreeMap<String, String>,
    /// A form to fill in first; sent as `form` (API 4).
    #[serde(default)]
    pub fields: Vec<Field>,
}

impl Action {
    /// Whether it is for a file with this name, by its extension or by all of it.
    pub fn takes(&self, name: &str) -> bool {
        let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or_default();
        self.extensions.is_empty()
            || self
                .extensions
                .iter()
                .any(|x| x.eq_ignore_ascii_case(if x.contains('.') { name } else { ext }))
    }

    /// Whether the folder has what [`Action::beside`] asks for.
    pub fn fits_in(&self, folder: &Path) -> bool {
        // Names only: a path could look anywhere.
        let mut names = self.beside.iter().filter(|n| !n.contains(['/', '\\']));
        self.beside.is_empty() || names.any(|n| folder.join(n).is_file())
    }

    pub fn title_in(&self, language: &str) -> &str {
        self.titles.get(language).unwrap_or(&self.title)
    }

    pub fn input_in(&self, language: &str) -> Option<&str> {
        let input = self.input.as_deref()?;
        Some(self.inputs.get(language).map_or(input, String::as_str))
    }

    pub fn confirm_in(&self, language: &str) -> Option<&str> {
        let confirm = self.confirm.as_deref()?;
        Some(self.confirms.get(language).map_or(confirm, String::as_str))
    }

    pub fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_secs.unwrap_or(30).clamp(1, MAX_ACTION_SECS))
    }
}

/// Where a repository action is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Inside,
    Outside,
}

/// The Git repository a path is in: the nearest folder above with a `.git`.
pub fn repository_of(path: &Path) -> Option<&Path> {
    path.ancestors().find(|p| p.join(".git").exists())
}

/// The folders git writes to in a repository: its own and, for a linked worktree or a
/// submodule, the ones its `.git` file names.
pub(crate) fn repository_folders(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.to_path_buf()];
    let named = |file: PathBuf, prefix: &str| -> Option<PathBuf> {
        let text = std::fs::read_to_string(&file).ok()?;
        let target = file.parent()?.join(text.trim().strip_prefix(prefix)?.trim());
        target.canonicalize().ok()
    };
    let git = root.join(".git");
    if git.is_file()
        && let Some(dir) = named(git, "gitdir:")
    {
        let common = named(dir.join("commondir"), "").unwrap_or_else(|| dir.clone());
        // Only a real repository: the file could name any folder.
        if dir.join("HEAD").is_file() && common.join("objects").is_dir() {
            out.extend([dir, common]);
        }
    }
    out
}

/// What a plugin may do beyond reading the files it is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    /// Read any file (always allowed, read-only).
    Read,
    /// Change files in the folder it is run on.
    Write,
    /// Use the network.
    Network,
    /// Run other programs.
    Exec,
}

impl Permission {
    pub const ALL: [Self; 4] = [Self::Read, Self::Write, Self::Network, Self::Exec];

    /// For the consent prompt: what it lets the plugin do.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Read => "Read your files",
            Self::Write => "Change files in the folder you run it on",
            Self::Network => "Use the internet",
            Self::Exec => "Run other programs",
        }
    }

    /// Whether the user is asked before granting it.
    pub fn needs_consent(self) -> bool {
        !matches!(self, Self::Read)
    }
}

/// Where a widget is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    /// A card in My PC.
    #[default]
    MyPc,
    /// A line in the sidebar.
    Sidebar,
}

/// A card in My PC filled by the plugin (`widget/render`, API 2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Widget {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub place: Place,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Previewer {
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Preview folders (Git repositories and similar). API 2.
    #[serde(default)]
    pub directories: bool,
    /// It gives the pages of a document when they are looked at (`preview/page`, API 4).
    #[serde(default)]
    pub lazy_pages: bool,
    /// What the user can choose in the header of the preview, sent as `options` (API 4).
    #[serde(default)]
    pub controls: Vec<Control>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub api: u32,
    /// Program and arguments, e.g. `["python3", "main.py"]`.
    pub command: Vec<String>,
    #[serde(default)]
    pub actions: Vec<Action>,
    #[serde(default)]
    pub previewers: Vec<Previewer>,
    /// Capabilities it cannot work without (see [`CAPABILITIES`]).
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    #[serde(default)]
    pub widgets: Vec<Widget>,
    /// Marks the files of the folders inside a Git repository (`folder/marks`, API 3).
    #[serde(default)]
    pub marks: bool,
    /// The program answers one request after another until its input ends, so it is kept
    /// ready between them (API 4).
    #[serde(default)]
    pub session: bool,
    /// What it can do in the background, when the user turns it on (API 4).
    #[serde(default)]
    pub listeners: Vec<Listener>,
    /// Columns that the list may have (API 5).
    #[serde(default)]
    pub columns: Vec<Column>,
    /// The extensions whose small picture it gives (API 5).
    #[serde(default)]
    pub thumbnails: Vec<String>,
    /// The extensions whose text it gives to the search (API 5).
    #[serde(default)]
    pub text: Vec<String>,
    /// Places that are browsed as folders (API 5).
    #[serde(default)]
    pub places: Vec<PluginPlace>,
    /// What it turns into other formats (API 5).
    #[serde(default)]
    pub converters: Vec<Converter>,
}

impl Manifest {
    /// What is wrong in the parts of API 4, if anything.
    pub(crate) fn check_api_4(&self) -> Result<(), String> {
        if self.api < 4 {
            let used = [
                ("session", self.session),
                ("lazy_pages", self.previewers.iter().any(|p| p.lazy_pages)),
                ("fields", self.actions.iter().any(|a| !a.fields.is_empty())),
                ("listeners", !self.listeners.is_empty()),
                ("controls", self.previewers.iter().any(|p| !p.controls.is_empty())),
            ];
            if let Some((key, _)) = used.iter().find(|(_, used)| *used) {
                return Err(format!("\"{key}\" needs api = 4"));
            }
        }
        for action in &self.actions {
            form::check(&action.fields).map_err(|e| format!("action \"{}\": {e}", action.id))?;
            if action.input.is_some() && !action.fields.is_empty() {
                return Err(format!("action \"{}\" has both input and fields", action.id));
            }
        }
        for (i, listener) in self.listeners.iter().enumerate() {
            if !is_valid_id(&listener.id) || self.listeners[..i].iter().any(|l| l.id == listener.id) {
                return Err("listener ids must be different and [A-Za-z0-9_-]+".into());
            }
        }
        for previewer in &self.previewers {
            if previewer.controls.len() > MAX_CONTROLS {
                return Err(format!("a previewer has at most {MAX_CONTROLS} controls"));
            }
            for (i, control) in previewer.controls.iter().enumerate() {
                if !is_valid_id(&control.id) || previewer.controls[..i].iter().any(|c| c.id == control.id) {
                    return Err("control ids must be different and [A-Za-z0-9_-]+".into());
                }
                if control.options.is_empty() && matches!(control.kind, ControlKind::Choice | ControlKind::Chips) {
                    return Err(format!("control \"{}\" has no options", control.id));
                }
            }
        }
        Ok(())
    }

    /// Permissions to ask the user for.
    pub fn consent_needed(&self) -> Vec<Permission> {
        let mut p: Vec<Permission> = self.permissions.iter().copied().filter(|p| p.needs_consent()).collect();
        p.sort();
        p.dedup();
        p
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("{0}: {1}")]
    Manifest(PathBuf, String),
    #[error("cannot start plugin: {0}")]
    Spawn(std::io::Error),
    #[error("plugin did not answer within {0:?}")]
    Timeout(std::time::Duration),
    #[error("plugin answered nothing")]
    NoResponse,
    #[error("invalid response: {0}")]
    Protocol(String),
    #[error("plugin error: {0}")]
    Remote(String),
    #[error("cancelled")]
    Cancelled,
}
