//! `~/.config/ferret-rs/settings.toml`: loaded once, saved atomically on change.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::entry::{SortDir, SortKey};
use crate::props::HashAlgo;

pub const APP: &str = "ferret-rs";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ViewMode {
    #[default]
    List,
    Grid,
    Columns,
    /// Disk usage map of the folder (a treemap). Never remembered per folder.
    Map,
}

/// What to do when a copy target already exists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConflictPolicy {
    #[default]
    Ask,
    Overwrite,
    OverwriteIfNewer,
    Skip,
    Rename,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    pub enabled: bool,
    pub auto: bool,
    pub manifest_url: String,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            auto: true,
            manifest_url: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CopySettings {
    pub verify: bool,
    pub hash: HashAlgo,
    pub conflict: ConflictPolicy,
    /// Copy buffer in KiB.
    pub buffer_kib: u32,
    /// Seconds a copier window stays open after a clean finish; 0 keeps it open.
    pub auto_close_secs: u32,
    /// Continue interrupted copies where they stopped.
    pub resume: bool,
    /// Attempts after a read or write error.
    pub retries: u32,
    /// Speed limit in MB/s (0 = none).
    pub limit_mb: u32,
}

impl Default for CopySettings {
    fn default() -> Self {
        Self {
            verify: false,
            hash: HashAlgo::Blake3,
            conflict: ConflictPolicy::Ask,
            buffer_kib: 1024,
            auto_close_secs: 4,
            resume: true,
            retries: 3,
            limit_mb: 0,
        }
    }
}

/// A saved query: a smart collection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    pub name: String,
    /// Query text (see [`crate::query`]).
    pub query: String,
    /// Folder the query runs in; `None` = the home folder.
    #[serde(default)]
    pub root: Option<PathBuf>,
}

/// Which toolbar buttons are shown (the path bar is always there).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarItems {
    /// Back / Forward / Up.
    pub navigation: bool,
    pub filter: bool,
    pub view_switcher: bool,
    pub previewer: bool,
    pub settings: bool,
    pub terminal: bool,
    pub new_folder: bool,
}

impl Default for ToolbarItems {
    fn default() -> Self {
        Self {
            navigation: true,
            filter: true,
            view_switcher: true,
            previewer: true,
            settings: true,
            terminal: false,
            new_folder: false,
        }
    }
}

/// Which status bar segments are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusItems {
    pub item_count: bool,
    pub selection: bool,
    pub free_space: bool,
    pub clipboard: bool,
    pub transfers: bool,
    pub hints: bool,
}

impl Default for StatusItems {
    fn default() -> Self {
        Self {
            item_count: true,
            selection: true,
            free_space: true,
            clipboard: true,
            transfers: true,
            hints: true,
        }
    }
}

/// Which optional sidebar sections are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarSections {
    pub starred: bool,
    pub devices: bool,
}

impl Default for SidebarSections {
    fn default() -> Self {
        Self {
            starred: true,
            devices: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Rebound shortcuts: binding id → "Ctrl+Shift+P". Missing ids keep their default.
    pub keybindings: BTreeMap<String, String>,
    /// Color labels: absolute path → label id (see [`crate::labels`]).
    pub file_labels: BTreeMap<String, String>,
    /// Saved queries shown in the sidebar.
    pub collections: Vec<Collection>,
    pub toolbar: ToolbarItems,
    pub status_bar: StatusItems,
    pub sidebar_sections: SidebarSections,
    /// crisol theme id ("github-dark") or `custom:<file stem>`.
    pub theme: String,
    pub follow_system: bool,
    pub reduced_motion: bool,
    /// Larger text, roomier rows, drag-to-scroll and long-press menus.
    pub touch: bool,
    pub accent: Option<String>,
    /// "compact" | "default" | "comfortable" (shown as Compact / Cozy / Spacious).
    pub density: String,
    /// "sharp" | "rounded" | "pill": corner roundness of controls and cards.
    pub corner_style: String,
    /// Draw no drop shadows (flat look, cheaper on low-end GPUs).
    pub flat_shadows: bool,
    /// Alternate row shading in the List view.
    pub list_zebra: bool,
    /// Thin divider lines between List rows.
    pub list_dividers: bool,
    /// Size of all text, in percent of the default (one of [`TEXT_SIZES`]).
    pub text_size: u16,
    /// Widths of the list's Size and Modified columns, in points (the name column
    /// takes the rest).
    pub list_columns: [u16; 2],
    /// Size of the whole interface (text, icons, spacing), in percent (one of
    /// [`UI_SCALES`]).
    pub ui_scale: u16,
    pub show_hidden: bool,
    /// Open archives (.zip, .tar.gz, .7z…) like folders instead of with the default app.
    pub browse_archives: bool,
    /// Large thumbnails in Grid view (a photo gallery).
    pub gallery: bool,
    /// Disk space for saved thumbnails, in MB (0 = none are saved).
    pub thumb_cache_mb: u32,
    /// Seconds per picture in the lightbox slideshow.
    pub slideshow_secs: u8,
    /// Left out of usage reports: names (`node_modules`), patterns (`*.iso`) or paths.
    pub scan_exclude: Vec<String>,
    /// Usage reports stay on the drive they start on.
    pub scan_one_filesystem: bool,
    /// "Old files": not used for this many months…
    pub old_files_months: u16,
    /// …and at least this many MB.
    pub old_files_min_mb: u32,
    /// Remind to clean up every this many days (0 = never).
    pub cleanup_reminder_days: u16,
    /// When Clean Up was last opened (seconds since 1970).
    pub last_cleanup: u64,
    /// Run plugins confined (bubblewrap on Linux) when possible.
    pub plugin_sandbox: bool,
    /// Memory cap for sandboxed plugins, in MB.
    pub plugin_memory_mb: u64,
    /// Permissions answered per plugin id (present = the user was asked).
    pub plugin_grants: std::collections::BTreeMap<String, Vec<String>>,
    /// Automation rules.
    pub rules: Vec<crate::rules::Rule>,
    /// A toast when a drive or phone is plugged in.
    pub notify_devices: bool,
    /// Saved server connections (no passwords).
    pub remote_profiles: Vec<crate::remote::Profile>,
    /// Look for servers on the local network (mDNS) in My PC.
    pub discover_servers: bool,
    /// Seconds to wait for a server before giving up.
    pub remote_timeout_secs: u32,
    pub show_preview: bool,
    pub sort_key: SortKey,
    pub sort_dir: SortDir,
    pub view: ViewMode,
    /// Per-folder view overrides (absolute path → mode).
    pub folder_views: BTreeMap<String, ViewMode>,
    /// Folders whose view also applies to every folder below them that has no view of
    /// its own ("Apply to all subfolders").
    pub folder_view_inherit: BTreeSet<String>,
    pub favorites: Vec<PathBuf>,
    pub pinned_places: Vec<PathBuf>,
    pub places_order: Vec<PathBuf>,
    pub enabled_plugins: Vec<String>,
    pub copy: CopySettings,
    pub updates: UpdateSettings,
    pub window_pos: Option<[i32; 2]>,
    pub window_size: Option<[u16; 2]>,
    pub window_maximized: bool,
    pub sidebar_open: bool,
    pub sidebar_width: u16,
    pub preview_width: u16,
    pub map_mode: String,
    pub open_tabs: Vec<SavedTab>,
    pub active_tab: usize,
    /// Two folders side by side. The second pane keeps its own tabs.
    #[serde(default)]
    pub split_open: bool,
    /// Width of the left pane, in percent of the pair (22–78).
    #[serde(default = "default_split_ratio")]
    pub split_ratio: u8,
    /// The pane that receives keys is the one on the right.
    #[serde(default)]
    pub focused_right: bool,
    /// Tabs of the pane that is not the one `open_tabs` describes.
    #[serde(default)]
    pub other_tabs: Vec<SavedTab>,
    #[serde(default)]
    pub other_active: usize,
}

fn default_split_ratio() -> u8 {
    50
}

/// Default widths of the list's Size and Modified columns.
pub const DEFAULT_LIST_COLUMNS: [u16; 2] = [170, 140];
pub const DEFAULT_SIDEBAR_WIDTH: u16 = 224;
pub const DEFAULT_PREVIEW_WIDTH: u16 = 300;
/// Limits of a resizable list column, in points.
pub const MIN_COLUMN: f32 = 64.0;
pub const MAX_COLUMN: f32 = 480.0;
const MIN_PANEL_WIDTH: f32 = 160.0;
const MAX_PANEL_WIDTH: f32 = 560.0;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedTab {
    pub location: PathBuf,
    #[serde(default)]
    pub view: ViewMode,
    #[serde(default)]
    pub pinned: bool,
}

/// The text sizes offered, in percent. crisol scales text between 75 % and 150 %.
pub const TEXT_SIZES: [u16; 6] = [75, 90, 100, 110, 125, 150];

/// The interface scales offered, in percent.
pub const UI_SCALES: [u16; 8] = [75, 90, 100, 110, 125, 150, 175, 200];

impl Settings {
    /// The text scale factor, held to what crisol supports.
    pub fn text_scale(&self) -> f32 {
        (f32::from(self.text_size) / 100.0).clamp(0.75, 1.5)
    }

    /// The interface zoom factor, held to the offered range.
    pub fn ui_zoom(&self) -> f32 {
        (f32::from(self.ui_scale) / 100.0).clamp(0.75, 2.0)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            keybindings: BTreeMap::new(),
            file_labels: BTreeMap::new(),
            collections: Vec::new(),
            toolbar: ToolbarItems::default(),
            status_bar: StatusItems::default(),
            sidebar_sections: SidebarSections::default(),
            theme: "github-dark".into(),
            follow_system: false,
            reduced_motion: false,
            touch: false,
            accent: None,
            density: "default".into(),
            corner_style: "rounded".into(),
            flat_shadows: false,
            list_zebra: false,
            list_dividers: false,
            text_size: 100,
            list_columns: DEFAULT_LIST_COLUMNS,
            ui_scale: 100,
            show_hidden: false,
            browse_archives: true,
            gallery: false,
            thumb_cache_mb: 512,
            slideshow_secs: 4,
            scan_exclude: Vec::new(),
            scan_one_filesystem: true,
            old_files_months: 12,
            old_files_min_mb: 10,
            cleanup_reminder_days: 0,
            last_cleanup: 0,
            plugin_sandbox: true,
            plugin_memory_mb: 4096,
            plugin_grants: Default::default(),
            rules: Vec::new(),
            notify_devices: true,
            remote_profiles: Vec::new(),
            discover_servers: true,
            remote_timeout_secs: 20,
            show_preview: true,
            sort_key: SortKey::Name,
            sort_dir: SortDir::Asc,
            view: ViewMode::List,
            folder_views: BTreeMap::new(),
            folder_view_inherit: BTreeSet::new(),
            favorites: Vec::new(),
            pinned_places: Vec::new(),
            places_order: Vec::new(),
            enabled_plugins: Vec::new(),
            copy: CopySettings::default(),
            updates: UpdateSettings::default(),
            window_pos: None,
            window_size: None,
            window_maximized: false,
            sidebar_open: true,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            preview_width: DEFAULT_PREVIEW_WIDTH,
            map_mode: "treemap".into(),
            open_tabs: Vec::new(),
            active_tab: 0,
            split_open: false,
            split_ratio: default_split_ratio(),
            focused_right: false,
            other_tabs: Vec::new(),
            other_active: 0,
        }
    }
}

impl Settings {
    pub fn view_for(&self, dir: &Path) -> ViewMode {
        let key = |p: &Path| p.to_string_lossy().into_owned();
        let own = self.folder_views.get(&key(dir)).copied();
        // The nearest ancestor that applies its view to its subfolders.
        let inherited = || {
            dir.ancestors().skip(1).find_map(|a| {
                let k = key(a);
                self.folder_view_inherit
                    .contains(&k)
                    .then(|| self.folder_views.get(&k).copied())
                    .flatten()
            })
        };
        let view = own.or_else(inherited).unwrap_or(self.view);
        // The map is opened on purpose, in its own tab; folders open as lists.
        if view == ViewMode::Map { ViewMode::List } else { view }
    }

    /// Makes `dir`'s current view apply to all its subfolders without a view of their own.
    pub fn apply_view_to_subfolders(&mut self, dir: &Path, view: ViewMode) {
        let key = dir.to_string_lossy().into_owned();
        self.folder_views.insert(key.clone(), view);
        self.folder_view_inherit.insert(key);
    }

    /// Widths of the list's Size and Modified columns, held to their limits.
    pub fn list_widths(&self) -> [f32; 2] {
        let [size, modified] = self.list_columns;
        [
            f32::from(size).clamp(MIN_COLUMN, MAX_COLUMN),
            f32::from(modified).clamp(MIN_COLUMN, MAX_COLUMN),
        ]
    }

    /// Sidebar width clamped to sensible bounds.
    pub fn sidebar_width_f32(&self) -> f32 {
        f32::from(self.sidebar_width).clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH)
    }

    /// Preview panel width clamped to sensible bounds.
    pub fn preview_width_f32(&self) -> f32 {
        f32::from(self.preview_width).clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH)
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        self.favorites.iter().any(|p| p == path)
    }

    pub fn toggle_favorite(&mut self, path: &Path) {
        if let Some(i) = self.favorites.iter().position(|p| p == path) {
            self.favorites.remove(i);
        } else {
            self.favorites.push(path.to_path_buf());
        }
    }

    pub fn is_pinned_place(&self, path: &Path) -> bool {
        self.pinned_places.iter().any(|p| p == path)
    }

    pub fn toggle_pinned_place(&mut self, path: &Path) {
        if let Some(i) = self.pinned_places.iter().position(|p| p == path) {
            self.pinned_places.remove(i);
            self.places_order.retain(|p| p != path);
        } else {
            self.pinned_places.push(path.to_path_buf());
            if !self.places_order.is_empty() && !self.places_order.iter().any(|p| p == path) {
                self.places_order.push(path.to_path_buf());
            }
        }
    }

    /// Returns the unified sidebar Places order (built-in XDG places + user-pinned
    /// folders), respecting `self.places_order` and appending any new entries at the end.
    pub fn ordered_place_paths(&self, default_places: &[PathBuf]) -> Vec<PathBuf> {
        let mut visible: Vec<PathBuf> = Vec::with_capacity(default_places.len() + self.pinned_places.len());
        for p in default_places.iter().chain(self.pinned_places.iter()) {
            if !visible.iter().any(|v| v == p) {
                visible.push(p.clone());
            }
        }
        let mut out: Vec<PathBuf> = Vec::with_capacity(visible.len());
        for p in &self.places_order {
            if visible.iter().any(|v| v == p) && !out.iter().any(|o| o == p) {
                out.push(p.clone());
            }
        }
        for p in visible {
            if !out.iter().any(|o| o == &p) {
                out.push(p);
            }
        }
        out
    }

    pub fn shift_place(&mut self, default_places: &[PathBuf], path: &Path, delta: isize) -> bool {
        self.places_order = self.ordered_place_paths(default_places);
        shift_path(&mut self.places_order, path, delta)
    }

    pub fn reorder_place(&mut self, default_places: &[PathBuf], path: &Path, target: &Path, after: bool) -> bool {
        self.places_order = self.ordered_place_paths(default_places);
        reorder_path(&mut self.places_order, path, target, after)
    }

    pub fn shift_pinned_place(&mut self, path: &Path, delta: isize) -> bool {
        shift_path(&mut self.pinned_places, path, delta)
    }

    pub fn reorder_pinned_place(&mut self, path: &Path, target: &Path, after: bool) -> bool {
        reorder_path(&mut self.pinned_places, path, target, after)
    }

    pub fn shift_favorite(&mut self, path: &Path, delta: isize) -> bool {
        shift_path(&mut self.favorites, path, delta)
    }

    pub fn reorder_favorite(&mut self, path: &Path, target: &Path, after: bool) -> bool {
        reorder_path(&mut self.favorites, path, target, after)
    }
}

fn shift_path(list: &mut Vec<PathBuf>, path: &Path, delta: isize) -> bool {
    let Some(idx) = list.iter().position(|p| p == path) else {
        return false;
    };
    let max = list.len().saturating_sub(1);
    let new_idx = idx.saturating_add_signed(delta).min(max);
    if new_idx == idx {
        return false;
    }
    let item = list.remove(idx);
    list.insert(new_idx, item);
    true
}

fn reorder_path(list: &mut Vec<PathBuf>, path: &Path, target: &Path, after: bool) -> bool {
    if path == target {
        return false;
    }
    let Some(from) = list.iter().position(|p| p == path) else {
        return false;
    };
    let item = list.remove(from);
    let Some(to) = list.iter().position(|p| p == target) else {
        list.insert(from, item);
        return false;
    };
    let insert_at = if after { to + 1 } else { to }.min(list.len());
    list.insert(insert_at, item);
    insert_at != from
}

pub fn config_dir() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join(APP))
}

pub fn data_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join(APP))
}

pub fn settings_path() -> Option<PathBuf> {
    Some(config_dir()?.join("settings.toml"))
}

const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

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

/// Writes through a private temporary file and an atomic rename.
pub fn save_to(settings: &Settings, path: &Path) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let text = toml::to_string_pretty(settings).map_err(io::Error::other)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    io::Write::write_all(&mut tmp, text.as_bytes())?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub fn save(settings: &Settings) -> io::Result<()> {
    match settings_path() {
        Some(path) => save_to(settings, &path),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_fallbacks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg/settings.toml");
        assert_eq!(load_from(&path), Settings::default());
        let mut s = Settings {
            theme: "dracula".into(),
            show_hidden: true,
            ..Settings::default()
        };
        s.folder_views.insert("/tmp".into(), ViewMode::Grid);
        s.toggle_favorite(Path::new("/home"));
        s.copy.conflict = ConflictPolicy::Rename;
        s.updates.auto = false;
        s.updates.manifest_url = "https://example.test/latest.json".into();
        save_to(&s, &path).unwrap();
        let back = load_from(&path);
        assert_eq!(back, s);
        assert_eq!(back.view_for(Path::new("/tmp")), ViewMode::Grid);
        assert!(back.is_favorite(Path::new("/home")));
        fs::write(&path, "theme = 3\n[[[broken").unwrap();
        assert_eq!(load_from(&path), Settings::default());
        fs::write(&path, "show_hidden = true\n").unwrap();
        assert!(load_from(&path).show_hidden);
    }

    #[test]
    fn text_size_and_scale_default_to_100_and_stay_in_range() {
        let defaults = Settings::default();
        assert_eq!((defaults.text_size, defaults.ui_scale), (100, 100));
        assert_eq!((defaults.text_scale(), defaults.ui_zoom()), (1.0, 1.0));
        let wild = Settings {
            text_size: 400,
            ui_scale: 10,
            ..Settings::default()
        };
        assert_eq!(wild.text_scale(), 1.5);
        assert_eq!(wild.ui_zoom(), 0.75);
        for size in TEXT_SIZES {
            let s = Settings {
                text_size: size,
                ..Settings::default()
            };
            assert_eq!(s.text_scale(), f32::from(size) / 100.0);
        }
        // A settings file written before these options existed keeps the defaults.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        fs::write(&path, "theme = \"dracula\"\n").unwrap();
        let old = load_from(&path);
        assert_eq!((old.text_size, old.ui_scale), (100, 100));
        let saved = Settings {
            text_size: 125,
            ui_scale: 150,
            ..Settings::default()
        };
        save_to(&saved, &path).unwrap();
        assert_eq!(load_from(&path), saved);
    }

    #[test]
    fn session_fields_round_trip_and_clamp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let saved = Settings {
            window_pos: Some([120, -40]),
            window_size: Some([1440, 900]),
            window_maximized: true,
            sidebar_open: false,
            sidebar_width: 40,
            preview_width: 900,
            map_mode: "rings".into(),
            open_tabs: vec![
                SavedTab {
                    location: PathBuf::from("/tmp"),
                    view: ViewMode::Grid,
                    pinned: false,
                },
                SavedTab {
                    location: PathBuf::from("/var"),
                    view: ViewMode::Map,
                    pinned: false,
                },
            ],
            active_tab: 1,
            ..Settings::default()
        };
        assert_eq!(saved.sidebar_width_f32(), MIN_PANEL_WIDTH);
        assert_eq!(saved.preview_width_f32(), MAX_PANEL_WIDTH);
        save_to(&saved, &path).unwrap();
        assert_eq!(load_from(&path), saved);
    }

    #[test]
    fn pinned_places_toggle_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let mut settings = Settings::default();
        let folder = PathBuf::from("/tmp/projects");
        assert!(!settings.is_pinned_place(&folder));
        settings.toggle_pinned_place(&folder);
        assert!(settings.is_pinned_place(&folder));
        save_to(&settings, &path).unwrap();
        let loaded = load_from(&path);
        assert!(loaded.is_pinned_place(&folder));
        settings.toggle_pinned_place(&folder);
        assert!(!settings.is_pinned_place(&folder));
    }

    #[test]
    fn shift_and_reorder_pinned_places_and_favorites() {
        let mut settings = Settings::default();
        let a = PathBuf::from("/tmp/a");
        let b = PathBuf::from("/tmp/b");
        let c = PathBuf::from("/tmp/c");
        settings.pinned_places = vec![a.clone(), b.clone(), c.clone()];
        settings.favorites = vec![a.clone(), b.clone(), c.clone()];

        assert!(!settings.shift_pinned_place(&a, -1));
        assert!(settings.shift_pinned_place(&a, 1));
        assert_eq!(settings.pinned_places, vec![b.clone(), a.clone(), c.clone()]);

        assert!(settings.reorder_pinned_place(&c, &b, false));
        assert_eq!(settings.pinned_places, vec![c.clone(), b.clone(), a.clone()]);

        assert!(settings.reorder_pinned_place(&c, &a, true));
        assert_eq!(settings.pinned_places, vec![b.clone(), a.clone(), c.clone()]);

        assert!(settings.shift_favorite(&c, -2));
        assert_eq!(settings.favorites, vec![c.clone(), a.clone(), b.clone()]);

        assert!(settings.reorder_favorite(&c, &b, true));
        assert_eq!(settings.favorites, vec![a, b, c]);
    }

    #[test]
    fn unified_places_order_mixes_defaults_and_pinned_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let docs = PathBuf::from("/home/u/Documents");
        let dl = PathBuf::from("/home/u/Downloads");
        let desk = PathBuf::from("/home/u/Desktop");
        let defaults = vec![docs.clone(), dl.clone(), desk.clone()];

        let proj = PathBuf::from("/home/u/projects");
        let mut settings = Settings {
            pinned_places: vec![proj.clone()],
            ..Settings::default()
        };
        assert_eq!(
            settings.ordered_place_paths(&defaults),
            vec![docs.clone(), dl.clone(), desk.clone(), proj.clone()]
        );

        // Move pinned folder before Documents (top of the list) and move Desktop before Downloads.
        assert!(settings.reorder_place(&defaults, &proj, &docs, false));
        assert!(settings.shift_place(&defaults, &desk, -1));
        assert_eq!(
            settings.ordered_place_paths(&defaults),
            vec![proj.clone(), docs.clone(), desk.clone(), dl.clone()]
        );

        save_to(&settings, &path).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded.ordered_place_paths(&defaults), vec![proj, docs, desk, dl]);
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn old_settings_files_get_default_layout() {
        let s: Settings = toml::from_str("theme = \"dracula\"\n").unwrap();
        assert!(s.toolbar.navigation && !s.toolbar.terminal);
        assert!(s.status_bar.free_space && s.sidebar_sections.devices);
        let s: Settings = toml::from_str("[toolbar]\nfilter = false\n").unwrap();
        assert!(!s.toolbar.filter && s.toolbar.view_switcher);
    }
}

#[cfg(test)]
mod inherit_tests {
    use super::*;

    #[test]
    fn view_is_inherited_by_subfolders_until_they_choose() {
        let mut s = Settings::default();
        s.apply_view_to_subfolders(Path::new("/photos"), ViewMode::Grid);
        assert_eq!(s.view_for(Path::new("/photos/2024/trip")), ViewMode::Grid);
        assert_eq!(s.view_for(Path::new("/docs")), ViewMode::List);
        s.folder_views.insert("/photos/2024".into(), ViewMode::Columns);
        assert_eq!(s.view_for(Path::new("/photos/2024")), ViewMode::Columns);
        assert_eq!(s.view_for(Path::new("/photos/2023")), ViewMode::Grid);
    }
}
