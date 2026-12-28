//! Plugin discovery and calls from the UI (always on workers).
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::components::prelude::*;
use ferret_core::entry::Entry;
use ferret_core::worker::{self, Job};
use ferret_plugins::{Plugin, When};
use serde::Deserialize;

use crate::app::App;

pub const CATALOG_URL: &str =
    "https://github.com/jigonzalez930209/ferret-official-plugin/releases/latest/download/plugins.json";
const MAX_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct CatalogAsset {
    pub url: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub assets: BTreeMap<String, CatalogAsset>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct CatalogManifest {
    #[serde(default)]
    pub plugins: Vec<CatalogEntry>,
}

pub enum CatalogMsg {
    Loaded(Result<Vec<CatalogEntry>, String>),
    Installed {
        id: String,
        name: String,
        result: Result<(), String>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PluginTab {
    #[default]
    Installed,
    Permissions,
    Marketplace,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarketplaceFilter {
    #[default]
    All,
    Available,
    Installed,
    Updates,
}

#[derive(Default)]
pub struct CatalogState {
    pub entries: Vec<CatalogEntry>,
    pub loading: bool,
    pub error: Option<String>,
    pub installing: Option<String>,
    pub tab: PluginTab,
    pub query: String,
    pub filter: MarketplaceFilter,
    pub fetched_once: bool,
    /// Updates still to install.
    queue: Vec<CatalogEntry>,
    /// Say it when the catalog has updates (asked for at the start).
    announce: bool,
    job: Option<Job<CatalogMsg>>,
}

/// Whether an action for repositories, or for folders outside them, is offered here.
fn in_right_place<'a>(action: &ferret_plugins::Action, paths: impl Iterator<Item = &'a Path>) -> bool {
    let mut paths = paths.peekable();
    if let Some(first) = paths.peek() {
        let folder = match action.when {
            When::Background => Some(*first),
            _ => first.parent(),
        };
        if !folder.is_some_and(|f| action.fits_in(f)) {
            return false;
        }
    }
    let Some(side) = action.repository else { return true };
    let inside = side == ferret_plugins::Side::Inside;
    paths.peek().is_some() && paths.all(|p| ferret_plugins::repository_of(p).is_some() == inside)
}

impl CatalogState {
    /// Entries newer than what is installed.
    pub fn updates(&self, installed: &[Plugin]) -> Vec<CatalogEntry> {
        let newer = |e: &&CatalogEntry| {
            installed.iter().any(|p| {
                p.manifest.id == e.id
                    && is_user_installed(p)
                    && crate::updater::version_is_newer(&e.version, &p.manifest.version)
            })
        };
        self.entries.iter().filter(newer).cloned().collect()
    }

    pub fn filtered_entries(&self, installed: &[Plugin]) -> Vec<CatalogEntry> {
        let q = self.query.trim().to_ascii_lowercase();
        self.entries
            .iter()
            .filter(|entry| {
                let installed_plugin = installed.iter().find(|p| p.manifest.id == entry.id);
                let filter_ok = match self.filter {
                    MarketplaceFilter::All => true,
                    MarketplaceFilter::Available => installed_plugin.is_none(),
                    MarketplaceFilter::Installed => installed_plugin.is_some(),
                    MarketplaceFilter::Updates => installed_plugin
                        .is_some_and(|p| crate::updater::version_is_newer(&entry.version, &p.manifest.version)),
                };
                if !filter_ok {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                entry.name.to_ascii_lowercase().contains(&q)
                    || entry.id.to_ascii_lowercase().contains(&q)
                    || entry.description.to_ascii_lowercase().contains(&q)
                    || entry.extensions.iter().any(|ext| ext.to_ascii_lowercase().contains(&q))
            })
            .cloned()
            .collect()
    }
}

pub fn user_plugins_dir() -> Option<PathBuf> {
    ferret_core::settings::data_dir().map(|d| d.join("plugins"))
}

/// Where a plugin keeps what its updates must not delete. With settings of another folder
/// (the tests), it is next to them.
pub fn plugin_data_dir(id: &str, config: Option<&Path>) -> Option<PathBuf> {
    use ferret_core::settings::{config_dir, data_dir};
    let ours = config.is_none() || config == config_dir().as_deref();
    let base = if ours { data_dir()? } else { config?.to_path_buf() };
    is_valid_plugin_id(id).then(|| base.join("plugin-data").join(id))
}

pub fn is_user_installed(plugin: &Plugin) -> bool {
    let Some(root) = user_plugins_dir() else {
        return false;
    };
    let canon_root = root.canonicalize().unwrap_or(root);
    let canon_dir = plugin.dir.canonicalize().unwrap_or_else(|_| plugin.dir.clone());
    canon_dir.starts_with(canon_root)
}

fn remove_plugin_dir(id: &str, root: &Path) -> Result<(), String> {
    if !is_valid_plugin_id(id) {
        return Err(tr("Invalid plugin id").to_owned());
    }
    let target = root.join(id);
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| trf!("Cannot remove plugin: {e}", e = e))?;
    }
    Ok(())
}

pub fn platform_key() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "aarch64") => "linux-aarch64",
        ("linux", _) => "linux-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        ("windows", _) => "windows-x86_64",
        ("macos", "aarch64") => "macos-aarch64",
        ("macos", _) => "macos-x86_64",
        _ => "linux-x86_64",
    }
}

fn catalog_url() -> String {
    std::env::var("FERRET_PLUGIN_CATALOG")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| CATALOG_URL.to_owned())
}

fn is_allowed_catalog_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("https://")
        || trimmed.starts_with("http://127.0.0.1")
        || trimmed.starts_with("http://localhost")
}

fn is_valid_plugin_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn fetch_catalog() -> Result<Vec<CatalogEntry>, String> {
    let url = catalog_url();
    if !is_allowed_catalog_url(&url) {
        return Err(tr("Catalog URL must use HTTPS").to_owned());
    }
    let agent = ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .build(),
    );
    let mut response = agent
        .get(&url)
        .header("User-Agent", concat!("ferret/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| trf!("Catalog request failed: {e}", e = e))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| trf!("Could not read catalog: {e}", e = e))?;
    if let Some(key) = crate::updater::safety::plugin_key() {
        let bytes = download_with_retries(&format!("{url}.sig"))?;
        crate::updater::safety::verify_signature(&body, &String::from_utf8_lossy(&bytes), &key)?;
    }
    let manifest: CatalogManifest =
        serde_json::from_str(&body).map_err(|e| trf!("Invalid plugin catalog JSON: {e}", e = e))?;
    Ok(manifest.plugins)
}

/// Downloads with a "no data for a while" limit instead of a total one, so slow
/// connections can finish big archives, and retries a few times.
fn download_with_retries(url: &str) -> Result<Vec<u8>, String> {
    let mut last = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(1 << attempt));
        }
        let agent = ureq::Agent::new_with_config(
            ureq::config::Config::builder()
                .timeout_connect(Some(Duration::from_secs(20)))
                .timeout_recv_response(Some(Duration::from_secs(30)))
                .timeout_recv_body(Some(Duration::from_secs(300)))
                .build(),
        );
        let response = match agent
            .get(url)
            .header("User-Agent", concat!("ferret/", env!("CARGO_PKG_VERSION")))
            .call()
        {
            Ok(r) => r,
            Err(e) => {
                last = trf!("Download failed: {e}", e = e);
                continue;
            }
        };
        let mut bytes = Vec::new();
        match response
            .into_body()
            .into_reader()
            .take((MAX_ARCHIVE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
        {
            Ok(_) => return Ok(bytes),
            Err(e) => last = trf!("Download read failed: {e}", e = e),
        }
    }
    Err(trf!("{last}. Check your connection and try again.", last = last))
}

fn install_from_asset(id: &str, asset: &CatalogAsset, dest_root: &Path) -> Result<(), String> {
    if !is_valid_plugin_id(id) {
        return Err(tr("Invalid plugin id").to_owned());
    }
    if !is_allowed_catalog_url(&asset.url) {
        return Err(tr("Plugin archive URL must use HTTPS").to_owned());
    }
    let bytes = download_with_retries(&asset.url)?;
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(tr("Plugin archive exceeds 64 MiB limit").to_owned());
    }
    if !crate::updater::verify_sha256(&bytes, &asset.sha256) {
        return Err(tr("Plugin archive SHA-256 verification failed").to_owned());
    }

    std::fs::create_dir_all(dest_root).map_err(|e| trf!("Cannot create plugins folder: {e}", e = e))?;
    let stage_dir = dest_root.join(format!(".stage-{id}"));
    if stage_dir.exists() {
        let _ = std::fs::remove_dir_all(&stage_dir);
    }
    std::fs::create_dir_all(&stage_dir).map_err(|e| trf!("Cannot create staging dir: {e}", e = e))?;
    let is_zip = asset.url.ends_with(".zip");
    let archive_path = stage_dir.join(if is_zip { "plugin.zip" } else { "plugin.tar.gz" });
    std::fs::write(&archive_path, &bytes).map_err(|e| trf!("Write archive failed: {e}", e = e))?;

    let unpack_dir = stage_dir.join("unpack");
    std::fs::create_dir_all(&unpack_dir).map_err(|e| trf!("Cannot create unpack dir: {e}", e = e))?;
    let install_result = (|| -> Result<(), String> {
        extract_archive(&archive_path, &unpack_dir, is_zip)?;
        let source_dir = locate_manifest_dir(&unpack_dir)?;
        let target_dir = dest_root.join(id);
        // Ready first, swapped after: a full disk or a file in use leaves the old one.
        let ready = stage_dir.join("ready");
        copy_dir_recursive(&source_dir, &ready)?;
        ensure_executable(&ready);
        let old = stage_dir.join("old");
        // One that is ready has its files in use, and would go on being the old one.
        ferret_plugins::sessions::close(id);
        if target_dir.exists() {
            std::fs::rename(&target_dir, &old).map_err(|e| trf!("Cannot replace existing plugin: {e}", e = e))?;
        }
        std::fs::rename(&ready, &target_dir).map_err(|e| {
            let _ = std::fs::rename(&old, &target_dir);
            trf!("Cannot install the plugin: {e}", e = e)
        })
    })();
    let _ = std::fs::remove_dir_all(&stage_dir);
    install_result
}

fn extract_archive(archive: &Path, dest: &Path, _is_zip: bool) -> Result<(), String> {
    ferret_core::archive::extract(
        archive,
        dest,
        None,
        None,
        ferret_core::archive::Limits::default(),
        &ferret_core::worker::Cancel::default(),
        &mut |_, _| {},
    )
    .map(|_| ())
    .map_err(|e| trf!("Could not unpack the plugin archive: {e}", e = e))
}

fn locate_manifest_dir(root: &Path) -> Result<PathBuf, String> {
    if root.join("plugin.toml").is_file() {
        return Ok(root.to_path_buf());
    }
    let entries = std::fs::read_dir(root).map_err(|e| trf!("Cannot read unpacked archive: {e}", e = e))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join("plugin.toml").is_file() {
            return Ok(p);
        }
    }
    Err(tr("Downloaded archive does not contain plugin.toml").to_owned())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| trf!("Cannot create {path}: {e}", path = dst.display(), e = e))?;
    for entry in std::fs::read_dir(src).map_err(|e| trf!("Cannot read {path}: {e}", path = src.display(), e = e))? {
        let entry = entry.map_err(|e| trf!("Directory entry error: {e}", e = e))?;
        let file_type = entry.file_type().map_err(|e| trf!("File type error: {e}", e = e))?;
        if file_type.is_symlink() {
            continue;
        }
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if file_type.is_file() {
            std::fs::copy(entry.path(), &target)
                .map_err(|e| trf!("Cannot copy {path}: {e}", path = target.display(), e = e))?;
        }
    }
    Ok(())
}

fn ensure_executable(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && p.file_name().and_then(|n| n.to_str()) != Some("plugin.toml")
                    && let Ok(meta) = std::fs::metadata(&p)
                {
                    let mut perms = meta.permissions();
                    perms.set_mode(perms.mode() | 0o755);
                    let _ = std::fs::set_permissions(&p, perms);
                }
            }
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

pub struct PluginDone {
    /// The call, and whether it only brings a window up to date.
    pub call: crate::plugin_v3::Pending,
    pub quiet: bool,
    /// How many changes there had been when it was asked.
    pub turn: u64,
    pub plugin: String,
    pub result: Result<ferret_plugins::Response, String>,
    /// The pictures among its blocks.
    pub pictures: crate::preview::Placed,
}

/// Folders searched, in priority order: user plugins, `FERRET_PLUGIN_PATH`, then the
/// bundled `plugins/` next to the executable (or in the source tree for dev builds).
pub fn roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(dir) = ferret_core::settings::data_dir() {
        roots.push(dir.join("plugins"));
    }
    if let Some(extra) = std::env::var_os("FERRET_PLUGIN_PATH") {
        roots.extend(std::env::split_paths(&extra));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.join("plugins"));
        roots.push(dir.join("../share/ferret-rs/plugins"));
        // macOS: Ferret.app/Contents/MacOS/ferret-rs → Contents/Resources/plugins.
        roots.push(dir.join("../Resources/plugins"));
    }
    #[cfg(debug_assertions)]
    roots.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins")));
    roots.into_iter().map(|r| r.canonicalize().unwrap_or(r)).collect()
}

pub fn discover() -> (Vec<Plugin>, Vec<String>) {
    ferret_plugins::discover(&roots())
}

impl App {
    pub fn enabled_plugins(&self) -> impl Iterator<Item = &Plugin> {
        self.plugins
            .iter()
            .filter(|p| self.settings.enabled_plugins.contains(&p.manifest.id))
    }

    /// (plugin id, action id, title) for the selection.
    pub fn plugin_actions_for(&self, selection: &[Entry]) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        let language = ferret_core::i18n::current().code();
        if selection.is_empty() {
            return out;
        }
        let all_files = selection.iter().all(|e| !e.is_dir());
        let all_dirs = selection.iter().all(Entry::is_dir);
        for p in self.enabled_plugins() {
            for a in &p.manifest.actions {
                let kind_ok = match a.when {
                    When::File => all_files,
                    When::Dir => all_dirs,
                    When::Any => true,
                    When::Background | When::Row | When::Badge | When::Result => false,
                };
                let ext_ok =
                    a.selected.is_none_or(|n| n == selection.len()) && selection.iter().all(|e| a.takes(&e.name));
                let paths = selection.iter().map(|e| e.path.as_path());
                if kind_ok && ext_ok && in_right_place(a, paths) {
                    out.push((p.manifest.id.clone(), a.id.clone(), a.title_in(language).to_owned()));
                }
            }
        }
        out
    }

    pub fn plugin_actions_background(&self) -> Vec<(String, String, String)> {
        let language = ferret_core::i18n::current().code();
        let dir = self.tab().location.dir();
        self.enabled_plugins()
            .flat_map(|p| {
                p.manifest
                    .actions
                    .iter()
                    .filter(|a| a.when == When::Background && in_right_place(a, dir.into_iter()))
                    .map(|a| (p.manifest.id.clone(), a.id.clone(), a.title_in(language).to_owned()))
            })
            .collect()
    }

    pub fn run_plugin_action(&mut self, plugin: &str, action: &str) {
        let Some(p) = self.enabled_plugins().find(|p| p.manifest.id == plugin).cloned() else {
            return;
        };
        let action_def = p.manifest.actions.iter().find(|a| a.id == action).cloned();
        let paths = match action_def.map(|a| a.when) {
            Some(When::Background) => self
                .tab()
                .location
                .dir()
                .map(|d| vec![d.to_path_buf()])
                .unwrap_or_default(),
            _ => self.tab().selected_paths(),
        };
        self.start_plugin(crate::plugin_v3::Pending::new(plugin, action, paths));
    }

    pub fn poll_plugins(&mut self) {
        let mut done = Vec::new();
        self.plugin_jobs.retain(|job| {
            let msgs = job.drain();
            let finished = !msgs.is_empty();
            if finished {
                self.plugin_working.retain(|w| !w.is_of(job));
            }
            done.extend(msgs);
            !finished
        });
        if done.iter().any(|d| !d.quiet) {
            // The loading toast is replaced by the result.
            self.toasts.dismiss_all();
        }
        for d in done {
            self.plugin_answered(d);
        }
    }

    pub fn rediscover_plugins(&mut self) {
        let (plugins, errors) = discover();
        self.plugins = plugins;
        self.plugin_errors = errors;
        self.apply_plugin_policies();
        // The open guide shows the help of those there are now.
        if let Some(guide) = &mut self.guide_open {
            guide.forget_plugins();
        }
    }

    pub fn refresh_plugin_catalog(&mut self) {
        if self.plugin_catalog.loading {
            return;
        }
        self.plugin_catalog.loading = true;
        self.plugin_catalog.error = None;
        self.plugin_catalog.job = Some(worker::spawn("plugin-catalog", self.waker.clone(), |out, _| {
            out.send(CatalogMsg::Loaded(fetch_catalog()));
        }));
    }

    /// Looks for plugin updates without opening the settings.
    pub(crate) fn announce_plugin_updates(&mut self) {
        if self.settings.updates.enabled && self.plugins.iter().any(is_user_installed) {
            self.plugin_catalog.announce = true;
            self.refresh_plugin_catalog();
        }
    }

    pub fn update_all_plugins(&mut self) {
        self.plugin_catalog.queue = self.plugin_catalog.updates(&self.plugins);
        self.next_plugin_update();
    }

    fn next_plugin_update(&mut self) {
        if self.plugin_catalog.installing.is_none()
            && let Some(entry) = self.plugin_catalog.queue.pop()
        {
            self.install_official_plugin(entry);
        }
    }

    pub fn install_official_plugin(&mut self, entry: CatalogEntry) {
        if self.plugin_catalog.installing.is_some() {
            return;
        }
        let Some(asset) = entry.assets.get(platform_key()).cloned() else {
            self.plugin_catalog.error = Some(trf!(
                "No prebuilt {platform_key} binary for {name}",
                platform_key = platform_key(),
                name = entry.name
            ));
            return;
        };
        let Some(dest_root) = user_plugins_dir() else {
            self.plugin_catalog.error = Some(tr("No local data directory available").to_owned());
            return;
        };
        let id = entry.id.clone();
        let name = entry.name.clone();
        self.plugin_catalog.installing = Some(id.clone());
        self.plugin_catalog.error = None;
        self.plugin_catalog.job = Some(worker::spawn("plugin-install", self.waker.clone(), move |out, _| {
            let result = install_from_asset(&id, &asset, &dest_root);
            out.send(CatalogMsg::Installed { id, name, result });
        }));
    }

    pub fn poll_plugin_catalog(&mut self) {
        let Some(job) = &self.plugin_catalog.job else {
            return;
        };
        let msgs = job.drain();
        if msgs.is_empty() {
            return;
        }
        self.plugin_catalog.job = None;
        for msg in msgs {
            match msg {
                CatalogMsg::Loaded(Ok(entries)) => {
                    self.plugin_catalog.loading = false;
                    self.plugin_catalog.fetched_once = true;
                    self.plugin_catalog.entries = entries;
                    self.plugin_catalog.error = None;
                    let updates = self.plugin_catalog.updates(&self.plugins).len();
                    if std::mem::take(&mut self.plugin_catalog.announce) && updates > 0 {
                        let text = match updates {
                            1 => tr("A plugin has an update").to_owned(),
                            n => trf!("{n} plugins have updates", n = n),
                        };
                        let toast = Toast::new(ToastKind::Info, text).action(tr("Update")).duration(12.0);
                        let id = self.toasts.add(toast);
                        self.toast_actions.push((id, crate::commands::Command::UpdatePlugins));
                    }
                }
                CatalogMsg::Loaded(Err(err)) => {
                    self.plugin_catalog.loading = false;
                    self.plugin_catalog.fetched_once = true;
                    self.plugin_catalog.error = Some(err);
                }
                CatalogMsg::Installed { id, name, result } => {
                    self.plugin_catalog.installing = None;
                    match result {
                        Ok(()) => {
                            // Updating keeps a plugin that is off, off.
                            let is_new = !self.plugins.iter().any(|p| p.manifest.id == id);
                            if is_new && !self.settings.enabled_plugins.contains(&id) {
                                self.settings.enabled_plugins.push(id);
                                self.save_settings();
                            }
                            self.rediscover_plugins();
                            self.preview.clear_cache();
                            self.preview.path = None;
                            self.toasts
                                .add(Toast::new(ToastKind::Success, name).description(if is_new {
                                    tr("Official plugin installed and enabled.")
                                } else {
                                    tr("Official plugin installed.")
                                }));
                        }
                        Err(err) => {
                            self.plugin_catalog.error = Some(err.clone());
                            self.toasts
                                .add(Toast::new(ToastKind::Error, name).description(err).duration(8.0));
                        }
                    }
                    self.next_plugin_update();
                }
            }
        }
    }

    pub fn uninstall_plugin(&mut self, id: &str, name: &str) {
        let Some(root) = user_plugins_dir() else {
            self.plugin_catalog.error = Some(tr("No local data directory available").to_owned());
            return;
        };
        ferret_plugins::sessions::close(id);
        match remove_plugin_dir(id, &root) {
            Ok(()) => {
                // A model may take hundreds of megabytes.
                if let Some(data) = plugin_data_dir(id, self.config_dir.as_deref()).filter(|d| d.is_dir())
                    && let Err(e) = std::fs::remove_dir_all(&data)
                {
                    log::warn!("the data of {id} stay in {}: {e}", data.display());
                }
                let prev_len = self.settings.enabled_plugins.len();
                self.settings.enabled_plugins.retain(|p| p != id);
                let own = crate::listeners::saved_as(id, "");
                self.settings.plugin_listeners.retain(|l| !l.starts_with(&own));
                self.settings.plugin_memory.remove(id);
                if self.settings.enabled_plugins.len() != prev_len {
                    self.save_settings();
                }
                self.rediscover_plugins();
                self.preview.clear_cache();
                self.preview.path = None;
                self.toasts
                    .add(Toast::new(ToastKind::Success, name.to_owned()).description(tr("Plugin uninstalled.")));
            }
            Err(err) => {
                self.plugin_catalog.error = Some(err.clone());
                self.toasts.add(
                    Toast::new(ToastKind::Error, name.to_owned())
                        .description(err)
                        .duration(8.0),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_manifest_deserializes_and_selects_platform() {
        let json = r#"{
            "plugins": [
                {
                    "id": "official-pdf",
                    "name": "PDF Preview",
                    "version": "0.1.0",
                    "description": "Renders PDF pages",
                    "extensions": ["pdf"],
                    "assets": {
                        "linux-x86_64": {"url": "https://example.com/pdf.tar.gz", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"}
                    }
                }
            ]
        }"#;
        let manifest: CatalogManifest = serde_json::from_str(json).unwrap();
        assert_eq!(manifest.plugins.len(), 1);
        assert_eq!(manifest.plugins[0].id, "official-pdf");
        assert!(manifest.plugins[0].assets.contains_key("linux-x86_64"));
    }

    #[test]
    fn marketplace_filters_by_query_status_and_removes_plugin_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let installed_dir = tmp.path().join("official-pdf");
        std::fs::create_dir_all(&installed_dir).unwrap();
        std::fs::write(
            installed_dir.join("plugin.toml"),
            "api = 1\nid = \"official-pdf\"\nname = \"PDF Preview\"\nversion = \"0.0.9\"\ncommand = [\"echo\"]\n",
        )
        .unwrap();
        let (installed, errs) = ferret_plugins::discover(&[tmp.path().to_path_buf()]);
        assert!(errs.is_empty());

        let mut state = CatalogState {
            entries: vec![
                CatalogEntry {
                    id: "official-pdf".into(),
                    name: "PDF Preview".into(),
                    version: "0.1.0".into(),
                    description: "Renders PDFs".into(),
                    extensions: vec!["pdf".into()],
                    assets: BTreeMap::new(),
                },
                CatalogEntry {
                    id: "official-svg".into(),
                    name: "SVG Preview".into(),
                    version: "0.1.0".into(),
                    description: "Renders SVGs".into(),
                    extensions: vec!["svg".into(), "svgz".into()],
                    assets: BTreeMap::new(),
                },
            ],
            ..CatalogState::default()
        };

        assert_eq!(state.filtered_entries(&installed).len(), 2);

        state.query = "svgz".into();
        let by_ext = state.filtered_entries(&installed);
        assert_eq!(by_ext.len(), 1);
        assert_eq!(by_ext[0].id, "official-svg");

        state.query.clear();
        state.filter = MarketplaceFilter::Available;
        assert_eq!(state.filtered_entries(&installed).len(), 1);
        assert_eq!(state.filtered_entries(&installed)[0].id, "official-svg");

        state.filter = MarketplaceFilter::Installed;
        assert_eq!(state.filtered_entries(&installed).len(), 1);
        assert_eq!(state.filtered_entries(&installed)[0].id, "official-pdf");

        state.filter = MarketplaceFilter::Updates;
        assert_eq!(state.filtered_entries(&installed).len(), 1);
        assert_eq!(state.filtered_entries(&installed)[0].id, "official-pdf");

        remove_plugin_dir("official-pdf", tmp.path()).unwrap();
        assert!(!installed_dir.exists());
    }
}
