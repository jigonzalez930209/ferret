//! `~/.config/ferret-rs/settings.toml`: loaded once, saved atomically on change.
use crate::i18n::{later, tr};
use crate::trf;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::entry::{Sort, SortDir, SortKey};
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

/// What typing letters on the file list does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Typing {
    /// Jump to the next name that starts with what was typed.
    #[default]
    Select,
    /// Start filtering the folder.
    Filter,
    /// Two-key shortcuts such as `g h`.
    Shortcuts,
    /// `h j k l`, `gg`, `G` and `/`, besides the two-key shortcuts.
    Vim,
}

/// How a folder is sorted when it has its own order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderSort {
    pub key: SortKey,
    pub dir: SortDir,
}

/// A saved stack of batch rename rules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenamePreset {
    pub name: String,
    pub rules: crate::rename::Rules,
}

/// The settings file format. Files written before it existed count as version 1.
pub const SCHEMA: u32 = 2;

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

/// Everything the toolbar can hold, in the default order: id and name. What comes after
/// the path is drawn on its right.
pub const TOOLBAR: [(&str, &str); 17] = [
    ("navigation", later("Back / Forward / Up")),
    ("home", later("Home")),
    ("refresh", later("Refresh")),
    ("new", later("New")),
    ("path", later("Path")),
    ("filter", later("Filter")),
    ("view_switcher", later("View switcher")),
    ("plugins", later("Plugin buttons")),
    ("undo", later("Undo")),
    ("hidden", later("Show hidden files")),
    ("split", later("Split into two folders")),
    ("new_folder", later("New folder")),
    ("terminal", later("Terminal")),
    ("previewer", later("Previewer")),
    ("separator", later("Separator")),
    ("separator_2", later("Second separator")),
    ("spacer", later("Flexible space")),
];

/// An arrangement of the window that can be called back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    pub name: String,
    pub sidebar: bool,
    pub preview: bool,
    pub split: bool,
    pub sidebar_width: u16,
    pub preview_width: u16,
}

impl Workspace {
    /// The ones Ferret comes with.
    pub fn builtin() -> [Self; 4] {
        let make = |name: &str, preview, split, preview_width| Self {
            name: name.into(),
            sidebar: true,
            preview,
            split,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            preview_width,
        };
        [
            make(tr("Single"), false, false, DEFAULT_PREVIEW_WIDTH),
            make(tr("With Previewer"), true, false, DEFAULT_PREVIEW_WIDTH),
            make(tr("Inspector"), true, false, 480),
            make(tr("Two Folders"), false, true, DEFAULT_PREVIEW_WIDTH),
        ]
    }

    pub fn of(settings: &Settings, name: &str) -> Self {
        Self {
            name: name.into(),
            sidebar: settings.sidebar_open,
            preview: settings.show_preview,
            split: settings.split_open,
            sidebar_width: settings.sidebar_width,
            preview_width: settings.preview_width,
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
    /// Folders visited most.
    pub frequent: bool,
}

/// The sidebar sections that can be folded and moved, in the default order.
pub const SECTIONS: [&str; 6] = ["pinned", "starred", "frequent", "collections", "devices", "widgets"];

impl Default for SidebarSections {
    fn default() -> Self {
        Self {
            starred: true,
            devices: true,
            frequent: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Format of this file (see [`SCHEMA`]).
    pub schema: u32,
    /// Open files and folders with one click instead of two.
    pub single_click: bool,
    pub folders_first: bool,
    /// What typing on the list does.
    pub typing: Typing,
    /// Backspace goes back in the history instead of to the parent folder.
    pub backspace_back: bool,
    /// Folders with their own order: absolute path → order.
    pub folder_sorts: BTreeMap<String, FolderSort>,
    /// Folders with their own widths of the Size and Modified columns.
    pub folder_columns: BTreeMap<String, [u16; 2]>,
    /// Remember files opened and folders visited (Recent, frequent folders).
    pub track_history: bool,
    /// Searches skip what `.gitignore` files leave out.
    pub search_gitignore: bool,
    /// The two folders of a split move and scroll together.
    pub sync_panes: bool,
    pub rename_presets: Vec<RenamePreset>,
    /// The welcome steps were finished or skipped.
    pub welcomed: bool,
    /// Version that ran last, to show what is new after an update.
    pub last_version: String,
    /// One-time hints, and the ones already shown.
    pub show_tips: bool,
    pub seen_tips: BTreeSet<String>,
    /// Settings shows every option instead of the most used ones.
    pub advanced_settings: bool,
    /// The floating "N selected" chip.
    pub selection_chip: bool,
    /// Order of the sidebar sections (see [`SECTIONS`]).
    pub section_order: Vec<String>,
    /// Sidebar sections folded by the user.
    pub collapsed_sections: BTreeSet<String>,
    /// Icon and color of pinned folders: path → (icon, `#rrggbb` or empty).
    pub place_icons: BTreeMap<String, (String, String)>,
    /// Rebound shortcuts: binding id → "Ctrl+Shift+P". Missing ids keep their default.
    pub keybindings: BTreeMap<String, String>,
    /// Color labels: absolute path → label id (see [`crate::labels`]).
    pub file_labels: BTreeMap<String, String>,
    /// Saved queries shown in the sidebar.
    pub collections: Vec<Collection>,
    pub toolbar: ToolbarItems,
    /// Order of the toolbar, by id (see [`TOOLBAR`]). Missing ids keep their place.
    pub toolbar_order: Vec<String>,
    /// Toolbar buttons that are hidden unless they are listed here.
    pub toolbar_extra: BTreeSet<String>,
    /// Saved arrangements of the window.
    pub workspaces: Vec<Workspace>,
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
    /// The same for cards, panels and dialogs; empty = like `corner_style`.
    pub card_corners: String,
    /// Custom themes shown first.
    pub favorite_themes: BTreeSet<String>,
    /// Draw no drop shadows (flat look, cheaper on low-end GPUs).
    pub flat_shadows: bool,
    /// Alternate row shading in the List view.
    pub list_zebra: bool,
    /// Thin divider lines between List rows.
    pub list_dividers: bool,
    /// Text size of the sidebar, the files and the previewer, in percent of `text_size`.
    pub sidebar_text: u16,
    pub list_text: u16,
    pub preview_text: u16,
    /// Installed font families; empty = the system's.
    pub ui_font: String,
    pub mono_font: String,
    /// File icons in one color instead of a color per type.
    pub plain_icons: bool,
    /// The plain icons filled in instead of drawn with lines.
    pub filled_icons: bool,
    /// Colors by extension for the plain icons: "pdf" → "#e5534b".
    pub icon_colors: BTreeMap<String, String>,
    /// Use the accent color of the desktop.
    pub system_accent: bool,
    /// Light and dark by the time of day.
    pub theme_schedule: bool,
    /// When light and dark start, "07:00".
    pub light_from: String,
    pub dark_from: String,
    /// Size of all text, in percent of the default (one of [`TEXT_SIZES`]).
    pub text_size: u16,
    /// Language of the interface (`en`, `es`); empty for the one of the system.
    pub language: String,
    /// Widths of the list's Size and Modified columns, in points (the name column
    /// takes the rest).
    pub list_columns: [u16; 2],
    /// Size of the whole interface (text, icons, spacing), in percent (one of
    /// [`UI_SCALES`]).
    pub ui_scale: u16,
    pub show_hidden: bool,
    /// What the user hid in Ferret. The files are not touched.
    pub hidden_items: BTreeSet<PathBuf>,
    /// A double click on sound, video or a picture opens it in Ferret.
    pub open_media_here: bool,
    /// Offer Clean Up: duplicates, caches, empty folders. The trash is always there.
    pub cleanup_tools: bool,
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
    /// Of the player in the previewer, 0 to 100.
    pub volume: u8,
    /// Folders whose names are kept for instant search.
    pub indexed_folders: Vec<PathBuf>,
    /// Names not kept in that index.
    pub index_exclude: Vec<String>,
    /// The most names to keep, in thousands.
    pub index_limit_k: u32,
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
    /// What previews each kind when several plugins can: a plugin id, or nothing for
    /// Ferret's own preview, by extension, `/folder` or `/repository`.
    pub preview_with: BTreeMap<String, String>,
    /// Automation rules.
    pub rules: Vec<crate::rules::Rule>,
    /// A toast when a drive or phone is plugged in.
    pub notify_devices: bool,
    /// Saved server connections (no passwords).
    pub remote_profiles: Vec<crate::remote::Profile>,
    /// Look for servers on the local network (WS-Discovery, mDNS) in My PC.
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
    /// Color label id (see [`crate::labels`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// The text sizes offered, in percent. crisol scales text between 75 % and 150 %.
pub const TEXT_SIZES: [u16; 6] = [75, 90, 100, 110, 125, 150];

/// The interface scales offered, in percent.
pub const UI_SCALES: [u16; 8] = [75, 90, 100, 110, 125, 150, 175, 200];

impl Settings {
    /// The toolbar in the user's order: id, name and whether it is shown.
    pub fn toolbar_items(&self) -> Vec<(&'static str, &'static str, bool)> {
        let mut ids: Vec<(&str, &str)> = self
            .toolbar_order
            .iter()
            .filter_map(|id| TOOLBAR.iter().find(|(i, _)| i == id).copied())
            .collect();
        // A name written twice counts once.
        let mut seen = BTreeSet::new();
        ids.retain(|(id, _)| seen.insert(*id));
        for (at, item) in TOOLBAR.into_iter().enumerate() {
            if !ids.contains(&item) {
                ids.insert(at.min(ids.len()), item);
            }
        }
        ids.into_iter()
            .map(|(id, name)| (id, tr(name), self.toolbar_shows(id)))
            .collect()
    }

    /// The sidebar sections in the user's order.
    pub fn sections(&self) -> Vec<&'static str> {
        let mut all: Vec<&str> = Vec::new();
        let mine = self
            .section_order
            .iter()
            .filter_map(|id| SECTIONS.into_iter().find(|s| s == id));
        for id in mine {
            if !all.contains(&id) {
                all.push(id);
            }
        }
        for (at, id) in SECTIONS.into_iter().enumerate() {
            if !all.contains(&id) {
                all.insert(at.min(all.len()), id);
            }
        }
        all
    }

    pub fn move_section(&mut self, id: &str, delta: i32) {
        let mut all = self.sections();
        let Some(from) = all.iter().position(|s| *s == id) else {
            return;
        };
        let to = (from as i32 + delta).clamp(0, all.len() as i32 - 1) as usize;
        let id = all.remove(from);
        all.insert(to, id);
        self.section_order = all.into_iter().map(str::to_owned).collect();
    }

    fn toolbar_shows(&self, id: &str) -> bool {
        match id {
            "navigation" => self.toolbar.navigation,
            "filter" => self.toolbar.filter,
            "view_switcher" => self.toolbar.view_switcher,
            "previewer" => self.toolbar.previewer,
            "terminal" => self.toolbar.terminal,
            "new_folder" => self.toolbar.new_folder,
            "path" => true,
            "new" | "plugins" => !self.toolbar_extra.contains(&format!("-{id}")),
            _ => self.toolbar_extra.contains(id),
        }
    }

    pub fn set_toolbar_item(&mut self, id: &str, shown: bool) {
        let tb = &mut self.toolbar;
        match id {
            "navigation" => tb.navigation = shown,
            "filter" => tb.filter = shown,
            "view_switcher" => tb.view_switcher = shown,
            "previewer" => tb.previewer = shown,
            "terminal" => tb.terminal = shown,
            "new_folder" => tb.new_folder = shown,
            "path" => {}
            "new" | "plugins" if shown => {
                self.toolbar_extra.remove(&format!("-{id}"));
            }
            "new" | "plugins" => {
                self.toolbar_extra.insert(format!("-{id}"));
            }
            _ if shown => {
                self.toolbar_extra.insert(id.to_owned());
            }
            _ => {
                self.toolbar_extra.remove(id);
            }
        }
    }

    /// Puts the item at `from` where the one at `to` is.
    pub fn move_toolbar_item(&mut self, from: usize, to: usize) {
        let mut ids: Vec<String> = self.toolbar_items().iter().map(|i| i.0.to_owned()).collect();
        if from < ids.len() && to < ids.len() {
            let id = ids.remove(from);
            ids.insert(to, id);
            self.toolbar_order = ids;
        }
    }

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
            schema: SCHEMA,
            single_click: false,
            folders_first: true,
            typing: Typing::default(),
            backspace_back: false,
            folder_sorts: BTreeMap::new(),
            folder_columns: BTreeMap::new(),
            track_history: true,
            search_gitignore: false,
            sync_panes: false,
            rename_presets: Vec::new(),
            welcomed: false,
            last_version: String::new(),
            show_tips: true,
            seen_tips: BTreeSet::new(),
            advanced_settings: false,
            selection_chip: true,
            section_order: Vec::new(),
            collapsed_sections: BTreeSet::new(),
            place_icons: BTreeMap::new(),
            keybindings: BTreeMap::new(),
            file_labels: BTreeMap::new(),
            collections: Vec::new(),
            toolbar: ToolbarItems::default(),
            toolbar_order: Vec::new(),
            toolbar_extra: BTreeSet::new(),
            workspaces: Vec::new(),
            status_bar: StatusItems::default(),
            sidebar_sections: SidebarSections::default(),
            theme: "github-dark".into(),
            follow_system: false,
            reduced_motion: false,
            touch: false,
            accent: None,
            density: "default".into(),
            corner_style: "rounded".into(),
            card_corners: String::new(),
            favorite_themes: BTreeSet::new(),
            flat_shadows: false,
            list_zebra: false,
            list_dividers: false,
            sidebar_text: 100,
            list_text: 100,
            preview_text: 100,
            ui_font: String::new(),
            mono_font: String::new(),
            plain_icons: false,
            filled_icons: false,
            icon_colors: BTreeMap::new(),
            system_accent: false,
            theme_schedule: false,
            light_from: "07:00".into(),
            dark_from: "20:00".into(),
            text_size: 100,
            language: String::new(),
            list_columns: DEFAULT_LIST_COLUMNS,
            ui_scale: 100,
            show_hidden: false,
            hidden_items: BTreeSet::new(),
            open_media_here: true,
            cleanup_tools: false,
            browse_archives: true,
            gallery: false,
            thumb_cache_mb: 512,
            slideshow_secs: 4,
            scan_exclude: Vec::new(),
            scan_one_filesystem: true,
            volume: 80,
            indexed_folders: Vec::new(),
            index_exclude: vec!["node_modules".into(), "target".into(), ".git".into()],
            index_limit_k: 1000,
            old_files_months: 12,
            old_files_min_mb: 10,
            cleanup_reminder_days: 0,
            last_cleanup: 0,
            plugin_sandbox: true,
            plugin_memory_mb: 4096,
            plugin_grants: Default::default(),
            preview_with: BTreeMap::new(),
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
    /// The order of `dir`: its own, or the one used everywhere.
    pub fn sort_for(&self, dir: Option<&Path>) -> Sort {
        let own = dir.and_then(|d| self.folder_sorts.get(&*d.to_string_lossy()));
        Sort {
            key: own.map_or(self.sort_key, |o| o.key),
            dir: own.map_or(self.sort_dir, |o| o.dir),
            folders_first: self.folders_first,
        }
    }

    /// The folder remembers something of its own: view, order or column widths.
    pub fn has_profile(&self, dir: &Path) -> bool {
        let key = dir.to_string_lossy();
        self.folder_views.contains_key(&*key)
            || self.folder_sorts.contains_key(&*key)
            || self.folder_columns.contains_key(&*key)
    }

    pub fn forget_folder(&mut self, dir: &Path) {
        let key = dir.to_string_lossy();
        self.folder_views.remove(&*key);
        self.folder_view_inherit.remove(&*key);
        self.folder_sorts.remove(&*key);
        self.folder_columns.remove(&*key);
    }

    /// The parts that make sense on another computer: no paths, window or session.
    pub fn portable(&self) -> Self {
        let blank = Self::default();
        Self {
            file_labels: blank.file_labels,
            hidden_items: blank.hidden_items,
            folder_views: blank.folder_views,
            folder_view_inherit: blank.folder_view_inherit,
            folder_sorts: blank.folder_sorts,
            folder_columns: blank.folder_columns,
            place_icons: blank.place_icons,
            favorites: blank.favorites,
            pinned_places: blank.pinned_places,
            places_order: blank.places_order,
            plugin_grants: blank.plugin_grants,
            enabled_plugins: blank.enabled_plugins,
            remote_profiles: blank.remote_profiles,
            rules: blank.rules,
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
            other_tabs: blank.other_tabs,
            other_active: blank.other_active,
            collections: self.collections.iter().filter(|c| c.root.is_none()).cloned().collect(),
            ..self.clone()
        }
    }

    /// Takes everything portable from `from` and keeps this computer's own state.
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
            folder_view_inherit: mine.folder_view_inherit,
            folder_sorts: mine.folder_sorts,
            folder_columns: mine.folder_columns,
            place_icons: mine.place_icons,
            favorites: mine.favorites,
            pinned_places: mine.pinned_places,
            places_order: mine.places_order,
            plugin_grants: mine.plugin_grants,
            enabled_plugins: mine.enabled_plugins,
            remote_profiles: mine.remote_profiles,
            rules: mine.rules,
            indexed_folders: mine.indexed_folders,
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
            other_tabs: mine.other_tabs,
            other_active: mine.other_active,
            collections,
            ..from
        };
    }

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
                    color: None,
                },
                SavedTab {
                    location: PathBuf::from("/var"),
                    view: ViewMode::Map,
                    pinned: false,
                    color: None,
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
mod profile_tests {
    use super::*;

    #[test]
    fn options_go_back_to_their_default() {
        let mut s = Settings::default();
        s.density = "compact".into();
        s.accent = Some("#ff0000".into());
        s.show_hidden = !s.show_hidden;
        let keys = ["density", "accent", "theme"];
        assert_eq!(s.changed(&keys), ["density", "accent"]);
        let back = s.with_defaults(&keys);
        assert!(back.changed(&keys).is_empty());
        assert_eq!(back.show_hidden, s.show_hidden, "the rest stays");
    }

    #[test]
    fn toolbar_order_survives_unknown_and_missing_items() {
        let mut s = Settings::default();
        assert_eq!(s.toolbar_items().len(), TOOLBAR.len());
        s.move_toolbar_item(0, 4);
        assert_eq!(s.toolbar_items()[4].0, "navigation");
        s.toolbar_order = vec!["gone".into(), "previewer".into(), "previewer".into()];
        let ids: Vec<_> = s.toolbar_items().iter().map(|i| i.0).collect();
        assert_eq!(ids.len(), TOOLBAR.len(), "{ids:?}");
        for (id, _) in TOOLBAR {
            s.set_toolbar_item(id, true);
            assert!(s.toolbar_items().iter().any(|i| i.0 == id && i.2));
            s.set_toolbar_item(id, false);
            assert_eq!(s.toolbar_items().iter().any(|i| i.0 == id && i.2), id == "path");
        }
    }

    #[test]
    fn sidebar_sections_move() {
        let mut s = Settings::default();
        s.move_section("devices", -9);
        assert_eq!(s.sections()[0], "devices");
        s.section_order = vec!["x".into(), "starred".into(), "starred".into()];
        assert_eq!(s.sections().len(), SECTIONS.len());
    }

    #[test]
    fn old_files_migrate_and_broken_ones_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        fs::write(&path, "theme = \"dracula\"\n[folder_views]\n\"/pics\" = \"grid\"\n").unwrap();
        let (s, problem) = load_checked(&path);
        assert_eq!(problem, None);
        assert_eq!((s.theme.as_str(), s.schema, s.welcomed), ("dracula", SCHEMA, true));
        assert_eq!(
            s.view_for(Path::new("/pics")),
            ViewMode::Grid,
            "views migrate losslessly"
        );
        assert!(dir.path().join("settings.toml.v1.bak").exists());

        fs::write(&path, "show_hidden = true\ntext_size = \"big\"\n").unwrap();
        let (s, problem) = load_checked(&path);
        assert_eq!(s, Settings::default());
        let problem = problem.unwrap();
        assert!(problem.contains("line 2") && problem.contains("text_size"), "{problem}");
        assert!(dir.path().join("settings.toml.broken").exists());
    }

    #[test]
    fn a_bundle_moves_preferences_and_not_paths() {
        let dir = tempfile::tempdir().unwrap();
        let themes = dir.path().join("themes");
        fs::create_dir(&themes).unwrap();
        fs::write(themes.join("mine.toml"), "name = \"Mine\"").unwrap();
        let mut s = Settings {
            text_size: 125,
            favorites: vec!["/secret".into()],
            ..Settings::default()
        };
        s.folder_views.insert("/secret".into(), ViewMode::Grid);
        let file = dir.path().join("ferret-settings.toml");
        Bundle::collect(&s, Some(&themes)).save(&file).unwrap();
        assert!(!fs::read_to_string(&file).unwrap().contains("secret"));
        let bundle = Bundle::load(&file).unwrap();
        assert_eq!(bundle.themes["mine"], "name = \"Mine\"");
        let mut other = Settings {
            favorites: vec!["/mine".into()],
            ..Settings::default()
        };
        other.import(bundle.settings);
        assert_eq!(other.text_size, 125);
        assert_eq!(other.favorites, [PathBuf::from("/mine")]);
        fs::write(&file, "name = \"x\"").unwrap();
        assert!(Bundle::load(&file).is_err());
        fs::write(&file, "ferret_profile = 1\n[themes]\n\"../x\" = \"\"").unwrap();
        assert!(Bundle::load(&file).is_err());
    }

    #[test]
    fn folder_order_and_forget() {
        let mut s = Settings::default();
        let dir = Path::new("/downloads");
        s.folder_sorts.insert(
            "/downloads".into(),
            FolderSort {
                key: SortKey::Modified,
                dir: SortDir::Desc,
            },
        );
        assert_eq!(s.sort_for(Some(dir)).key, SortKey::Modified);
        assert_eq!(s.sort_for(None).key, SortKey::Name);
        assert!(s.has_profile(dir));
        s.forget_folder(dir);
        assert!(!s.has_profile(dir));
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
