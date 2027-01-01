//! `~/.config/ferret-rs/settings.toml`: loaded once, saved atomically on change.
mod io;
mod layout;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::entry::{SortDir, SortKey};
use crate::i18n::{later, tr};
use crate::props::HashAlgo;

pub(crate) use self::io::describe_error;
pub use self::io::{
    Bundle, PORTABLE, cache_dir, config_dir, data_dir, load, load_checked, load_from, portable_dir, save, save_to,
    settings_path, write_atomic,
};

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
    /// The pictures and videos by the date they were taken.
    Photos,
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
    /// Small files copied at once (0 = what suits each drive).
    pub at_once: u32,
    pub turns: Turns,
}

/// Whether the copies that use the same drive go one after another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Turns {
    /// On the drives where two at once are slower than one: those that spin, and USB.
    #[default]
    Auto,
    Always,
    Never,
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
            at_once: 0,
            turns: Turns::Auto,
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

/// A catalog of plugins that is not the one of Ferret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginCatalog {
    pub name: String,
    pub url: String,
    /// What it must be signed with (Ed25519, 64 hexadecimal digits).
    pub key: String,
}

/// A column of a plugin in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraColumn {
    pub id: crate::columns::ColumnId,
    pub width: u16,
}

impl ExtraColumn {
    pub const WIDTH: u16 = 110;

    pub fn new(id: crate::columns::ColumnId) -> Self {
        Self { id, width: Self::WIDTH }
    }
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

/// The family of the color icons of files and folders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconSet {
    #[default]
    Material,
    /// Of light, over dark glass.
    Neon,
    /// Cardboard folders and sheets of paper.
    Classic,
    /// Those of the system itself.
    System,
}

/// Where a new tab opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewTab {
    /// The folder in front, again.
    #[default]
    Same,
    Home,
    MyPc,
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

/// How the folders of a split are laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaneLayout {
    /// Side by side; three and four, in two columns.
    #[default]
    Auto,
    Columns,
    Rows,
}

/// The tabs of a third or fourth folder of a split, and its place in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaneTabs {
    pub slot: usize,
    pub active: usize,
    pub tabs: Vec<SavedTab>,
}

/// The open tabs, saved with a name to come back to them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabGroup {
    pub name: String,
    pub active: usize,
    /// With two folders side by side.
    pub split: bool,
    pub other_active: usize,
    pub tabs: Vec<SavedTab>,
    pub other_tabs: Vec<SavedTab>,
    pub slots: [usize; 2],
    pub more_panes: Vec<PaneTabs>,
    pub pane_layout: PaneLayout,
}

impl TabGroup {
    /// The tabs of the session.
    pub fn of(settings: &Settings, name: &str) -> Self {
        Self {
            name: name.into(),
            active: settings.active_tab,
            split: settings.split_open,
            other_active: settings.other_active,
            tabs: settings.open_tabs.clone(),
            other_tabs: if settings.split_open {
                settings.other_tabs.clone()
            } else {
                Vec::new()
            },
            slots: settings.pane_slots,
            more_panes: if settings.split_open {
                settings.more_panes.clone()
            } else {
                Vec::new()
            },
            pane_layout: settings.pane_layout,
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
    /// The folders, one inside another.
    pub tree: bool,
    /// The saved servers, connected or not.
    pub servers: bool,
}

/// The sidebar sections that can be folded and moved, in the default order.
pub const SECTIONS: [&str; 8] = [
    "pinned",
    "starred",
    "frequent",
    "collections",
    "tree",
    "devices",
    "servers",
    "widgets",
];

impl Default for SidebarSections {
    fn default() -> Self {
        Self {
            starred: true,
            devices: true,
            frequent: false,
            tree: false,
            servers: true,
        }
    }
}

/// The menu of the files, as its user wants it: names of its entries.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MenuLayout {
    /// All of them, with `-` for a line; empty for the order it comes with.
    pub order: Vec<String>,
    /// Those under "More…".
    pub more: BTreeSet<String>,
    pub hidden: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Format of this file (see [`SCHEMA`]).
    pub schema: u32,
    /// Open files and folders with one click instead of two.
    /// An arrow opens each folder inside the list.
    pub unfold_folders: bool,
    /// The tabs are in the sidebar.
    pub vertical_tabs: bool,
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
    /// Buttons of plugins switched on or off (`plugin/action`); see
    /// [`Settings::plugin_button_shown`].
    pub plugin_buttons: BTreeMap<String, bool>,
    /// Saved arrangements of the window.
    pub workspaces: Vec<Workspace>,
    /// Tabs saved with a name.
    pub tab_groups: Vec<TabGroup>,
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
    pub icon_set: IconSet,
    /// How solid the window is, in percent.
    pub window_opacity: u8,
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
    /// The columns of the plugins that the list shows, in their order.
    pub extra_columns: Vec<ExtraColumn>,
    /// Size of the whole interface (text, icons, spacing), in percent (one of
    /// [`UI_SCALES`]).
    pub ui_scale: u16,
    pub show_hidden: bool,
    /// Only what is used every day is in sight; the rest is in the menus.
    pub simple_interface: bool,
    /// What the user hid in Ferret. The files are not touched.
    pub hidden_items: BTreeSet<PathBuf>,
    /// A double click on sound, video or a picture opens it in Ferret.
    pub open_media_here: bool,
    /// Two fingers to one side on a touchpad go back and forward.
    pub swipe_back: bool,
    /// Program of the terminal that opens; empty for the first one found.
    pub terminal: String,
    /// Height of the terminal inside Ferret.
    pub terminal_height: u16,
    /// Its shell is taken to the folder in front.
    pub terminal_follow: bool,
    pub terminal_font: u8,
    /// Offer Clean Up: duplicates, caches, empty folders. The trash is always there.
    pub cleanup_tools: bool,
    /// On Windows, the right-click menu also has what other programs add to it.
    pub other_programs_menu: bool,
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
    /// Folder sizes and the disk usage map leave the same out.
    pub scan_exclude_sizes: bool,
    /// Usage reports stay on the drive they start on.
    pub scan_one_filesystem: bool,
    /// Of the player in the previewer, 0 to 100.
    pub volume: u8,
    /// Folders whose names are kept for instant search.
    pub indexed_folders: Vec<PathBuf>,
    /// Names not kept in that index.
    pub index_exclude: Vec<String>,
    /// The most names to keep, in thousands.
    pub index_limit_k: u32,
    /// Keep also what is inside the files of those folders.
    pub index_contents: bool,
    /// The system tells what changes in them.
    pub index_live: bool,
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
    /// The same for one plugin, by its id (0: no limit).
    pub plugin_memory: BTreeMap<String, u64>,
    /// Permissions answered per plugin id (present = the user was asked).
    pub plugin_grants: BTreeMap<String, Vec<String>>,
    /// The permissions there were in each of those answers: one that an update adds is asked.
    pub plugin_asked: BTreeMap<String, Vec<String>>,
    /// What plugins do in the background from the beginning, as `plugin/listener`.
    pub plugin_listeners: Vec<String>,
    /// Catalogs of others, besides the official one.
    pub plugin_catalogs: Vec<PluginCatalog>,
    /// The catalog that a plugin came from, by its address, when it is not the official one.
    pub plugin_sources: BTreeMap<String, String>,
    /// What previews each kind when several plugins can: a plugin id, or nothing for
    /// Ferret's own preview, by extension, `/folder` or `/repository`.
    pub preview_with: BTreeMap<String, String>,
    /// Automation rules.
    pub rules: Vec<crate::rules::Rule>,
    /// A toast when a drive or phone is plugged in.
    pub notify_devices: bool,
    /// Saved server connections (no passwords).
    pub remote_profiles: Vec<crate::remote::Profile>,
    /// Folders that are kept the same.
    pub sync_pairs: Vec<crate::pairs::Pair>,
    /// Look for servers on the local network (WS-Discovery, mDNS) in My PC.
    pub discover_servers: bool,
    /// Seconds to wait for a server before giving up.
    pub remote_timeout_secs: u32,
    pub show_preview: bool,
    pub sort_key: SortKey,
    pub sort_dir: SortDir,
    /// Headings between the files.
    pub group_by: crate::group::GroupBy,
    /// The headings of the photos view, and how tall its rows are.
    pub photo_period: crate::photos::Period,
    pub photo_height: u16,
    /// Shows what is in a folder while the mouse rests on it.
    pub peek_folders: bool,
    /// Shows the phones paired with KDE Connect.
    pub phones: bool,
    /// Where a new tab opens.
    pub new_tab: NewTab,
    /// Starred folders, recent files and saved tabs in My PC.
    pub home_extras: bool,
    pub view: ViewMode,
    /// Per-folder view overrides (absolute path → mode).
    pub folder_views: BTreeMap<String, ViewMode>,
    /// Folders grouped otherwise than the rest.
    pub folder_groups: BTreeMap<String, crate::group::GroupBy>,
    /// Folders whose view also applies to every folder below them that has no view of
    /// its own ("Apply to all subfolders").
    pub folder_view_inherit: BTreeSet<String>,
    pub favorites: Vec<PathBuf>,
    pub pinned_places: Vec<PathBuf>,
    pub places_order: Vec<PathBuf>,
    /// Files gathered in the drawer, and whether it is open.
    pub drawer: Vec<PathBuf>,
    pub drawer_open: bool,
    /// The drawer offers itself while files are dragged.
    pub drawer_on_drag: bool,
    /// Folders open below the pointer while files are dragged, after these milliseconds. 0 never.
    pub spring_ms: u16,
    /// Entries of the file menus that go first, by the name of their command.
    pub menu_pins: Vec<String>,
    pub menu_layout: MenuLayout,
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
    pub pane_layout: PaneLayout,
    /// The places of the folder in front and of the other one, with three or four.
    pub pane_slots: [usize; 2],
    /// Share of the height of the upper folders, in percent.
    #[serde(default = "default_split_ratio")]
    pub split_ratio_down: u8,
    /// The third and fourth folders of a split.
    pub more_panes: Vec<PaneTabs>,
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
// Only against a broken file: the window decides how wide a panel can really be.
pub(crate) const MIN_PANEL_WIDTH: f32 = 40.0;
pub(crate) const MAX_PANEL_WIDTH: f32 = 8000.0;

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

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            unfold_folders: true,
            vertical_tabs: false,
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
            plugin_buttons: BTreeMap::new(),
            workspaces: Vec::new(),
            tab_groups: Vec::new(),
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
            icon_set: IconSet::Material,
            window_opacity: 100,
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
            extra_columns: Vec::new(),
            ui_scale: 100,
            show_hidden: false,
            simple_interface: false,
            hidden_items: BTreeSet::new(),
            open_media_here: true,
            swipe_back: true,
            terminal: String::new(),
            terminal_height: 240,
            terminal_follow: true,
            terminal_font: 13,
            cleanup_tools: false,
            other_programs_menu: true,
            browse_archives: true,
            gallery: false,
            thumb_cache_mb: 512,
            slideshow_secs: 4,
            scan_exclude: Vec::new(),
            scan_exclude_sizes: false,
            scan_one_filesystem: true,
            volume: 80,
            indexed_folders: Vec::new(),
            index_exclude: vec!["node_modules".into(), "target".into(), ".git".into()],
            index_limit_k: 1000,
            index_contents: false,
            index_live: true,
            old_files_months: 12,
            old_files_min_mb: 10,
            cleanup_reminder_days: 0,
            last_cleanup: 0,
            plugin_sandbox: true,
            plugin_memory_mb: 4096,
            plugin_memory: BTreeMap::new(),
            plugin_grants: Default::default(),
            plugin_asked: Default::default(),
            plugin_listeners: Vec::new(),
            plugin_catalogs: Vec::new(),
            plugin_sources: BTreeMap::new(),
            preview_with: BTreeMap::new(),
            rules: Vec::new(),
            notify_devices: true,
            remote_profiles: Vec::new(),
            sync_pairs: Vec::new(),
            discover_servers: true,
            remote_timeout_secs: 20,
            show_preview: true,
            sort_key: SortKey::Name,
            sort_dir: SortDir::Asc,
            group_by: Default::default(),
            photo_period: Default::default(),
            photo_height: 170,
            peek_folders: true,
            phones: true,
            new_tab: NewTab::Same,
            home_extras: true,
            view: ViewMode::List,
            folder_views: BTreeMap::new(),
            folder_groups: BTreeMap::new(),
            folder_view_inherit: BTreeSet::new(),
            favorites: Vec::new(),
            pinned_places: Vec::new(),
            places_order: Vec::new(),
            drawer: Vec::new(),
            drawer_open: false,
            drawer_on_drag: true,
            spring_ms: 500,
            menu_pins: Vec::new(),
            menu_layout: MenuLayout::default(),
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
            pane_layout: PaneLayout::Auto,
            pane_slots: [0, 1],
            split_ratio_down: default_split_ratio(),
            more_panes: Vec::new(),
        }
    }
}
