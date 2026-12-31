//! Atomic persistence, schema migrations and portable settings [`Bundle`]s.
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::i18n::tr;
use crate::trf;

use super::{APP, SCHEMA, Settings};

const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

impl Settings {
    /// The parts that make sense on another computer: no paths, window or session.
    pub fn portable(&self) -> Self {
        let blank = Self::default();
        Self {
            file_labels: blank.file_labels,
            hidden_items: blank.hidden_items,
            folder_views: blank.folder_views,
            folder_groups: blank.folder_groups,
            folder_view_inherit: blank.folder_view_inherit,
            folder_sorts: blank.folder_sorts,
            folder_columns: blank.folder_columns,
            place_icons: blank.place_icons,
            favorites: blank.favorites,
            pinned_places: blank.pinned_places,
            places_order: blank.places_order,
            plugin_grants: blank.plugin_grants,
            plugin_asked: blank.plugin_asked,
            enabled_plugins: blank.enabled_plugins,
            remote_profiles: blank.remote_profiles,
            sync_pairs: blank.sync_pairs,
            rules: blank.rules,
            indexed_folders: blank.indexed_folders,
            tab_groups: blank.tab_groups,
            last_version: blank.last_version,
            last_cleanup: blank.last_cleanup,
            window_pos: blank.window_pos,
            window_size: blank.window_size,
            window_maximized: blank.window_maximized,
            open_tabs: blank.open_tabs,
            active_tab: blank.active_tab,
            split_open: blank.split_open,
            split_ratio: blank.split_ratio,
            focused_right: blank.focused_right,
            pane_slots: blank.pane_slots,
            split_ratio_down: blank.split_ratio_down,
            more_panes: blank.more_panes,
            other_tabs: blank.other_tabs,
            other_active: blank.other_active,
            collections: self.collections.iter().filter(|c| c.root.is_none()).cloned().collect(),
            ..self.clone()
        }
    }

    /// The names of the options that are not at their default, of those in `keys`.
    pub fn changed<'a>(&self, keys: &[&'a str]) -> Vec<&'a str> {
        let (Ok(mine), Ok(default)) = (toml::Table::try_from(self), toml::Table::try_from(Self::default())) else {
            return Vec::new();
        };
        keys.iter()
            .filter(|k| mine.get(**k) != default.get(**k))
            .copied()
            .collect()
    }

    /// These settings with some options back at their default.
    pub fn with_defaults(&self, keys: &[&str]) -> Self {
        let (Ok(mut mine), Ok(default)) = (toml::Table::try_from(self), toml::Table::try_from(Self::default())) else {
            return self.clone();
        };
        for key in keys {
            match default.get(*key) {
                Some(value) => mine.insert((*key).to_owned(), value.clone()),
                None => mine.remove(*key),
            };
        }
        mine.try_into().unwrap_or_else(|_| self.clone())
    }

    /// Takes everything portable from `from` and keeps this computer's own state.
    pub fn import(&mut self, from: Self) {
        let mine = self.clone();
        let mut collections = mine.collections;
        for c in &from.collections {
            if !collections.contains(c) {
                collections.push(c.clone());
            }
        }
        *self = Self {
            schema: SCHEMA,
            file_labels: mine.file_labels,
            hidden_items: mine.hidden_items,
            folder_views: mine.folder_views,
            folder_groups: mine.folder_groups,
            folder_view_inherit: mine.folder_view_inherit,
            folder_sorts: mine.folder_sorts,
            folder_columns: mine.folder_columns,
            place_icons: mine.place_icons,
            favorites: mine.favorites,
            pinned_places: mine.pinned_places,
            places_order: mine.places_order,
            plugin_grants: mine.plugin_grants,
            plugin_asked: mine.plugin_asked,
            enabled_plugins: mine.enabled_plugins,
            plugin_catalogs: mine.plugin_catalogs,
            plugin_sources: mine.plugin_sources,
            remote_profiles: mine.remote_profiles,
            sync_pairs: mine.sync_pairs,
            rules: mine.rules,
            indexed_folders: mine.indexed_folders,
            tab_groups: mine.tab_groups,
            last_version: mine.last_version,
            last_cleanup: mine.last_cleanup,
            window_pos: mine.window_pos,
            window_size: mine.window_size,
            window_maximized: mine.window_maximized,
            open_tabs: mine.open_tabs,
            active_tab: mine.active_tab,
            split_open: mine.split_open,
            split_ratio: mine.split_ratio,
            focused_right: mine.focused_right,
            pane_slots: mine.pane_slots,
            split_ratio_down: mine.split_ratio_down,
            more_panes: mine.more_panes,
            other_tabs: mine.other_tabs,
            other_active: mine.other_active,
            collections,
            ..from
        };
    }
}

/// With a folder of this name next to the program, everything is kept in it: to carry Ferret on
/// a USB stick, leaving nothing on the computer.
pub const PORTABLE: &str = "ferret-portable-data";

/// The folder with everything, when Ferret is carried. It is looked for once.
pub fn portable_dir() -> Option<&'static Path> {
    static FOUND: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    let find = || {
        let exe = std::env::current_exe().ok()?;
        let var = |name| std::env::var_os(name).map(PathBuf::from);
        portable_next_to(&exe, var("APPDIR").zip(var("APPIMAGE")))
    };
    FOUND.get_or_init(find).as_deref()
}

/// An AppImage runs from a folder of its own (`APPDIR`): what counts is where its file is.
pub(super) fn portable_next_to(exe: &Path, image: Option<(PathBuf, PathBuf)>) -> Option<PathBuf> {
    // Those of another AppImage that has started this one do not count.
    let image = image.filter(|(dir, _)| exe.starts_with(dir));
    let file = image.map_or_else(|| exe.to_path_buf(), |(_, file)| file);
    Some(file.parent()?.join(PORTABLE)).filter(|d| d.is_dir())
}

/// What can be made again: small pictures, sizes, indexes.
pub fn cache_dir() -> Option<PathBuf> {
    match portable_dir() {
        Some(dir) => Some(dir.join("cache")),
        None => Some(dirs::cache_dir()?.join(APP)),
    }
}

pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = portable_dir() {
        return Some(dir.to_path_buf());
    }
    Some(dirs::config_dir()?.join(APP))
}

pub fn data_dir() -> Option<PathBuf> {
    if let Some(dir) = portable_dir() {
        return Some(dir.to_path_buf());
    }
    Some(dirs::data_dir()?.join(APP))
}

pub fn settings_path() -> Option<PathBuf> {
    Some(config_dir()?.join("settings.toml"))
}

/// Settings and custom themes in one file, to move them to another computer.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Bundle {
    /// Format of the file; its presence tells it from any other TOML.
    pub ferret_profile: u32,
    pub settings: Settings,
    /// Theme files: name without extension → text.
    pub themes: BTreeMap<String, String>,
}

impl Bundle {
    /// Collects the portable settings and the theme files.
    pub fn collect(settings: &Settings, themes_dir: Option<&Path>) -> Self {
        let mut themes = BTreeMap::new();
        for file in themes_dir
            .and_then(|d| fs::read_dir(d).ok())
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = file.path();
            if path.extension().is_some_and(|e| e == "toml")
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                && let Ok(text) = fs::read_to_string(&path)
            {
                themes.insert(stem.to_owned(), text);
            }
        }
        Self {
            ferret_profile: 1,
            settings: settings.portable(),
            themes,
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        write_atomic(path, text.as_bytes())
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        if fs::metadata(path).is_ok_and(|m| m.len() > MAX_SETTINGS_BYTES) {
            return Err(tr("the file is too large").into());
        }
        let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let bundle: Self = toml::from_str(&text).map_err(|e| describe_error(&text, &e))?;
        if bundle.ferret_profile == 0 {
            return Err(tr("this is not a Ferret settings export").into());
        }
        if bundle.ferret_profile > 1 {
            return Err(tr("it was exported by a newer version of Ferret").into());
        }
        // The names become files in the themes folder.
        if let Some(bad) = bundle
            .themes
            .keys()
            .find(|k| k.is_empty() || k.starts_with('.') || k.contains(['/', '\\', ':']))
        {
            return Err(trf!("invalid theme name \"{bad}\"", bad = bad));
        }
        Ok(bundle)
    }
}

/// "line 12, `text_size = "big"`: …", from a TOML error.
pub(crate) fn describe_error(text: &str, error: &toml::de::Error) -> String {
    let message = error.message();
    match error.span() {
        Some(span) => {
            let before = text.get(..span.start).unwrap_or(text);
            let line = before.matches('\n').count();
            let code = text.lines().nth(line).unwrap_or_default().trim();
            trf!(
                "line {x}, `{code}`: {message}",
                x = line + 1,
                code = code,
                message = message
            )
        }
        None => message.to_owned(),
    }
}

/// Loads the settings and says what went wrong, if anything. A file that cannot be read
/// is kept next to it as `settings.toml.broken`, and one written by an older version is
/// kept as `settings.toml.v1.bak`, so nothing the user configured is lost.
pub fn load_checked(path: &Path) -> (Settings, Option<String>) {
    let Ok(text) = fs::read_to_string(path) else {
        return (Settings::default(), None);
    };
    let found = text.parse::<toml::Table>().ok();
    let schema = found
        .as_ref()
        .and_then(|t| t.get("schema"))
        .and_then(toml::Value::as_integer)
        .unwrap_or(1);
    let mut backup = path.as_os_str().to_owned();
    if let Err(error) = toml::from_str::<Settings>(&text) {
        backup.push(".broken");
        let kept = fs::copy(path, &backup).is_ok();
        let kept = if kept {
            trf!(" It was kept as {path}.", path = Path::new(&backup).display())
        } else {
            String::new()
        };
        let why = describe_error(&text, &error);
        return (
            Settings::default(),
            Some(trf!(
                "The settings file has an error: {why}. Defaults are in use.{kept}",
                why = why,
                kept = kept
            )),
        );
    }
    let mut settings = load_from(path);
    if schema < i64::from(SCHEMA) {
        backup.push(format!(".v{schema}.bak"));
        if !Path::new(&backup).exists() {
            let _ = fs::copy(path, &backup);
        }
        // Someone who already uses Ferret does not need the welcome.
        settings.welcomed = true;
        settings.advanced_settings = true;
        // Older versions left a "/" after the name of labelled files that were renamed.
        settings.file_labels = std::mem::take(&mut settings.file_labels)
            .into_iter()
            .map(|(path, id)| match path.strip_suffix(['/', '\\']) {
                Some(clean) if clean.contains(['/', '\\']) => (clean.to_owned(), id),
                _ => (path, id),
            })
            .collect();
        settings.schema = SCHEMA;
    }
    (settings, None)
}

/// Missing or invalid file → defaults (logged).
pub fn load_from(path: &Path) -> Settings {
    if fs::metadata(path).is_ok_and(|m| m.len() > MAX_SETTINGS_BYTES) {
        log::warn!("{} is too large; using defaults", path.display());
        return Settings::default();
    }
    match fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).unwrap_or_else(|error| {
            log::warn!("invalid {}: {error}; using defaults", path.display());
            Settings::default()
        }),
        Err(_) => Settings::default(),
    }
}

pub fn load() -> Settings {
    settings_path().map(|p| load_from(&p)).unwrap_or_default()
}

/// Writes the settings atomically.
pub fn save_to(settings: &Settings, path: &Path) -> io::Result<()> {
    let text = toml::to_string_pretty(settings).map_err(io::Error::other)?;
    write_atomic(path, text.as_bytes())
}

/// Writes through a private temporary file and an atomic rename.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    io::Write::write_all(&mut tmp, bytes)?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub fn save(settings: &Settings) -> io::Result<()> {
    match settings_path() {
        Some(path) => save_to(settings, &path),
        None => Ok(()),
    }
}
