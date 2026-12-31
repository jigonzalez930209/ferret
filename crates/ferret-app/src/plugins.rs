//! Plugin discovery and calls from the UI (always on workers).
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::components::prelude::*;
use ferret_core::entry::Entry;
use ferret_core::settings::PluginCatalog;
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
    /// The address of its catalog, when it is not the official one.
    #[serde(skip)]
    pub source: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct CatalogManifest {
    #[serde(default)]
    pub plugins: Vec<CatalogEntry>,
}

pub enum CatalogMsg {
    /// What there is, and the catalogs that did not answer.
    Loaded(Vec<CatalogEntry>, Vec<String>),
    Installed {
        id: String,
        name: String,
        source: Option<String>,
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
    /// What is searched among the installed ones.
    pub own_query: String,
    /// Chosen in the marketplace, to install together.
    pub chosen: std::collections::BTreeSet<String>,
    /// Updates and chosen plugins still to install.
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

/// Writes the plugin to begin with, under a name that is free. Gives its folder and its id.
fn write_starter(root: &Path) -> std::io::Result<(PathBuf, String)> {
    const FILES: [(&str, &str); 2] = [
        (
            "plugin.toml",
            include_str!("../../../plugins/templates/starter/plugin.toml"),
        ),
        ("main.py", include_str!("../../../plugins/templates/starter/main.py")),
    ];
    std::fs::create_dir_all(root)?;
    let mut n = 1;
    let (dir, id) = loop {
        let id = if n == 1 {
            "my-plugin".to_owned()
        } else {
            format!("my-plugin-{n}")
        };
        let dir = root.join(&id);
        match std::fs::create_dir(&dir) {
            Ok(()) => break (dir, id),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    };
    for (name, text) in FILES {
        let text = text.replace("\"my-plugin\"", &format!("\"{id}\""));
        std::fs::write(dir.join(name), text)?;
    }
    Ok((dir, id))
}

/// `https://github.com/ana/plugins/releases/…` → `github.com/ana/plugins`. The site is always
/// there: a name of their own could say that it is the official one.
fn short_address(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let folders = rest.split('/').filter(|p| !p.is_empty()).count().saturating_sub(1);
    let kept: Vec<&str> = parts.by_ref().take(folders.clamp(1, 3)).collect();
    kept.join("/")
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

/// The official catalog and those of others, one after another.
fn fetch_all(others: &[PluginCatalog]) -> (Vec<Vec<CatalogEntry>>, Vec<String>) {
    let (mut found, mut errors) = (Vec::new(), Vec::new());
    let official = fetch_catalog(&catalog_url(), crate::updater::safety::plugin_key(), None);
    found.push(official.unwrap_or_else(|e| {
        errors.push(e);
        Vec::new()
    }));
    for other in others {
        let answer = match crate::updater::safety::public_key(&other.key) {
            // Without its key, it could be anybody's.
            None => Err(tr("Its key is not valid").to_owned()),
            key => fetch_catalog(&other.url, key, Some(&other.url)),
        };
        match answer {
            Ok(entries) => found.push(entries),
            Err(e) => errors.push(format!("{}: {e}", other.name)),
        }
    }
    (found, errors)
}

/// One plugin for each id: the first catalog that has it, and the official one is the first.
/// One that is installed only comes from where it came: nobody else can replace it.
fn merge(
    catalogs: Vec<Vec<CatalogEntry>>,
    installed: &[Plugin],
    sources: &BTreeMap<String, String>,
) -> Vec<CatalogEntry> {
    let mut all: Vec<CatalogEntry> = Vec::new();
    for entry in catalogs.into_iter().flatten() {
        let here = installed.iter().any(|p| p.manifest.id == entry.id);
        let same_origin = !here || sources.get(&entry.id) == entry.source.as_ref();
        if same_origin && !all.iter().any(|e| e.id == entry.id) {
            all.push(entry);
        }
    }
    all
}

fn fetch_catalog(url: &str, key: Option<Vec<u8>>, source: Option<&str>) -> Result<Vec<CatalogEntry>, String> {
    if !is_allowed_catalog_url(url) {
        return Err(tr("Catalog URL must use HTTPS").to_owned());
    }
    let agent = ureq::Agent::new_with_config(
        ureq::config::Config::builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .build(),
    );
    let mut response = agent
        .get(url)
        .header("User-Agent", concat!("ferret/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| trf!("Catalog request failed: {e}", e = e))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| trf!("Could not read catalog: {e}", e = e))?;
    if let Some(key) = key {
        let bytes = download_with_retries(&format!("{url}.sig"))?;
        let checked = crate::updater::safety::verify_signature(&body, &String::from_utf8_lossy(&bytes), &key);
        checked.map_err(|e| match source {
            Some(_) => tr("The catalog is not signed with its key, so it was not used.").to_owned(),
            None => e,
        })?;
    }
    let mut manifest: CatalogManifest =
        serde_json::from_str(&body).map_err(|e| trf!("Invalid plugin catalog JSON: {e}", e = e))?;
    for entry in &mut manifest.plugins {
        entry.source = source.map(str::to_owned);
    }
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
    let has = |dir: &Path| ferret_plugins::MANIFESTS.iter().any(|name| dir.join(name).is_file());
    if has(root) {
        return Ok(root.to_path_buf());
    }
    let entries = std::fs::read_dir(root).map_err(|e| trf!("Cannot read unpacked archive: {e}", e = e))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && has(&p) {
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
                    && p.extension().is_none_or(|e| e != "toml")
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
        let others = self.settings.plugin_catalogs.clone();
        let (installed, sources) = (self.plugins.clone(), self.settings.plugin_sources.clone());
        self.plugin_catalog.job = Some(worker::spawn("plugin-catalog", self.waker.clone(), move |out, _| {
            let (found, errors) = fetch_all(&others);
            out.send(CatalogMsg::Loaded(merge(found, &installed, &sources), errors));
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

    /// Installs them one after another, in the order they are listed.
    pub fn install_plugins(&mut self, mut entries: Vec<CatalogEntry>) {
        entries.reverse();
        self.plugin_catalog.queue = entries;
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
        let source = entry.source.clone();
        self.plugin_catalog.installing = Some(id.clone());
        self.plugin_catalog.error = None;
        self.plugin_catalog.job = Some(worker::spawn("plugin-install", self.waker.clone(), move |out, _| {
            let result = install_from_asset(&id, &asset, &dest_root);
            out.send(CatalogMsg::Installed {
                id,
                name,
                source,
                result,
            });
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
                CatalogMsg::Loaded(entries, errors) => {
                    self.plugin_catalog.loading = false;
                    self.plugin_catalog.fetched_once = true;
                    self.plugin_catalog.entries = entries;
                    self.plugin_catalog.error = (!errors.is_empty()).then(|| errors.join("\n"));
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
                CatalogMsg::Installed {
                    id,
                    name,
                    source,
                    result,
                } => {
                    self.plugin_catalog.installing = None;
                    match result {
                        Ok(()) => {
                            // Updating keeps a plugin that is off, off.
                            let is_new = !self.plugins.iter().any(|p| p.manifest.id == id);
                            let from = source.as_deref().map(|s| self.catalog_name(s));
                            match source {
                                Some(source) => self.settings.plugin_sources.insert(id.clone(), source),
                                None => self.settings.plugin_sources.remove(&id),
                            };
                            self.save_settings();
                            if is_new && !self.settings.enabled_plugins.contains(&id) {
                                self.settings.enabled_plugins.push(id);
                                self.save_settings();
                            }
                            self.rediscover_plugins();
                            self.preview.clear_cache();
                            self.preview.path = None;
                            let text = match (from, is_new) {
                                (Some(from), _) => trf!("Installed from {name}.", name = from),
                                (None, true) => tr("Official plugin installed and enabled.").to_owned(),
                                (None, false) => tr("Official plugin installed.").to_owned(),
                            };
                            self.toasts.add(Toast::new(ToastKind::Success, name).description(text));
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

    /// Makes a plugin that works in the folder of the user, on, and goes to it.
    fn make_plugin(&mut self, root: &Path) -> Result<PathBuf, String> {
        let (dir, id) = write_starter(root).map_err(|e| e.to_string())?;
        self.settings.enabled_plugins.push(id);
        self.save_settings();
        Ok(dir)
    }

    pub(crate) fn new_plugin(&mut self) {
        let made = match user_plugins_dir() {
            Some(root) => self.make_plugin(&root),
            None => Err(tr("No local data directory available").to_owned()),
        };
        match made {
            Ok(dir) => {
                self.rediscover_plugins();
                self.settings_open = false;
                self.open_tab(crate::tab::Location::Dir(dir));
                self.toasts.success(tr(
                    "Your plugin is on: it is in the menu of text files. Change main.py and try again.",
                ));
            }
            Err(e) => {
                self.toasts.error(e);
            }
        }
    }

    /// What a catalog of others is called.
    pub(crate) fn catalog_name(&self, url: &str) -> String {
        let of = self.settings.plugin_catalogs.iter().find(|c| c.url == url);
        of.map_or_else(|| url.to_owned(), |c| c.name.clone())
    }

    /// Adds a catalog of others, and says what is wrong with it if anything.
    pub fn add_plugin_catalog(&mut self, url: &str, key: &str) -> Result<(), String> {
        let (url, key) = (url.trim(), key.trim().to_lowercase());
        if !is_allowed_catalog_url(url) {
            return Err(tr("Catalog URL must use HTTPS").to_owned());
        }
        if crate::updater::safety::public_key(&key).is_none() {
            return Err(tr("The key has 64 letters and digits: whoever publishes the catalog gives it").to_owned());
        }
        if url == catalog_url() || self.settings.plugin_catalogs.iter().any(|c| c.url == url) {
            return Err(tr("That catalog is there already").to_owned());
        }
        let name = short_address(url);
        let url = url.to_owned();
        self.settings.plugin_catalogs.push(PluginCatalog { name, url, key });
        self.save_settings();
        self.refresh_plugin_catalog();
        Ok(())
    }

    /// What was installed from it stays, without updates.
    pub(crate) fn remove_plugin_catalog(&mut self, url: &str) {
        self.settings.plugin_catalogs.retain(|c| c.url != url);
        let entries = &mut self.plugin_catalog.entries;
        entries.retain(|e| e.source.as_deref() != Some(url));
        self.save_settings();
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
                // One with its name from another place is another plugin: it asks again.
                if self.settings.plugin_sources.remove(id).is_some() {
                    self.settings.plugin_grants.remove(id);
                    self.settings.plugin_asked.remove(id);
                }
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
                    source: None,
                },
                CatalogEntry {
                    id: "official-svg".into(),
                    name: "SVG Preview".into(),
                    version: "0.1.0".into(),
                    description: "Renders SVGs".into(),
                    extensions: vec!["svg".into(), "svgz".into()],
                    assets: BTreeMap::new(),
                    source: None,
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

    #[test]
    fn nobody_takes_the_name_of_another_plugin() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("theirs");
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = "api = 1\nid = \"theirs\"\nname = \"T\"\nversion = \"1\"\ncommand = [\"echo\"]\n";
        std::fs::write(dir.join("plugin.toml"), manifest).unwrap();
        let (installed, _) = ferret_plugins::discover(&[tmp.path().to_path_buf()]);
        let entry = |id: &str, source: Option<&str>| CatalogEntry {
            id: id.into(),
            name: id.into(),
            version: "2".into(),
            description: String::new(),
            extensions: Vec::new(),
            assets: BTreeMap::new(),
            source: source.map(str::to_owned),
        };
        let catalogs = || {
            vec![
                vec![entry("pdf", None)],
                vec![
                    entry("pdf", Some("a")),
                    entry("theirs", Some("a")),
                    entry("own", Some("a")),
                ],
                vec![entry("theirs", Some("b")), entry("own", Some("b"))],
            ]
        };
        let named = |sources: &BTreeMap<String, String>| {
            let all = merge(catalogs(), &installed, sources).into_iter();
            all.map(|e| (e.id, e.source.unwrap_or_default())).collect::<Vec<_>>()
        };
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(named(&BTreeMap::new()), [pair("pdf", ""), pair("own", "a")]);
        let from_b = BTreeMap::from([pair("theirs", "b")]);
        assert_eq!(named(&from_b), [pair("pdf", ""), pair("own", "a"), pair("theirs", "b")]);
        assert_eq!(
            short_address("https://github.com/ana/plugins/releases/latest/download/plugins.json"),
            "github.com/ana/plugins"
        );
        assert_eq!(short_address("https://ana.dev/plugins.json"), "ana.dev");
    }

    /// Answers with these files, as many times as it is asked.
    fn serve(files: Vec<(&'static str, String)>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut lines = BufReader::new(&stream).lines();
                let first = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|l| l.is_ok_and(|l| !l.is_empty())) {}
                let path = first.split(' ').nth(1).unwrap();
                let body = files.iter().find(|(p, _)| *p == path).map(|(_, b)| b.as_str());
                let (code, body) = body.map_or(("404 Not Found", ""), |b| ("200 OK", b));
                let size = body.len();
                let _ = write!(
                    &stream,
                    "HTTP/1.1 {code}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}"
                );
            }
        });
        base
    }

    #[test]
    fn a_catalog_of_others_needs_its_signature() {
        use ring::signature::KeyPair as _;
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let keys = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let body = r#"{"plugins": [{"id": "own", "name": "Own", "version": "1", "source": "official"}]}"#;
        let signature = hex(keys.sign(body.as_bytes()).as_ref());
        let base = serve(vec![
            ("/good.json", body.into()),
            ("/good.json.sig", signature.clone()),
            ("/changed.json", body.replace("Own", "Not")),
            ("/changed.json.sig", signature),
        ]);
        let key = Some(keys.public_key().as_ref().to_vec());
        let get = |name: &str| {
            let url = format!("{base}/{name}");
            fetch_catalog(&url, key.clone(), Some(&url))
        };
        let found = get("good.json").unwrap();
        assert_eq!(
            found[0].source,
            Some(format!("{base}/good.json")),
            "it cannot say that it is another"
        );
        assert!(get("changed.json").unwrap_err().contains("not signed"));
    }

    #[test]
    fn a_new_plugin_loads_and_takes_no_name_of_another() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("plugins");
        for id in ["my-plugin", "my-plugin-2"] {
            let (dir, made) = write_starter(&root).unwrap();
            assert_eq!(
                (made.as_str(), Plugin::load(&dir).unwrap().manifest.id.as_str()),
                (id, id)
            );
        }
    }
}
