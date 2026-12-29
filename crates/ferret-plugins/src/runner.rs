//! Plugin discovery and JSON-RPC 2.0 process execution.
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::form::Form;
use crate::manifest::{
    API_4_MANIFEST, API_VERSION, Action, CAPABILITIES, MANIFESTS, MAX_HELP_BYTES, MAX_MANIFEST_BYTES, MIN_API_VERSION,
    Manifest, Permission, PluginError, Previewer, Side, When, is_valid_id, repository_folders, repository_of,
};
use crate::protocol::{
    GridData, GridQuery, ImageFrame, Line, MAX_MARKS, MAX_MESSAGE_BYTES, MAX_RESPONSE, MAX_SCENE_BYTES, MAX_TEXT_BYTES,
    Mark, Options, Part, PreviewBlock, Progress, Response, RpcReply, allowed_changes, own_file, place_pictures,
    progress_of, sanitize_blocks, sanitize_controls, sanitize_fill, sanitize_outline, sanitize_overlay, sanitize_text,
    validate_frames,
};
use crate::{sandbox, session};

const MAX_CELL_BYTES: usize = 64 * 1024;
/// The longest an action may run while it tells how far it is: a long recording, a big download.
pub(crate) const MAX_WORKING: Duration = Duration::from_secs(12 * 3600);

/// The most pages of a document that is read page by page.
pub const MAX_PAGES: u32 = 20_000;

/// The program of a plugin that is running, with what confines it.
#[derive(Debug)]
pub(crate) struct Child {
    program: std::process::Child,
    /// Dropped with it: that ends all it has started.
    #[cfg(windows)]
    _job: Option<ferret_confine::Job>,
}

impl std::ops::Deref for Child {
    type Target = std::process::Child;
    fn deref(&self) -> &Self::Target {
        &self.program
    }
}

impl std::ops::DerefMut for Child {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.program
    }
}

pub(crate) fn is_safe_env_var(key: &std::ffi::OsStr) -> bool {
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

impl Plugin {
    pub fn load(dir: &Path) -> Result<Self, PluginError> {
        let mut files = MANIFESTS.iter().map(|name| dir.join(name)).filter(|f| f.is_file());
        let mut file = files.next().unwrap_or_else(|| dir.join("plugin.toml"));
        // One for a later API 4, with things this Ferret does not have, leaves the place to
        // the one before it.
        if file.ends_with(API_4_MANIFEST)
            && lacks_something(&file)
            && let Some(older) = files.next()
        {
            log::info!("{} is for a newer Ferret: using {}", file.display(), older.display());
            file = older;
        }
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
        if let Err(e) = manifest.check_api_4() {
            return Err(PluginError::Manifest(file, e));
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

    /// The previewer for a file, by its name, or for a folder.
    pub fn previewer_of(&self, path: &Path, is_dir: bool) -> Option<&Previewer> {
        let name = path.extension().or_else(|| path.file_name());
        let name = name.and_then(|n| n.to_str()).unwrap_or_default();
        let takes = |p: &&Previewer| {
            if is_dir {
                p.directories
            } else {
                p.extensions.iter().any(|e| e.eq_ignore_ascii_case(name))
            }
        };
        self.manifest.previewers.iter().find(takes)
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
        params: serde_json::Value,
        read: &[PathBuf],
        write: &[PathBuf],
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<Response, PluginError> {
        let params = self.with_ferret(params);
        let launch = self.launch(read, write)?;
        // An action is always a process of its own: it may change files, and is stopped by
        // ending it.
        if self.manifest.session && method != "action/run" {
            let reply = session::pool().call(&self.manifest.id, &launch, method, &params, timeout, watch)?;
            return self.accept(reply);
        }
        let mut child = launch.start().map_err(PluginError::Spawn)?;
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
            } else if heard == started && !launch.wrapper.is_empty() && sandbox::lost_a_mount(&err) {
                PluginError::Spawn(std::io::Error::other(err.trim().to_owned()))
            } else {
                PluginError::Remote(err.trim().into())
            });
        }
        self.hear(&line)
    }

    /// Reads the line it answered with.
    #[doc(hidden)]
    pub fn hear(&self, line: &str) -> Result<Response, PluginError> {
        let reply: RpcReply = serde_json::from_str(line.trim()).map_err(|e| PluginError::Protocol(e.to_string()))?;
        self.accept(reply)
    }

    /// Capability negotiation: every request says what this Ferret offers.
    pub(crate) fn with_ferret(&self, mut params: serde_json::Value) -> serde_json::Value {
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
        params
    }

    /// How its program is started for a call about `read` that may change `write`.
    pub(crate) fn launch(&self, read: &[PathBuf], write: &[PathBuf]) -> Result<Launch, PluginError> {
        let (program, args) = self.manifest.command.split_first().ok_or(PluginError::NoResponse)?;
        let data = self.data.clone().filter(|d| match std::fs::create_dir_all(d) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("no folder for the data of {}: {e}", self.manifest.id);
                false
            }
        });
        Ok(Launch {
            wrapper: self.policy.wrapper(&self.dir, data.as_deref(), read, write),
            exe: self.resolve_program(program),
            args: args.to_vec(),
            dir: self.dir.clone(),
            // The keys of the SSH agent, for a plugin that may run programs and go online.
            agent: [Permission::Network, Permission::Exec]
                .iter()
                .all(|p| self.policy.granted.contains(p)),
            alone: self.policy.alone(),
            #[cfg(windows)]
            limits: self.policy.limits(data.as_deref()),
            data,
        })
    }

    /// What it answered, checked and cleaned.
    fn accept(&self, reply: RpcReply) -> Result<Response, PluginError> {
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
        response.controls = sanitize_controls(response.controls);
        response.overlay = response.overlay.and_then(sanitize_overlay);
        response.fill = response.fill.and_then(sanitize_fill);
        response.outline = sanitize_outline(response.outline, response.total_pages);
        response.page_sizes.truncate(MAX_PAGES as usize);
        response.frames = validate_frames(response.frames, &self.dir);
        place_pictures(&mut response.blocks, &response.frames);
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
        self.run_action_filled(action, paths, target, input, None, timeout, watch)
    }

    /// The same, with the form that the user has filled in.
    #[allow(clippy::too_many_arguments)]
    pub fn run_action_filled(
        &self,
        action: &str,
        paths: &[PathBuf],
        target: Option<&str>,
        input: Option<&str>,
        form: Option<&Form>,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<Response, PluginError> {
        let mut params = serde_json::json!({"action": action, "paths": paths});
        if let Some(obj) = params.as_object_mut() {
            if let Some(form) = form {
                obj.insert("form".into(), serde_json::json!(form));
            }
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
        self.render_preview_with(path, dark, &Options::new(), timeout, &mut |_| true)
    }

    /// The same, with what the user has chosen in its controls: see [`Plugin::call_watched`].
    pub fn render_preview_with(
        &self,
        path: &Path,
        dark: bool,
        chosen: &Options,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<Response, PluginError> {
        let params = self.about(path, dark, chosen);
        self.call_watched("preview/render", params, &[path.to_path_buf()], &[], timeout, watch)
    }

    /// What every request about a preview says. `options` has all the controls of the
    /// manifest, and those of an answer that were changed.
    fn about(&self, path: &Path, dark: bool, chosen: &Options) -> serde_json::Value {
        let mut params = serde_json::json!({"path": path, "dark": dark});
        let previewer = self.previewer_of(path, path.is_dir());
        let mut options = chosen.clone();
        for control in previewer.into_iter().flat_map(|p| &p.controls) {
            options.insert(control.id.clone(), control.value_in(chosen));
        }
        if !options.is_empty()
            && let Some(obj) = params.as_object_mut()
        {
            obj.insert("options".into(), serde_json::json!(options));
        }
        params
    }

    /// `preview/page`: pictures of these parts of a document, in the same order. None for one
    /// that it could not draw.
    pub fn render_parts(
        &self,
        path: &Path,
        dark: bool,
        chosen: &Options,
        parts: &[Part],
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<Vec<Option<ImageFrame>>, PluginError> {
        let mut params = self.about(path, dark, chosen);
        params["parts"] = serde_json::json!(parts);
        let response = self.call_watched("preview/page", params, &[path.to_path_buf()], &[], timeout, watch)?;
        let mut out = vec![None; parts.len()];
        for frame in response.frames {
            if let Some(place) = out.get_mut(frame.place) {
                *place = Some(frame);
            }
        }
        Ok(out)
    }

    /// `preview/page` for the text of `count` pages from `first` (the first is 1), to search
    /// in it. One for each page, empty when there is none.
    pub fn page_texts(
        &self,
        path: &Path,
        chosen: &Options,
        first: u32,
        count: u32,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<Vec<String>, PluginError> {
        let mut params = self.about(path, false, chosen);
        params["text"] = serde_json::json!({"first": first, "count": count});
        let response = self.call_watched("preview/page", params, &[path.to_path_buf()], &[], timeout, watch)?;
        let text = response.text.unwrap_or_default();
        let mut pages: Vec<String> = text.split('\u{c}').map(str::to_owned).collect();
        pages.resize(count as usize, String::new());
        Ok(pages)
    }

    /// `data/query`: rows of a `datagrid` of a preview, or of what an action has answered.
    pub fn query_data(
        &self,
        path: &Path,
        chosen: &Options,
        query: &GridQuery,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<GridData, PluginError> {
        let mut params = self.about(path, false, chosen);
        params["query"] = serde_json::json!(query);
        let response = self.call_watched("data/query", params, &[path.to_path_buf()], &[], timeout, watch)?;
        let missing = || PluginError::Protocol("the answer has no data".into());
        let mut data = response.data.ok_or_else(missing)?;
        data.rows.truncate(query.count as usize);
        for cell in data.rows.iter_mut().flatten() {
            if let Some(text) = &mut cell.0
                && (text.len() > MAX_CELL_BYTES || text.contains(char::is_control))
            {
                *text = sanitize_text(std::mem::take(text), MAX_CELL_BYTES);
            }
        }
        Ok(data)
    }
}

/// Whether a manifest requires what this Ferret does not have.
fn lacks_something(file: &Path) -> bool {
    #[derive(serde::Deserialize)]
    struct Needs {
        #[serde(default)]
        requires: Vec<String>,
    }
    let small = std::fs::metadata(file).is_ok_and(|m| m.len() <= MAX_MANIFEST_BYTES);
    let text = small.then(|| std::fs::read_to_string(file).ok()).flatten();
    let needs = text.and_then(|t| toml::from_str::<Needs>(&t).ok());
    needs.is_some_and(|n| n.requires.iter().any(|c| !CAPABILITIES.contains(&c.as_str())))
}

/// How the program of a plugin is started. Two that are equal see and may do the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Launch {
    /// What confines it, before the program.
    pub wrapper: Vec<String>,
    pub exe: std::ffi::OsString,
    pub args: Vec<String>,
    pub dir: PathBuf,
    pub data: Option<PathBuf>,
    /// It may use the SSH agent.
    pub agent: bool,
    /// It may not start other programs.
    pub alone: bool,
    /// What confines it on Windows.
    #[cfg(windows)]
    pub limits: Option<ferret_confine::Limits>,
}

impl Launch {
    pub(crate) fn start(&self) -> std::io::Result<Child> {
        // "Text file busy": a program just written (an update, an install) can be
        // briefly unrunnable while another thread starts a process. Try again shortly.
        let mut attempt = 0;
        loop {
            match self.spawn(&self.exe) {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && attempt < 20 => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(25));
                }
                // Windows installs Python as `python` (or the `py` launcher), not `python3`.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && self.exe == "python3" => {
                    return self.spawn("python".as_ref()).or_else(|_| self.spawn("py".as_ref()));
                }
                other => return other,
            }
        }
    }

    fn spawn(&self, exe: &std::ffi::OsStr) -> std::io::Result<Child> {
        // Kept open until it has started.
        #[cfg(target_os = "linux")]
        let filter = self.alone.then(crate::seccomp::file).transpose()?;
        let mut cmd = match self.wrapper.split_first() {
            Some((first, rest)) => {
                let mut c = Command::new(first);
                #[cfg(target_os = "linux")]
                if let Some(filter) = &filter {
                    use std::os::fd::AsRawFd;
                    c.arg("--seccomp").arg(filter.as_raw_fd().to_string());
                }
                c.args(rest).arg(exe);
                c
            }
            None => Command::new(exe),
        };
        cmd.args(&self.args)
            .current_dir(&self.dir)
            .env_clear()
            .envs(std::env::vars_os().filter(|(k, _)| is_safe_env_var(k) || (self.agent && k == "SSH_AUTH_SOCK")))
            .env("FERRET_PLUGIN_API", API_VERSION.to_string())
            .envs(self.data.iter().map(|d| ("FERRET_PLUGIN_DATA", d)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            // Where Ferret looks for the pictures they make.
            let temp = sandbox::temp_dir();
            std::fs::create_dir_all(&temp)?;
            cmd.env("TEMP", &temp).env("TMP", &temp);
            if let Some(limits) = self.limits {
                let (program, job) = ferret_confine::spawn(&mut cmd, limits)?;
                return Ok(Child {
                    program,
                    _job: Some(job),
                });
            }
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        Ok(Child {
            program: cmd.spawn()?,
            #[cfg(windows)]
            _job: None,
        })
    }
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
