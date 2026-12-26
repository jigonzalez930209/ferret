//! Ferret plugins.
//!
//! A plugin is a folder holding `plugin.toml` ([`Manifest`]) and a program. For every
//! call Ferret starts the program (working directory = the plugin folder), writes one
//! JSON-RPC 2.0 request line to its stdin and reads one response line from stdout.
//! Calls run on worker threads with a timeout; a plugin that hangs is killed. Output is
//! capped and shown as plain text. Plugins are off until the user enables them.
//!
//! API 2 adds capability negotiation (`requires` in the manifest, `params.ferret` in
//! every request), permissions, toolbar and batch actions, My PC widgets and the
//! [`sandbox`]. API 3 adds text asked before an action, actions for Git repositories,
//! marks on the files of a folder and results with blocks. Older plugins keep working.
pub mod sandbox;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Protocol version spoken by this build.
pub const API_VERSION: u32 = 3;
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
];
/// A whole second manifest, for Ferrets that speak API 3. An older one reads
/// `plugin.toml` and refuses keys it does not know, so a plugin that wants to work on
/// both leaves the new keys here.
const NEWER_MANIFEST: &str = "plugin.api3.toml";
/// The longest an action may ask to run.
const MAX_ACTION_SECS: u64 = 600;
/// The longest it may run while it tells how far it is: a long recording, a big download.
const MAX_WORKING: Duration = Duration::from_secs(12 * 3600);
/// Longest response line accepted.
pub const MAX_RESPONSE: usize = 8 * 1024 * 1024;
/// Maximum `plugin.toml` manifest size.
const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
/// The help of a plugin is a page or two.
const MAX_HELP_BYTES: u64 = 256 * 1024;
const MAX_MESSAGE_BYTES: usize = 4 * 1024;
const MAX_TEXT_BYTES: usize = 256 * 1024;
const MAX_BLOCK_BYTES: usize = 64 * 1024;
const MAX_GRAPH_ROWS: usize = 5000;
const MAX_LANES: u16 = 200;
const MAX_COLUMNS: usize = 6;
const MAX_MARKS: usize = 20_000;
const MAX_CHOICES: usize = 200;
const MAX_CHANGES: usize = 1000;
const MAX_FRAME_BYTES: u64 = 20 * 1024 * 1024;
/// Of a 3D model.
const MAX_SCENE_BYTES: u64 = 512 * 1024 * 1024;

fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn is_safe_env_var(key: &std::ffi::OsStr) -> bool {
    let Some(k) = key.to_str() else {
        return false;
    };
    // Windows writes `SystemRoot` and `ProgramData`, and takes any case.
    let k = if cfg!(windows) {
        k.to_ascii_uppercase()
    } else {
        k.to_owned()
    };
    k.starts_with("LC_")
        || k.starts_with("XDG_")
        || matches!(
            k.as_str(),
            "PATH"
                | "HOME"
                | "USER"
                | "USERNAME"
                | "USERPROFILE"
                | "LANG"
                | "TMPDIR"
                | "TEMP"
                | "TMP"
                | "SYSTEMROOT"
                | "WINDIR"
                | "PATHEXT"
                | "COMSPEC"
                | "LOCALAPPDATA"
                | "APPDATA"
                // Where programs keep their parts, as Docker does with Compose.
                | "PROGRAMDATA"
                | "PROGRAMFILES"
                | "PROGRAMFILES(X86)"
                | "PROGRAMW6432"
                | "SYSTEMDRIVE"
                | "PYTHONPATH"
                | "PYTHONUTF8"
        )
}

fn sanitize_text(s: String, max_bytes: usize) -> String {
    let mut out = String::with_capacity(s.len().min(max_bytes));
    for c in s.chars() {
        // The form feed begins another page in the text of a document.
        if c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}') {
            continue;
        }
        if out.len() + c.len_utf8() > max_bytes {
            break;
        }
        out.push(c);
    }
    out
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
fn repository_folders(root: &Path) -> Vec<PathBuf> {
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
}

impl Manifest {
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
    Timeout(Duration),
    #[error("plugin answered nothing")]
    NoResponse,
    #[error("invalid response: {0}")]
    Protocol(String),
    #[error("plugin error: {0}")]
    Remote(String),
    #[error("cancelled")]
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    pub manifest: Manifest,
    pub dir: PathBuf,
    /// How its calls are confined; set by the app from the user's choices.
    pub policy: sandbox::Policy,
    /// Language of the interface, sent in every request (`en`, `es`).
    pub language: String,
    /// Its own folder for what it keeps (a model it has downloaded): its updates do not
    /// touch it. Set by the app.
    pub data: Option<PathBuf>,
}

/// How far a plugin is with what it was asked.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Progress {
    /// From 0 to 1, when it is known.
    pub done: Option<f32>,
    pub text: String,
}

/// What comes out of a plugin: how far it is, any number of times, and then the answer.
enum Line {
    Progress(Progress),
    Answer(String),
}

fn progress_of(line: &str) -> Option<Progress> {
    #[derive(Deserialize)]
    struct Told {
        method: String,
        params: Progress,
    }
    let told: Told = serde_json::from_str(line)
        .ok()
        .filter(|t: &Told| t.method == "progress")?;
    Some(Progress {
        done: told.params.done.filter(|d| d.is_finite()).map(|d| d.clamp(0.0, 1.0)),
        text: sanitize_text(told.params.text, 512),
    })
}

impl Plugin {
    pub fn load(dir: &Path) -> Result<Self, PluginError> {
        let newer = dir.join(NEWER_MANIFEST);
        let file = if newer.is_file() {
            newer
        } else {
            dir.join("plugin.toml")
        };
        let meta = std::fs::metadata(&file).map_err(|e| PluginError::Manifest(file.clone(), e.to_string()))?;
        if meta.len() > MAX_MANIFEST_BYTES {
            return Err(PluginError::Manifest(file, "plugin.toml is too large".into()));
        }
        let text = std::fs::read_to_string(&file).map_err(|e| PluginError::Manifest(file.clone(), e.to_string()))?;
        let manifest: Manifest =
            toml::from_str(&text).map_err(|e| PluginError::Manifest(file.clone(), e.to_string()))?;
        if !(MIN_API_VERSION..=API_VERSION).contains(&manifest.api) {
            return Err(PluginError::Manifest(
                file,
                format!(
                    "api {} is not supported (this Ferret speaks {MIN_API_VERSION} to {API_VERSION})",
                    manifest.api
                ),
            ));
        }
        if let Some(missing) = manifest.requires.iter().find(|c| !CAPABILITIES.contains(&c.as_str())) {
            return Err(PluginError::Manifest(
                file,
                format!("needs \"{missing}\", which this version of Ferret does not have: update Ferret"),
            ));
        }
        for widget in &manifest.widgets {
            if !is_valid_id(&widget.id) {
                return Err(PluginError::Manifest(file, "widget id must be [A-Za-z0-9_-]+".into()));
            }
        }
        if manifest.command.is_empty() || manifest.command[0].trim().is_empty() || manifest.command[0].contains('\0') {
            return Err(PluginError::Manifest(file, "command is empty or invalid".into()));
        }
        if !is_valid_id(&manifest.id) {
            return Err(PluginError::Manifest(file, "id must be [A-Za-z0-9_-]+".into()));
        }
        for action in &manifest.actions {
            if !is_valid_id(&action.id) {
                return Err(PluginError::Manifest(file, "action id must be [A-Za-z0-9_-]+".into()));
            }
        }
        Ok(Self {
            manifest,
            dir: dir.to_path_buf(),
            policy: sandbox::Policy::default(),
            language: "en".into(),
            data: None,
        })
    }

    /// The help that comes with it, in Markdown: `help.es.md` for Spanish, or `help.md`.
    pub fn help(&self, language: &str) -> Option<String> {
        let own = language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let names = own.then(|| format!("help.{language}.md")).into_iter();
        names.chain(["help.md".to_owned()]).find_map(|name| {
            let file = self.dir.join(name);
            // Not a link: it could name any file of the computer.
            let meta = std::fs::symlink_metadata(&file).ok()?;
            if !meta.is_file() || meta.len() > MAX_HELP_BYTES {
                return None;
            }
            let text = std::fs::read_to_string(&file).ok()?;
            (!text.trim().is_empty()).then(|| text.replace("\r\n", "\n"))
        })
    }

    pub fn previews(&self, ext: &str) -> bool {
        self.manifest
            .previewers
            .iter()
            .any(|p| p.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
    }

    /// Whether this plugin previews `path`, by extension or, for files without one
    /// (`Dockerfile`, `Makefile`), by name.
    pub fn previews_file(&self, path: &Path) -> bool {
        path.extension()
            .or_else(|| path.file_name())
            .and_then(|e| e.to_str())
            .is_some_and(|e| self.previews(e))
    }

    /// Whether this plugin can preview a folder.
    pub fn previews_directories(&self) -> bool {
        self.manifest.previewers.iter().any(|p| p.directories)
    }

    fn resolve_program(&self, program: &str) -> std::ffi::OsString {
        if !Path::new(program).is_absolute() {
            let local = self.dir.join(program);
            if local.is_file() {
                return local.into_os_string();
            }
            #[cfg(windows)]
            if !program.ends_with(".exe") {
                let local_exe = self.dir.join(format!("{program}.exe"));
                if local_exe.is_file() {
                    return local_exe.into_os_string();
                }
            }
        }
        std::ffi::OsString::from(program)
    }

    /// Runs one request and returns the `result` object.
    pub fn call(&self, method: &str, params: serde_json::Value, timeout: Duration) -> Result<Response, PluginError> {
        self.call_on(method, params, &[], &[], timeout)
    }

    /// Like [`Plugin::call`], for a request about `read`; `write` are the folders that a
    /// sandboxed plugin with write permission may change.
    pub fn call_on(
        &self,
        method: &str,
        params: serde_json::Value,
        read: &[PathBuf],
        write: &[PathBuf],
        timeout: Duration,
    ) -> Result<Response, PluginError> {
        self.call_watched(method, params, read, write, timeout, &mut |_| true)
    }

    /// Like [`Plugin::call_on`]. `watch` hears how far it is, or nothing now and then, and
    /// stops it by answering `false`. While it tells how far it is, `timeout` starts again.
    pub fn call_watched(
        &self,
        method: &str,
        params: serde_json::Value,
        read: &[PathBuf],
        write: &[PathBuf],
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<Response, PluginError> {
        let mut attempt = 0;
        loop {
            match self.call_once(method, params.clone(), read, write, timeout, watch) {
                // The plugin has not started, so nothing is done twice.
                Err(PluginError::Spawn(e)) if sandbox::lost_a_mount(&e.to_string()) && attempt < sandbox::RETRIES => {
                    attempt += 1;
                    log::debug!("starting {} again: {e}", self.manifest.id);
                    if !watch(None) {
                        return Err(PluginError::Cancelled);
                    }
                    std::thread::sleep(sandbox::RETRY_AFTER);
                }
                other => return other,
            }
        }
    }

    fn call_once(
        &self,
        method: &str,
        mut params: serde_json::Value,
        read: &[PathBuf],
        write: &[PathBuf],
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<Response, PluginError> {
        let (program, args) = self.manifest.command.split_first().ok_or(PluginError::NoResponse)?;
        // Capability negotiation: every request says what this Ferret offers.
        if let Some(obj) = params.as_object_mut() {
            obj.insert(
                "ferret".into(),
                serde_json::json!({
                    "api": API_VERSION,
                    "capabilities": CAPABILITIES,
                    "language": self.language,
                }),
            );
        }
        let data = self.data.as_deref().filter(|d| match std::fs::create_dir_all(d) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("no folder for the data of {}: {e}", self.manifest.id);
                false
            }
        });
        let wrapper = self.policy.wrapper(&self.dir, data, read, write);
        // The keys of the SSH agent, for a plugin that may run programs and go online.
        let agent = [Permission::Network, Permission::Exec]
            .iter()
            .all(|p| self.policy.granted.contains(p));
        let safe_env: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os()
            .filter(|(k, _)| is_safe_env_var(k) || (agent && k == "SSH_AUTH_SOCK"))
            .collect();
        let spawn = |exe: &std::ffi::OsStr| {
            let mut cmd = match wrapper.split_first() {
                Some((first, rest)) => {
                    let mut c = Command::new(first);
                    c.args(rest).arg(exe);
                    c
                }
                None => Command::new(exe),
            };
            cmd.args(args)
                .current_dir(&self.dir)
                .env_clear()
                .envs(safe_env.iter().map(|(k, v)| (k, v)))
                .env("FERRET_PLUGIN_API", API_VERSION.to_string())
                .envs(data.map(|d| ("FERRET_PLUGIN_DATA", d)))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            no_window(&mut cmd).spawn()
        };
        let resolved = self.resolve_program(program);
        // Windows installs Python as `python` (or the `py` launcher), not `python3`.
        // "Text file busy": a program just written (an update, an install) can be
        // briefly unrunnable while another thread starts a process. Try again shortly.
        let spawn_retrying = |exe: &std::ffi::OsStr| {
            let mut attempt = 0;
            loop {
                match spawn(exe) {
                    Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && attempt < 20 => {
                        attempt += 1;
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    other => return other,
                }
            }
        };
        let mut child = match spawn_retrying(&resolved) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && program == "python3" => {
                spawn(std::ffi::OsStr::new("python")).or_else(|_| spawn(std::ffi::OsStr::new("py")))
            }
            other => other,
        }
        .map_err(PluginError::Spawn)?;
        let request = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        if let Some(mut stdin) = child.stdin.take() {
            let _ = writeln!(stdin, "{request}");
        }
        let stdout = child.stdout.take();
        // Read to the end: a program that writes a lot of it would stop, waiting.
        let (err_tx, err_rx) = crossbeam_channel::bounded(1);
        if let Some(mut stderr) = child.stderr.take() {
            std::thread::spawn(move || {
                let mut first = Vec::new();
                let _ = (&mut stderr).take(4096).read_to_end(&mut first);
                let _ = err_tx.send(String::from_utf8_lossy(&first).into_owned());
                let _ = std::io::copy(&mut stderr, &mut std::io::sink());
            });
        }
        let (tx, rx) = crossbeam_channel::bounded(16);
        std::thread::spawn(move || {
            let Some(out) = stdout else { return };
            let mut out = BufReader::new(out);
            loop {
                let mut line = String::new();
                let _ = (&mut out).take(MAX_RESPONSE as u64).read_line(&mut line);
                let told = match progress_of(&line) {
                    Some(progress) => Line::Progress(progress),
                    None => Line::Answer(line),
                };
                let last = matches!(told, Line::Answer(_));
                if tx.send(told).is_err() || last {
                    return;
                }
            }
        });
        let started = Instant::now();
        let mut heard = started;
        let line = loop {
            let result = match rx.recv_timeout(Duration::from_millis(100).min(timeout)) {
                Ok(Line::Answer(line)) => break Ok(line),
                Ok(Line::Progress(progress)) => {
                    heard = Instant::now();
                    watch(Some(progress))
                }
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break Ok(String::new()),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => watch(None),
            };
            if !result {
                break Err(PluginError::Cancelled);
            }
            if heard.elapsed() >= timeout || started.elapsed() >= MAX_WORKING {
                break Err(PluginError::Timeout(timeout));
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        let line = line?;
        if line.trim().is_empty() {
            let err = err_rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
            return Err(if err.trim().is_empty() {
                PluginError::NoResponse
            } else if heard == started && !wrapper.is_empty() && sandbox::lost_a_mount(&err) {
                PluginError::Spawn(std::io::Error::other(err.trim().to_owned()))
            } else {
                PluginError::Remote(err.trim().into())
            });
        }
        let reply: RpcReply = serde_json::from_str(line.trim()).map_err(|e| PluginError::Protocol(e.to_string()))?;
        if let Some(version) = reply.jsonrpc.as_deref()
            && version != "2.0"
        {
            return Err(PluginError::Protocol(format!("unexpected jsonrpc version: {version}")));
        }
        if let Some(error) = reply.error {
            return Err(PluginError::Remote(sanitize_text(error.message, MAX_MESSAGE_BYTES)));
        }
        let mut response = reply
            .result
            .ok_or_else(|| PluginError::Protocol("missing result".into()))?;
        response.message = response.message.map(|m| sanitize_text(m, MAX_MESSAGE_BYTES));
        response.text = response.text.map(|t| sanitize_text(t, MAX_TEXT_BYTES));
        sanitize_blocks(&mut response.blocks);
        response.marks = std::mem::take(&mut response.marks)
            .into_iter()
            .take(MAX_MARKS)
            .map(|(name, mark)| {
                // A letter or two next to a name.
                let text = mark.text.chars().filter(|c| !c.is_control()).take(3).collect();
                (name, Mark { text, ..mark })
            })
            .collect();
        response.frames = validate_frames(response.frames, &self.dir);
        response.scene = response.scene.and_then(|p| own_file(&p, &self.dir, MAX_SCENE_BYTES));
        Ok(response)
    }

    /// `action/run` with the selected paths (or the current folder).
    pub fn run_action(&self, action: &str, paths: &[PathBuf], timeout: Duration) -> Result<Response, PluginError> {
        self.run_action_with(action, paths, None, None, timeout)
    }

    /// The same, with the row or badge it is run on and the text the user has typed.
    pub fn run_action_with(
        &self,
        action: &str,
        paths: &[PathBuf],
        target: Option<&str>,
        input: Option<&str>,
        timeout: Duration,
    ) -> Result<Response, PluginError> {
        self.run_action_watched(action, paths, target, input, timeout, &mut |_| true)
    }

    /// The same, hearing how far it is: see [`Plugin::call_watched`].
    pub fn run_action_watched(
        &self,
        action: &str,
        paths: &[PathBuf],
        target: Option<&str>,
        input: Option<&str>,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<Response, PluginError> {
        let mut params = serde_json::json!({"action": action, "paths": paths});
        if let Some(obj) = params.as_object_mut() {
            for (key, value) in [("target", target), ("input", input)] {
                if let Some(value) = value {
                    obj.insert(key.into(), value.into());
                }
            }
        }
        let mut folders: Vec<PathBuf> = paths
            .iter()
            .filter_map(|p| if p.is_dir() { Some(p.as_path()) } else { p.parent() })
            .map(Path::to_path_buf)
            .collect();
        // What is made with a chosen folder is saved next to it, as with a file. The folder
        // that is open is not chosen: nothing goes out of it.
        let chosen = |a: &&Action| a.id == action && a.repository.is_none() && matches!(a.when, When::Dir | When::Any);
        if self.manifest.actions.iter().any(|a| chosen(&a)) {
            folders.extend(paths.iter().filter_map(|p| p.parent()).map(Path::to_path_buf));
        }
        let of_repository = |a: &&Action| a.id == action && a.repository == Some(Side::Inside);
        if self.manifest.actions.iter().any(|a| of_repository(&a)) {
            let roots: BTreeSet<&Path> = paths.iter().filter_map(|p| repository_of(p)).collect();
            folders.extend(roots.into_iter().flat_map(repository_folders));
        }
        let mut response = self.call_watched("action/run", params, &folders, &folders, timeout, watch)?;
        response.changes = allowed_changes(response.changes, paths);
        Ok(response)
    }

    /// `graph/detail`: what unfolds under a row of a graph.
    pub fn graph_detail(&self, path: &Path, target: &str, timeout: Duration) -> Result<Vec<PreviewBlock>, PluginError> {
        let read = repository_of(path).map(repository_folders).unwrap_or_default();
        let params = serde_json::json!({"path": path, "target": target});
        Ok(self.call_on("graph/detail", params, &read, &[], timeout)?.blocks)
    }

    /// `folder/marks`: what to show next to the files of a folder in a repository.
    pub fn folder_marks(&self, folder: &Path, timeout: Duration) -> Result<BTreeMap<String, Mark>, PluginError> {
        let read = repository_of(folder).map(repository_folders).unwrap_or_default();
        let params = serde_json::json!({"path": folder});
        Ok(self.call_on("folder/marks", params, &read, &[], timeout)?.marks)
    }

    /// `widget/render`: the text or blocks of a My PC card.
    pub fn render_widget(&self, widget: &str, dark: bool, timeout: Duration) -> Result<Response, PluginError> {
        self.call(
            "widget/render",
            serde_json::json!({"widget": widget, "dark": dark}),
            timeout,
        )
    }

    /// `preview/render` for one file.
    pub fn render_preview(&self, path: &Path, dark: bool, timeout: Duration) -> Result<Response, PluginError> {
        self.call_on(
            "preview/render",
            serde_json::json!({"path": path, "dark": dark}),
            &[path.to_path_buf()],
            &[],
            timeout,
        )
    }
}

fn sanitize_url(url: String) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.len() <= 2048
        && (trimmed.starts_with("https://") || trimmed.starts_with("http://") || trimmed.starts_with("mailto:"))
    {
        Some(sanitize_text(trimmed.to_owned(), 2048))
    } else {
        None
    }
}

fn sanitize_spans(spans: &mut [StyledSpan]) {
    for span in spans {
        span.text = sanitize_text(std::mem::take(&mut span.text), MAX_BLOCK_BYTES);
        span.color = span.color.take().map(|c| sanitize_text(c, 32));
        span.url = span.url.take().and_then(sanitize_url);
    }
}

fn sanitize_row(row: &mut GraphRow) {
    let short = |s: &mut String| *s = sanitize_text(std::mem::take(s), 1024);
    short(&mut row.text);
    row.columns.truncate(MAX_COLUMNS);
    row.columns.iter_mut().for_each(short);
    row.badges.truncate(MAX_COLUMNS * 4);
    for badge in &mut row.badges {
        short(&mut badge.text);
    }
    row.lane = row.lane.min(MAX_LANES);
    for half in [&mut row.top, &mut row.bottom] {
        half.retain(|[from, to, _]| *from <= MAX_LANES && *to <= MAX_LANES);
        half.truncate(usize::from(MAX_LANES) * 2);
    }
}

fn sanitize_blocks(blocks: &mut [PreviewBlock]) {
    for block in blocks {
        match block {
            PreviewBlock::Heading { text, .. } | PreviewBlock::Quote { text } => {
                *text = sanitize_text(std::mem::take(text), MAX_BLOCK_BYTES);
            }
            PreviewBlock::Paragraph { spans } | PreviewBlock::Item { spans, .. } => {
                sanitize_spans(spans);
            }
            PreviewBlock::Code { language, lines } => {
                *language = language.take().map(|l| sanitize_text(l, 64));
                for line in lines {
                    sanitize_spans(line);
                }
            }
            PreviewBlock::Table { title, headers, rows } => {
                *title = title.take().map(|t| sanitize_text(t, MAX_MESSAGE_BYTES));
                for h in headers {
                    *h = sanitize_text(std::mem::take(h), MAX_MESSAGE_BYTES);
                }
                for row in rows {
                    for cell in row {
                        *cell = sanitize_text(std::mem::take(cell), MAX_BLOCK_BYTES);
                    }
                }
            }
            PreviewBlock::Slide {
                title, lines, notes, ..
            } => {
                *title = title.take().map(|t| sanitize_text(t, MAX_MESSAGE_BYTES));
                for l in lines {
                    *l = sanitize_text(std::mem::take(l), MAX_BLOCK_BYTES);
                }
                *notes = notes.take().map(|n| sanitize_text(n, MAX_BLOCK_BYTES));
            }
            PreviewBlock::Graph { headers, rows } => {
                headers.truncate(MAX_COLUMNS);
                for h in headers {
                    *h = sanitize_text(std::mem::take(h), 64);
                }
                rows.truncate(MAX_GRAPH_ROWS);
                rows.iter_mut().for_each(sanitize_row);
            }
            PreviewBlock::Choices { items } => {
                items.truncate(MAX_CHOICES);
                for item in items {
                    for text in [&mut item.id, &mut item.title, &mut item.detail] {
                        *text = sanitize_text(std::mem::take(text), 1024);
                    }
                }
            }
            PreviewBlock::Rule => {}
        }
    }
}

/// The changes that a plugin may propose about `paths`: what is inside a chosen folder goes
/// to another place inside of it, and a chosen file gets another name in its folder.
fn allowed_changes(changes: Vec<Change>, paths: &[PathBuf]) -> Vec<Change> {
    let direct = |p: &Path| p.is_absolute() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir));
    // What there is may have any name, and what is new, one that every system takes.
    let plain = |c: &Change| {
        let kept = |name: &std::ffi::OsStr| c.from.iter().any(|n| n == name);
        let mut names = c.to.components().filter_map(|part| match part {
            std::path::Component::Normal(name) => Some(name),
            _ => None,
        });
        names.all(|name| kept(name) || name.to_str().is_some_and(is_plain_name))
    };
    // Through a link it would be somewhere else.
    let really_in = |path: &Path, folder: &Path| {
        let existing = path.ancestors().skip(1).find(|p| p.exists());
        let real = existing.and_then(|p| p.canonicalize().ok());
        real.zip(folder.canonicalize().ok())
            .is_some_and(|(p, folder)| p.starts_with(folder))
    };
    let mut taken = BTreeSet::new();
    let mut moved = BTreeSet::new();
    changes
        .into_iter()
        .filter(|c| c.from != c.to && direct(&c.from) && direct(&c.to) && plain(c) && c.from.symlink_metadata().is_ok())
        .filter(|c| {
            paths.iter().any(|p| {
                let inside = |x: &Path| x.starts_with(p) && x != p && really_in(x, p);
                (p.is_dir() && inside(&c.from) && inside(&c.to)) || (c.from == *p && c.to.parent() == p.parent())
            })
        })
        .filter(|c| !c.to.starts_with(&c.from) && moved.insert(c.from.clone()) && taken.insert(c.to.clone()))
        .take(MAX_CHANGES)
        .collect()
}

/// A name that every system takes.
fn is_plain_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 255
        && !name.ends_with(['.', ' '])
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
}

/// The whole path of a file the plugin wrote, in the temporary folder or in its own, when it
/// is not too large.
fn own_file(path: &Path, plugin_dir: &Path, most: u64) -> Option<PathBuf> {
    let canon = path.canonicalize().ok()?;
    let inside = |root: &Path| root.canonicalize().is_ok_and(|r| canon.starts_with(r));
    if !inside(&std::env::temp_dir()) && !inside(plugin_dir) {
        return None;
    }
    let meta = std::fs::metadata(&canon).ok()?;
    (meta.is_file() && meta.len() <= most).then_some(canon)
}

fn validate_frames(frames: Vec<ImageFrame>, plugin_dir: &Path) -> Vec<ImageFrame> {
    frames
        .into_iter()
        .filter_map(|mut frame| {
            frame.path = own_file(&frame.path, plugin_dir, MAX_FRAME_BYTES)?;
            frame.label = frame.label.map(|l| sanitize_text(l, MAX_MESSAGE_BYTES));
            Some(frame)
        })
        .collect()
}

#[derive(Deserialize)]
struct RpcReply {
    jsonrpc: Option<String>,
    result: Option<Response>,
    error: Option<RpcError>,
}

#[derive(Deserialize)]
struct RpcError {
    message: String,
}

/// One styled text run inside a rich preview block.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StyledSpan {
    pub text: String,
    /// Optional `#RRGGBB` color override.
    pub color: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub highlight: bool,
    pub url: Option<String>,
}

/// A structured content block returned by a rich preview plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PreviewBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph {
        spans: Vec<StyledSpan>,
    },
    Code {
        language: Option<String>,
        lines: Vec<Vec<StyledSpan>>,
    },
    Table {
        title: Option<String>,
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Slide {
        number: u32,
        title: Option<String>,
        lines: Vec<String>,
        notes: Option<String>,
    },
    Quote {
        text: String,
    },
    Item {
        ordered: bool,
        index: Option<u32>,
        checked: Option<bool>,
        spans: Vec<StyledSpan>,
        /// Nesting level of a list inside a list (0 = top).
        #[serde(default)]
        depth: u8,
    },
    Rule,
    /// A history with branches: rows with lanes drawn on their left (API 3).
    Graph {
        /// Titles of the columns on the right of each row.
        #[serde(default)]
        headers: Vec<String>,
        rows: Vec<GraphRow>,
    },
    /// Things to choose from, each with its button (capability `choices`).
    Choices {
        items: Vec<Choice>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// Sent back as `target`.
    pub id: String,
    pub title: String,
    pub detail: String,
    /// The action to run, whose icon and title are those of the button.
    pub action: String,
}

/// A new place or name for a file, which Ferret does when the user accepts it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// A row of a graph. The lines are drawn in two halves: from the top of the row to its
/// centre, and from there to the bottom.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphRow {
    /// Sent back as `target`; a row without one cannot be clicked.
    pub id: String,
    pub text: String,
    pub lane: u16,
    /// Position in the palette of the graph.
    pub color: u16,
    /// Lines as `[from lane, to lane, color]`.
    pub top: Vec<[u16; 3]>,
    pub bottom: Vec<[u16; 3]>,
    /// Draw a ring in place of a dot.
    pub hollow: bool,
    /// Not a real entry of the history (changes without a commit): no menu, in italics.
    pub pending: bool,
    pub badges: Vec<GraphBadge>,
    pub columns: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphBadge {
    pub id: String,
    pub text: String,
    pub kind: BadgeKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BadgeKind {
    /// The branch in use.
    Current,
    Branch,
    Remote,
    Tag,
    Stash,
    #[default]
    #[serde(other)]
    Other,
}

/// An image frame (static, animated, or paginated) rendered by a plugin.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageFrame {
    pub path: PathBuf,
    pub delay_ms: u32,
    pub width: u32,
    pub height: u32,
    pub label: Option<String>,
}

/// What a plugin returns.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Response {
    /// Short message for a toast.
    pub message: Option<String>,
    /// Monospace text for the previewer or a result window.
    pub text: Option<String>,
    /// The folder changed: reload it.
    pub refresh: bool,
    /// Rich structured document blocks for the previewer.
    pub blocks: Vec<PreviewBlock>,
    /// Rendered image frames (static, animated, or multi-page).
    pub frames: Vec<ImageFrame>,
    /// A 3D model to look at from every side, as the `scene` of `ferret-core` reads it (capability
    /// `scene`).
    pub scene: Option<PathBuf>,
    /// Total pages when the plugin returns a paginated preview.
    pub total_pages: Option<u32>,
    /// Marks by file name (`folder/marks`).
    pub marks: BTreeMap<String, Mark>,
    /// Ids of the actions to offer as buttons above the result (API 3).
    pub actions: Vec<String>,
    /// Files to rename or move, once the user agrees (capability `changes`).
    pub changes: Vec<Change>,
}

/// A short text next to the name of a file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub text: String,
    pub kind: MarkKind,
    /// Shown with the pointer over it.
    pub tip: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkKind {
    Success,
    Warning,
    Danger,
    #[default]
    #[serde(other)]
    Muted,
}

/// Loads every plugin folder under `roots` (first id wins). Broken ones are reported.
pub fn discover(roots: &[PathBuf]) -> (Vec<Plugin>, Vec<String>) {
    let mut plugins: Vec<Plugin> = Vec::new();
    let mut errors = Vec::new();
    let mut ids = BTreeSet::new();
    for root in roots {
        let Ok(read) = std::fs::read_dir(root) else { continue };
        let mut dirs: Vec<PathBuf> = read
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join("plugin.toml").is_file())
            .collect();
        dirs.sort();
        for dir in dirs {
            match Plugin::load(&dir) {
                Ok(p) if ids.insert(p.manifest.id.clone()) => plugins.push(p),
                Ok(p) => log::info!("plugin {} shadowed by an earlier one", p.manifest.id),
                Err(e) => errors.push(e.to_string()),
            }
        }
    }
    (plugins, errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn plugins_only_get_harmless_variables() {
        let safe = |k: &str| is_safe_env_var(std::ffi::OsStr::new(k));
        assert!(safe("PATH") && safe("LC_ALL") && safe("PROGRAMDATA"));
        assert!(!safe("GITHUB_TOKEN") && !safe("AWS_SECRET_ACCESS_KEY") && !safe("LD_PRELOAD"));
        // As Windows writes them.
        assert_eq!(safe("ProgramFiles") && safe("SystemRoot"), cfg!(windows));
    }

    #[cfg(unix)]
    fn write_plugin(root: &Path, id: &str, script: &str) -> PathBuf {
        let dir = root.join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("plugin.toml"),
            format!(
                "id = \"{id}\"\nname = \"T\"\nversion = \"1\"\napi = 1\ncommand = [\"sh\", \"main.sh\"]\n\
                 [[actions]]\nid = \"go\"\ntitle = \"Go\"\nwhen = \"any\"\n[[previewers]]\nextensions = [\"csv\"]\n"
            ),
        )
        .unwrap();
        fs::write(dir.join("main.sh"), script).unwrap();
        dir
    }

    #[cfg(unix)]
    #[test]
    fn help_in_the_language_asked() {
        let root = tempfile::tempdir().unwrap();
        let dir = write_plugin(root.path(), "helped", "");
        let plugin = Plugin::load(&dir).unwrap();
        assert_eq!(plugin.help("en"), None);
        fs::write(dir.join("help.md"), "# Help\r\n").unwrap();
        fs::write(dir.join("help.es.md"), "# Ayuda\n").unwrap();
        assert_eq!(plugin.help("en").as_deref(), Some("# Help\n"));
        assert_eq!(plugin.help("es").as_deref(), Some("# Ayuda\n"));
        assert_eq!(plugin.help("../x").as_deref(), Some("# Help\n"));
        fs::remove_file(dir.join("help.es.md")).unwrap();
        fs::write(root.path().join("secret"), "x").unwrap();
        std::os::unix::fs::symlink(root.path().join("secret"), dir.join("help.es.md")).unwrap();
        assert_eq!(plugin.help("es").as_deref(), Some("# Help\n"));
        fs::write(dir.join("help.md"), vec![b'a'; MAX_HELP_BYTES as usize + 1]).unwrap();
        assert_eq!(plugin.help("en"), None);
    }

    #[cfg(unix)]
    #[test]
    fn discover_and_call() {
        let root = tempfile::tempdir().unwrap();
        write_plugin(
            root.path(),
            "echo",
            "read line\nprintf '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"message\":\"ok\",\"refresh\":true}}\\n'\n",
        );
        write_plugin(root.path(), "slow", "sleep 5\n");
        write_plugin(
            root.path(),
            "err",
            "read line\necho '{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":1,\"message\":\"boom\"}}'\n",
        );
        fs::create_dir_all(root.path().join("bad")).unwrap();
        fs::write(root.path().join("bad/plugin.toml"), "id = 1").unwrap();
        let (plugins, errors) = discover(&[root.path().to_path_buf()]);
        assert_eq!(plugins.len(), 3);
        assert_eq!(errors.len(), 1);
        let get = |id: &str| plugins.iter().find(|p| p.manifest.id == id).unwrap();
        assert!(get("echo").previews("CSV"));
        let r = get("echo")
            .run_action("go", &[PathBuf::from("/tmp")], Duration::from_secs(5))
            .unwrap();
        assert_eq!(r.message.as_deref(), Some("ok"));
        assert!(r.refresh);
        assert!(matches!(
            get("slow").run_action("go", &[], Duration::from_millis(300)),
            Err(PluginError::Timeout(_))
        ));
        assert!(
            matches!(get("err").run_action("go", &[], Duration::from_secs(5)), Err(PluginError::Remote(m)) if m == "boom")
        );
    }

    #[test]
    fn bundled_examples_work() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        let (plugins, errors) = discover(&[root]);
        assert!(errors.is_empty(), "{errors:?}");
        let has_python = ["python3", "python"]
            .iter()
            .any(|p| Command::new(p).arg("--version").output().is_ok());
        if !has_python {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let txt = dir.path().join("a.txt");
        fs::write(&txt, "one two\nthree\n").unwrap();
        let wc = plugins.iter().find(|p| p.manifest.id == "word-count").unwrap();
        let r = wc
            .run_action("count", std::slice::from_ref(&txt), Duration::from_secs(10))
            .unwrap();
        assert!(r.text.unwrap().contains("3 words"));
        let csv = dir.path().join("t.csv");
        fs::write(&csv, "name,qty\napple,3\nkiwi,12\n").unwrap();
        let cp = plugins.iter().find(|p| p.manifest.id == "csv-preview").unwrap();
        let r = cp.render_preview(&csv, false, Duration::from_secs(10)).unwrap();
        let text = r.text.unwrap();
        assert!(text.contains("name  | qty"), "{text}");
        assert!(text.contains("kiwi  | 12"), "{text}");
    }

    #[test]
    fn validates_image_frames_and_deserializes_blocks() {
        let plugin_dir = tempfile::tempdir().unwrap();
        let inside = plugin_dir.path().join("frame.png");
        fs::write(&inside, b"pngdata").unwrap();
        let temp_file = tempfile::NamedTempFile::new().unwrap();
        fs::write(temp_file.path(), b"tempdata").unwrap();

        let kept = validate_frames(
            vec![
                ImageFrame {
                    path: inside,
                    delay_ms: 0,
                    width: 10,
                    height: 10,
                    label: Some("Page 1\x07".into()),
                },
                ImageFrame {
                    path: temp_file.path().to_path_buf(),
                    delay_ms: 80,
                    width: 20,
                    height: 20,
                    label: None,
                },
                ImageFrame {
                    path: PathBuf::from("/etc/passwd"),
                    delay_ms: 0,
                    width: 0,
                    height: 0,
                    label: None,
                },
            ],
            plugin_dir.path(),
        );
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].label.as_deref(), Some("Page 1"));

        let json = r##"{
            "blocks": [
                {"type": "heading", "level": 1, "text": "Title"},
                {"type": "code", "language": "rust", "lines": [[{"text": "fn", "color": "#ff7b72", "bold": true}]]},
                {"type": "rule"}
            ],
            "total_pages": 3
        }"##;
        let parsed: Response = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.blocks.len(), 3);
        assert_eq!(parsed.total_pages, Some(3));
    }

    #[cfg(unix)]
    #[test]
    fn sanitizes_env_and_response() {
        let root = tempfile::tempdir().unwrap();
        write_plugin(
            root.path(),
            "envcheck",
            "read line\nprintf '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"message\":\"ok\\u0007\",\"text\":\"%s\"}}\\n' \"${FERRET_TEST_SECRET:-clean}\"\n",
        );
        let (plugins, errors) = discover(&[root.path().to_path_buf()]);
        assert!(errors.is_empty());
        let p = &plugins[0];
        let r = p.run_action("go", &[], Duration::from_secs(5)).unwrap();
        assert_eq!(r.message.as_deref(), Some("ok"));
        assert_eq!(r.text.as_deref(), Some("clean"));
    }

    #[cfg(unix)]
    #[test]
    fn spawns_bare_executable_from_plugin_dir() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("bare");
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("local-bin");
        fs::write(
            &exe,
            "#!/bin/sh\nread line\nprintf '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"text\":\"from-local-bin\"}}\\n'\n",
        )
        .unwrap();
        let mut perms = fs::metadata(&exe).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&exe, perms).unwrap();
        fs::write(
            dir.join("plugin.toml"),
            "api = 1\nid = \"bare\"\nname = \"Bare\"\nversion = \"0.1.0\"\ncommand = [\"local-bin\"]\n[[previewers]]\nextensions = [\"txt\"]\n",
        )
        .unwrap();

        let plugin = Plugin::load(&dir).unwrap();
        let sample = root.path().join("a.txt");
        fs::write(&sample, "hello").unwrap();
        let resp = plugin.render_preview(&sample, false, Duration::from_secs(5)).unwrap();
        assert_eq!(resp.text.as_deref(), Some("from-local-bin"));
    }
}
