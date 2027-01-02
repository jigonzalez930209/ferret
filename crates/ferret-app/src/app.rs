//! Application state, constructors and core tab/pane accessors.
mod appearance;
mod handle;
mod lifecycle;
pub(crate) mod navigation;
mod ops;

pub use self::appearance::step_scale;
pub use self::lifecycle::suppress_pointing_hand;
pub use self::ops::parse_clipboard_paths;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crisol::Icons;
use crisol::app::{Keymap, ThemeState};
use crisol::components::prelude::*;
use crisol::egui::{self, Color32};
use crossbeam_channel::Receiver;
use ferret_core::entry::Sort;
use ferret_core::history::History;
use ferret_core::places::{self, Place, Volume};
use ferret_core::settings::{self, Settings, ViewMode};
use ferret_core::theme_file::LoadedTheme;
use ferret_core::undo::Step;
use ferret_core::worker::{Job, Waker};
use ferret_plugins::Plugin;

use crate::commands::{self, Command};
use crate::copier::CopyUi;
use crate::details::Details;
use crate::preview::PreviewState;
use crate::tab::{Location, Tab};
use crate::thumbs::Thumbs;
use crate::{plugins, themes};

use self::navigation::watch_volumes;

/// To know when Ctrl+V was pressed and egui said nothing: it does so when the clipboard has no
/// text, as with the files of the Explorer of Windows.
#[derive(Default)]
pub(crate) struct PasteKey {
    /// The key was pressed, and it was told.
    told: bool,
    /// When the command key was last held.
    command: Option<f64>,
}

impl PasteKey {
    fn untold(&mut self, i: &egui::InputState) -> bool {
        if i.modifiers.command {
            self.command = Some(i.time);
        }
        let mut untold = false;
        for event in &i.events {
            match event {
                egui::Event::Paste(_) => self.told = true,
                egui::Event::Key {
                    key: egui::Key::V,
                    pressed,
                    modifiers,
                    ..
                } => {
                    // All of it may be between two pictures, and then the command key is no
                    // longer held in this one.
                    let held = modifiers.command || self.command.is_some_and(|t| i.time - t < 1.0);
                    untold |= !*pressed && !self.told && held;
                    self.told = *pressed;
                }
                _ => {}
            }
        }
        untold
    }
}

#[derive(Clone, Debug)]
pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    NewFolder,
    NewFile,
    NewFromTemplate,
    CopyTo,
    MoveTo,
    ExtractTo,
    ArchivePassword,
    ResizeImages,
    SaveWorkspace,
    SaveTabGroup,
    ExportSettings,
    ImportSettings,
    ExportKeys,
    ImportKeys,
}

pub struct Prompt {
    pub kind: PromptKind,
    pub text: String,
    pub error: Option<String>,
}

/// What was sent to the trash, how much it was, and when.
pub(crate) struct ToTrash {
    done: ferret_core::trash::Moved,
    bytes: u64,
    at: i64,
}

/// Result of a file operation run on a worker.
pub struct OpDone {
    pub result: Result<String, String>,
    /// Select this path after reloading.
    pub select: Option<PathBuf>,
    /// Start renaming it (new folder / file).
    pub rename: bool,
    /// How to take it back.
    pub undo: Option<Step>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    Appearance,
    Plugins,
    Shortcuts,
    Copy,
    Behavior,
    General,
}

/// The folder pane that is not in front: its own tabs, history and selection.
pub struct SidePane {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub closed_tabs: Vec<(Location, ViewMode)>,
    /// Its place in the split, from 0.
    pub slot: usize,
    /// Whether a third or fourth pane shows its previewer when it is in front.
    pub show_preview: bool,
}

impl SidePane {
    pub(crate) fn new(location: Location, view: ViewMode) -> Self {
        Self {
            tabs: vec![Tab::new(location, view)],
            active: 0,
            closed_tabs: Vec::new(),
            slot: 1,
            show_preview: false,
        }
    }

    pub(crate) fn tab(&self) -> &Tab {
        let i = self.active.min(self.tabs.len().saturating_sub(1));
        &self.tabs[i]
    }

    pub(crate) fn dir(&self) -> Option<PathBuf> {
        self.tab().location.dir().map(Path::to_path_buf)
    }

    pub(super) fn reload(&mut self, settings: &Settings, history: &History, waker: &Waker) {
        for tab in &mut self.tabs {
            reload_tab(tab, settings, history, waker);
        }
    }
}

pub struct App {
    pub icons: Icons,
    pub theme: ThemeState,
    /// The window was made to let the desktop be seen, and whether it could be.
    pub see_through: bool,
    pub can_see_through: bool,
    pub settings: Settings,
    pub waker: Waker,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub sidebar: bool,
    global_keys: Keymap<Command>,
    list_keys: Keymap<Command>,
    pub user_places: Vec<Place>,
    pub volumes: Vec<Volume>,
    volumes_job: Option<Job<Vec<Volume>>>,
    volume_changes: Receiver<Vec<Volume>>,
    pub selected_device: Option<PathBuf>,
    pub clipboard: Option<Clip>,
    /// The files go also to the clipboard of the system. Not in tests: it is the one of the user.
    pub system_clipboard: bool,
    /// The files of `clipboard` are on the one of the system, copied here or in another program.
    pub(crate) clip_in_system: bool,
    pub(crate) paste_key: PasteKey,
    /// Open the item menu for this path (Menu key or Shift+F10).
    pub context_target: Option<PathBuf>,
    pub preview: PreviewState,
    /// Preview of the pane that does not have the keyboard, while the view is split.
    pub(crate) other_preview: PreviewState,
    /// Whether that other pane shows its own preview column.
    pub other_show_preview: bool,
    pub thumbs: Thumbs,
    pub details: Option<Details>,
    pub copies: Vec<CopyUi>,
    pub prompt: Option<Prompt>,
    /// The prompt on screen, whose text was already selected.
    pub(crate) prompt_shown: Option<PromptKind>,
    pub batch_rename: Option<crate::batch_rename::BatchRename>,
    /// Finished operations that can be taken back (`Ctrl+Z`), kept across restarts.
    pub journal: ferret_core::undo::Journal,
    pub(crate) undo_job: Option<Job<crate::undo_ui::Undone>>,
    pub undo_history_open: bool,
    /// Files opened and folders visited.
    pub history: History,
    /// Letters typed on the list and when the last one came (jump to a name, `g h`).
    pub(crate) typed: (String, f64),
    /// Differences painted on both panes after comparing them.
    pub compared: Option<crate::panes::Compared>,
    pub sync: Option<crate::panes::SyncDialog>,
    /// The pane being drawn is the one without the keyboard.
    pub(crate) drawing_other: bool,
    /// Scroll offset of the focused list, followed by the other one when synchronized.
    pub(crate) sync_scroll: f32,
    /// A shared copy of `settings.file_labels` that tabs filter with; rebuilt on change.
    pub labels_arc: Arc<std::collections::BTreeMap<String, String>>,
    pub confirm_delete: Option<Vec<PathBuf>>,
    /// The one of the name that is being asked.
    pub(crate) template: Option<PathBuf>,
    pub(crate) dropped: Option<crate::links_ui::Dropped>,
    pub(crate) swiping: crate::swipe::Swipe,
    /// What the operations that failed for want of permission were doing.
    pub(crate) refused: std::sync::Arc<std::sync::Mutex<Vec<ferret_core::admin::Task>>>,
    pub settings_open: bool,
    pub settings_page: SettingsPage,
    pub custom_themes: Vec<LoadedTheme>,
    /// The theme being edited in Settings → Themes, applied live until saved.
    pub theme_draft: Option<crate::theme_editor::Draft>,
    pub theme_errors: Vec<String>,
    theme_changes: Receiver<()>,
    pub plugins: Vec<Plugin>,
    pub plugin_errors: Vec<String>,
    pub plugin_jobs: Vec<Job<plugins::PluginDone>>,
    /// Those of the user, while they run.
    pub plugin_working: Vec<crate::plugin_v3::Working>,
    pub(crate) extras: crate::plugin_v5::Extras,
    /// The plugins that read texts for the search.
    pub(crate) text_readers: Vec<Plugin>,
    pub(crate) convert_menu: Option<crate::plugin_v5::ConvertMenu>,
    /// What plugins answered, the last one in front.
    pub plugin_windows: Vec<crate::plugin_v3::PluginWindow>,
    /// The box that is being drawn to select files.
    pub marquee: Option<crate::views::Marquee>,
    pub marquee_scroll: Option<f32>,
    /// A plugin action waiting for the user to answer its permission request.
    pub plugin_consent: Option<crate::plugin_v3::Pending>,
    /// One waiting for a text or for a "yes".
    pub plugin_ask: Option<(crate::plugin_v3::Pending, String)>,
    /// The form of an action that is being filled in.
    pub plugin_form: Option<crate::plugin_form::PluginForm>,
    /// Tables of plugins being saved to a file.
    pub grid_exports: Vec<Job<Result<Option<PathBuf>, String>>>,
    /// What plugins do in the background.
    pub listeners: crate::listeners::Listeners,
    pub marks: crate::plugin_v3::Marks,
    /// Grows with each change: an answer from before is not shown over a newer one.
    pub(crate) plugin_turn: u64,
    pub batch: Option<crate::plugin_v2::Batch>,
    pub widgets: crate::plugin_v2::WidgetState,
    pub automation: crate::automation_ui::AutomationState,
    pub plugin_catalog: plugins::CatalogState,
    pub toasts: Toasts,
    pub path_edit: Option<String>,
    pub focus_path_edit: bool,
    pub focus_filter: bool,
    pub(crate) folder_names: crate::pathbar::FolderNames,
    pub(crate) op_jobs: Vec<Job<OpDone>>,
    trash_jobs: Vec<Job<ToTrash>>,
    /// Another program asks for a file, and this window is for it.
    pub chooser: Option<crate::chooser_ui::Chooser>,
    pub config_dir: Option<PathBuf>,
    pub column_load: Option<crate::columns::ColumnLoad>,
    pub sizes: crate::sizes::Sizes,
    pub map_mode: crate::map::MapMode,
    pub anim: crate::anim::Animations,
    pub last_window_launch: Option<PathBuf>,
    pub last_terminal_launch: Option<PathBuf>,
    /// The last drive asked to eject (tests check it; nothing is ejected under test).
    pub last_eject: Option<PathBuf>,
    pub archives: crate::archive_ui::ArchiveState,
    pub preview_tools: crate::preview_tools::PreviewTools,
    pub(crate) other_preview_tools: crate::preview_tools::PreviewTools,
    pub lightbox: crate::lightbox::Lightbox,
    pub image_jobs: Vec<crate::media_ui::ImageBatch>,
    pub usage: crate::usage_ui::UsageState,
    pub cleanup: crate::cleanup_ui::CleanupState,
    pub remote: crate::remote_ui::RemoteState,
    pub pairs: crate::pairs_ui::PairsWindow,
    /// Commands behind toast buttons ("Open" on a drive just plugged in).
    pub toast_actions: Vec<(crisol::components::ToastId, Command)>,
    /// Details of the drive shown in My PC: its mount, then what lsblk and SMART say.
    pub device_info: Option<(
        PathBuf,
        ferret_core::devices::DeviceInfo,
        Option<ferret_core::devices::Health>,
    )>,
    device_info_job: Option<
        Job<(
            PathBuf,
            ferret_core::devices::DeviceInfo,
            Option<ferret_core::devices::Health>,
        )>,
    >,
    reminded: bool,
    /// Modification time of the folder in front, to notice changes made by other programs.
    watch: ferret_core::watch::FolderWatch,
    /// The folders being watched.
    in_sight: Vec<PathBuf>,
    /// What has changed and is not shown yet.
    changes: Vec<ferret_core::watch::Change>,
    /// The last archive action started (tests check it; nothing runs under test).
    pub last_archive_action: Option<crate::archive_ui::ArchiveAction>,
    pub last_compress: Option<PathBuf>,
    /// The last unmounted device asked to open (tests check it).
    pub last_mount: Option<PathBuf>,
    mount_job: Option<Job<Result<PathBuf, String>>>,
    pub(crate) suppress_window_spawn: bool,
    pub update: Option<crate::updater::UpdateState>,
    pub(crate) auto_update: Option<crate::updater::AutoUpdate>,
    pub about_open: bool,
    pub cheat_sheet_open: bool,
    /// Step of the welcome in front.
    pub welcome_step: Option<usize>,
    pub guide_open: Option<crate::help::Guide>,
    /// Text of the feedback being written.
    pub feedback: Option<String>,
    /// The report shown before it is saved.
    pub diagnostics: Option<String>,
    /// Folder of the sidebar whose icon is being chosen, and the search text.
    pub icon_picker: Option<(PathBuf, String)>,
    /// Hints may appear (never in tests that do not ask for them).
    pub tips_on: bool,
    /// Families installed in egui now.
    fonts_in_use: (String, String),
    /// Accent of the desktop, read on a worker.
    pub(crate) desktop_accent: Option<[u8; 3]>,
    pub(crate) accent_job: Option<Job<Option<[u8; 3]>>>,
    /// The side of the light / dark schedule applied last.
    pub(crate) schedule_dark: Option<bool>,
    pub(crate) start_confirmed: bool,
    /// Background before the last theme change and when it happened, to fade it out.
    pub(crate) fade: Option<(Color32, f64)>,
    pub(crate) last_background: Option<Color32>,
    pub(crate) leaving: Option<crate::windows::Leaving>,
    pub(crate) pointer_in: bool,
    pub playback: crate::player_ui::PlayerState,
    pub(crate) indexing: crate::index_ui::Indexing,
    pub attributes: Option<crate::attributes_ui::Attributes>,
    pub drive_tool: Option<crate::drive_ui::DriveTool>,
    /// The pointer is on a sidebar item with its own menu.
    pub(crate) sidebar_hot: bool,
    pub(crate) ctx: egui::Context,
    last_window_sync: f64,
    pub closed_tabs: Vec<(Location, ViewMode)>,
    /// The folder pane that is not receiving keys. `None` is a single pane.
    pub other: Option<SidePane>,
    /// Share of the width given to the left pane.
    pub split_ratio: f32,
    /// Share of the height given to the upper panes.
    pub split_ratio_down: f32,
    /// The third and fourth panes.
    pub more: Vec<SidePane>,
    /// The place of `tabs` (the focused pane) in the split, from 0.
    pub slot: usize,
    /// Where each pane without the keyboard was drawn, and all of them.
    pub(crate) pane_rects: Vec<(usize, egui::Rect)>,
    pub(crate) central_rect: egui::Rect,
    pub goto: crate::goto::Goto,
    pub tree: crate::tree::Tree,
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_selected: usize,
    pub dnd: crate::dnd::DndState,
    pub drawer: crate::drawer_ui::DrawerState,
    pub terminal: crate::terminal::TerminalPanel,
    pub photos: crate::views::PhotoState,
    pub(crate) peek: crate::peek::Peek,
    pub(crate) phones: crate::phones_ui::Phones,
    pub(crate) menu_search: crate::menu::MenuSearch,
    /// What is asked to Windows for the open menu.
    pub(crate) other_programs: Option<crate::other_programs::Asked>,
    /// What answers it: Ferret itself, and nothing where there is no such menu.
    pub other_programs_program: Option<PathBuf>,
}

impl App {
    pub fn new(ctx: &egui::Context, start: Option<PathBuf>) -> Self {
        // Whoever has settings keeps what they see; only a first day starts simple.
        let first = settings::config_dir().is_some_and(|d| !d.join("settings.toml").exists());
        let mut app = Self::with_config_dir(ctx, start, settings::config_dir());
        if first {
            app.first_day();
        }
        app.greet();
        app.start_auto_update();
        app.system_clipboard = true;
        app.look_at_clipboard();
        app
    }

    /// How Ferret looks to who opens it for the first time: what is used every day.
    pub fn first_day(&mut self) {
        self.settings.simple_interface = true;
        self.settings.show_preview = false;
        self.save_settings();
    }

    /// `config_dir` holds `settings.toml` and `themes/` (tests pass a temporary folder).
    pub fn with_config_dir(ctx: &egui::Context, start: Option<PathBuf>, config_dir: Option<PathBuf>) -> Self {
        let (settings, settings_problem) = config_dir
            .as_ref()
            .map(|d| settings::load_checked(&d.join("settings.toml")))
            .unwrap_or_default();
        ferret_core::hidden::sync(&settings.hidden_items);
        let theme = ThemeState::from_settings(ctx, &settings.theme, settings.follow_system, settings.reduced_motion);
        let ctx2 = ctx.clone();
        let waker: Waker = Arc::new(move || ctx2.request_repaint());
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        // Of a file, its folder with it selected.
        let file = start
            .clone()
            .filter(|p| ferret_core::reach::is_no_folder(p) && ferret_core::reach::exists(p));
        let start = match &file {
            Some(file) => file.parent().map(PathBuf::from),
            None => start,
        };
        let (tabs, active) = if let Some(dir) = start.filter(|p| !ferret_core::reach::is_no_folder(p)) {
            let view = settings.view_for(&dir);
            let mut tab = Tab::new(Location::Dir(dir), view);
            tab.select_after_load = file;
            (vec![tab], 0)
        } else if !settings.open_tabs.is_empty() {
            let restored = navigation::tabs_of(&settings.open_tabs);
            if restored.is_empty() {
                let view = settings.view_for(&home);
                (vec![Tab::new(Location::Dir(home), view)], 0)
            } else {
                let active = settings.active_tab.min(restored.len() - 1);
                (restored, active)
            }
        } else {
            let view = settings.view_for(&home);
            (vec![Tab::new(Location::Dir(home), view)], 0)
        };
        let sidebar = settings.sidebar_open;
        let split_ratio = f32::from(settings.split_ratio.clamp(22, 78)) / 100.0;
        let split_ratio_down = f32::from(settings.split_ratio_down.clamp(22, 78)) / 100.0;
        let map_mode = crate::map::MapMode::from_name(&settings.map_mode);
        let themes_dir = config_dir.as_ref().map(|d| d.join("themes"));
        let (custom_themes, theme_errors) = themes::load_all(themes_dir.as_deref());
        let (plugins, plugin_errors) = plugins::discover();
        let mut icons = Icons::new();
        crate::views::register_filled(&mut icons);
        crate::icon_sets::register(&mut icons);
        icons.register("logo", include_bytes!("../../../assets/logo.svg").to_vec());
        icons.register(
            "bubbles",
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="9.5" cy="14" r="5.5"/><circle cx="17.5" cy="7.5" r="3.5"/><circle cx="17.5" cy="17.5" r="2"/></svg>"##
                .to_vec(),
        );
        // The folder-size index lives in the user's cache folder; a test's own
        // configuration folder gets its own index.
        let suppress_window_spawn = config_dir != settings::config_dir();
        let index_path = if !suppress_window_spawn {
            ferret_core::dirsize::default_path()
        } else {
            config_dir.as_ref().map(|d| d.join("folder-sizes.redb"))
        };
        let sizes = crate::sizes::Sizes::start(index_path, waker.clone());
        let thumb_dir = if suppress_window_spawn {
            config_dir.as_ref().map(|d| d.join("thumbnails"))
        } else {
            ferret_core::thumbcache::ThumbCache::default_dir()
        };
        let thumb_disk = ferret_core::thumbcache::ThumbCache::new(
            thumb_dir.unwrap_or_else(|| std::env::temp_dir().join("ferret-thumbnails")),
            settings.thumb_cache_mb,
        );
        let dnd_bus_dir = config_dir.as_ref().map(|d| d.join("dnd"));
        let dnd = crate::dnd::DndState::new(dnd_bus_dir, !suppress_window_spawn, waker.clone());
        let mut app = Self {
            sizes,
            icons,
            theme,
            see_through: false,
            can_see_through: true,
            theme_changes: themes::watch(themes_dir.clone(), waker.clone()),
            waker: waker.clone(),
            tabs,
            active,
            sidebar,
            global_keys: commands::global_keymap_with(&settings.keybindings),
            list_keys: commands::list_keymap_with(&settings.keybindings),
            user_places: places::user_places(),
            volumes: Vec::new(),
            volumes_job: None,
            volume_changes: watch_volumes(!suppress_window_spawn, waker.clone()),
            selected_device: None,
            clipboard: None,
            system_clipboard: false,
            clip_in_system: false,
            paste_key: PasteKey::default(),
            context_target: None,
            preview: PreviewState::default(),
            other_preview: PreviewState::default(),
            other_show_preview: false,
            watch: ferret_core::watch::FolderWatch::start(waker.clone()),
            thumbs: Thumbs::new(waker, thumb_disk),
            details: None,
            copies: Vec::new(),
            prompt: None,
            prompt_shown: None,
            batch_rename: None,
            journal: config_dir
                .as_ref()
                .map(|d| ferret_core::undo::Journal::load(&d.join("undo.json")))
                .unwrap_or_default(),
            undo_job: None,
            undo_history_open: false,
            history: config_dir
                .as_ref()
                .map(|d| History::load(&d.join("history.json")))
                .unwrap_or_default(),
            typed: Default::default(),
            compared: None,
            sync: None,
            drawing_other: false,
            sync_scroll: 0.0,
            labels_arc: Arc::default(),
            config_dir,
            confirm_delete: None,
            template: None,
            dropped: None,
            swiping: Default::default(),
            refused: Default::default(),
            settings_open: false,
            settings_page: SettingsPage::Appearance,
            custom_themes,
            theme_draft: None,
            theme_errors,
            plugins,
            plugin_errors,
            plugin_jobs: Vec::new(),
            plugin_working: Vec::new(),
            extras: Default::default(),
            text_readers: Vec::new(),
            convert_menu: None,
            plugin_windows: Vec::new(),
            marquee: None,
            marquee_scroll: None,
            plugin_consent: None,
            plugin_ask: None,
            plugin_form: None,
            grid_exports: Vec::new(),
            listeners: Default::default(),
            marks: Default::default(),
            plugin_turn: 0,
            batch: None,
            widgets: Default::default(),
            automation: Default::default(),
            plugin_catalog: plugins::CatalogState::default(),
            toasts: Toasts::new(),
            path_edit: None,
            focus_path_edit: bool::default(),
            focus_filter: bool::default(),
            folder_names: Default::default(),
            op_jobs: Vec::new(),
            trash_jobs: Vec::new(),
            column_load: None,
            settings,
            map_mode,
            anim: crate::anim::Animations::default(),
            last_window_launch: None,
            last_terminal_launch: None,
            last_eject: None,
            archives: Default::default(),
            preview_tools: Default::default(),
            other_preview_tools: Default::default(),
            lightbox: Default::default(),
            image_jobs: Vec::new(),
            usage: Default::default(),
            cleanup: Default::default(),
            remote: Default::default(),
            toast_actions: Vec::new(),
            device_info: None,
            device_info_job: None,
            reminded: false,
            in_sight: Vec::new(),
            changes: Vec::new(),
            last_archive_action: None,
            last_compress: None,
            last_mount: None,
            mount_job: None,
            suppress_window_spawn,
            update: None,
            auto_update: None,
            about_open: false,
            cheat_sheet_open: false,
            welcome_step: None,
            guide_open: None,
            feedback: None,
            diagnostics: None,
            icon_picker: None,
            tips_on: false,
            fonts_in_use: Default::default(),
            desktop_accent: None,
            accent_job: None,
            schedule_dark: None,
            start_confirmed: false,
            fade: None,
            chooser: None,
            pairs: Default::default(),
            last_background: None,
            leaving: None,
            pointer_in: false,
            playback: Default::default(),
            indexing: Default::default(),
            attributes: None,
            drive_tool: None,
            sidebar_hot: false,
            ctx: ctx.clone(),
            last_window_sync: 0.0,
            closed_tabs: Vec::new(),
            other: None,
            split_ratio,
            split_ratio_down,
            more: Vec::new(),
            slot: 0,
            pane_rects: Vec::new(),
            central_rect: egui::Rect::NOTHING,
            goto: Default::default(),
            tree: Default::default(),
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            dnd,
            drawer: Default::default(),
            photos: Default::default(),
            peek: Default::default(),
            phones: Default::default(),
            menu_search: Default::default(),
            other_programs: None,
            other_programs_program: ferret_core::shell_menu::CAN
                .then(|| std::env::current_exe().ok())
                .flatten(),
            terminal: Default::default(),
        };
        crate::fonts::install(ctx);
        ctx.add_plugin(crate::states::Spoken);
        ctx.add_plugin(crate::copy_key::CopyKey::default());
        app.apply_appearance(ctx);
        app.apply_plugin_policies();
        app.reload_current();
        app.restore_other_pane();
        app.refresh_volumes();
        if let Some(problem) = settings_problem {
            app.toasts.add(Toast::new(ToastKind::Warning, problem).persistent());
        }
        app
    }

    pub fn themes_dir(&self) -> Option<PathBuf> {
        self.config_dir.as_ref().map(|d| d.join("themes"))
    }

    pub fn tab(&self) -> &Tab {
        let i = self.active.min(self.tabs.len().saturating_sub(1));
        &self.tabs[i]
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        let i = self.active.min(self.tabs.len().saturating_sub(1));
        &mut self.tabs[i]
    }

    /// The order of the folder in front.
    pub fn sort(&self) -> Sort {
        self.settings.sort_for(self.tab().location.place().as_deref())
    }

    pub fn reload_current(&mut self) {
        let i = self.active.min(self.tabs.len().saturating_sub(1));
        reload_tab(&mut self.tabs[i], &self.settings, &self.history, &self.waker);
    }

    pub(crate) fn reload_all(&mut self) {
        for tab in &mut self.tabs {
            reload_tab(tab, &self.settings, &self.history, &self.waker);
        }
        for side in self.other.iter_mut().chain(&mut self.more) {
            side.reload(&self.settings, &self.history, &self.waker);
        }
        // What was known of the folders is old too.
        self.peek = Default::default();
        self.preview.look_now();
        self.other_preview.look_now();
    }

    pub(crate) fn current_dir(&self) -> Option<PathBuf> {
        self.tab().location.dir().map(Path::to_path_buf)
    }

    pub(crate) fn default_place_paths(&self) -> Vec<PathBuf> {
        self.user_places.iter().map(|p| p.path.clone()).collect()
    }
}

/// Lists a tab's location again, in the order its folder has.
pub(super) fn reload_tab(tab: &mut Tab, settings: &Settings, history: &History, waker: &Waker) {
    let sort = settings.sort_for(tab.location.place().as_deref());
    let listed = match tab.location {
        Location::Starred => settings.favorites.clone(),
        Location::Recent => history.recent_files(),
        _ => Vec::new(),
    };
    tab.reload(settings.show_hidden, &listed, sort, waker);
}

#[cfg(test)]
mod paste_key {
    use super::*;

    #[test]
    fn a_paste_that_egui_does_not_tell_is_noticed() {
        let v = |pressed, modifiers| egui::Event::Key {
            key: egui::Key::V,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        let (none, ctrl) = (egui::Modifiers::NONE, egui::Modifiers::COMMAND);
        let told = || egui::Event::Paste("text".into());
        // What is held at the end of each picture, its events, and whether it is noticed.
        let cases = [
            // All of it between two pictures.
            (vec![(none, vec![v(false, ctrl)])], true),
            // Slowly, with the command key let go first or last.
            (vec![(ctrl, vec![]), (ctrl, vec![v(false, ctrl)])], true),
            (vec![(ctrl, vec![]), (none, vec![v(false, none)])], true),
            // egui has told it.
            (vec![(ctrl, vec![told()]), (ctrl, vec![v(false, ctrl)])], false),
            (vec![(none, vec![told(), v(false, ctrl)])], false),
            // Only a letter.
            (vec![(none, vec![v(true, none), v(false, none)])], false),
        ];
        for (n, (pictures, expected)) in cases.into_iter().enumerate() {
            let ctx = egui::Context::default();
            let mut key = PasteKey::default();
            let mut noticed = false;
            for (modifiers, mut events) in pictures {
                events.push(egui::Event::ModifiersChanged(modifiers));
                let input = egui::RawInput {
                    events,
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| noticed |= ui.input(|i| key.untold(i)));
                output.textures_delta.clear();
            }
            assert_eq!(noticed, expected, "{n}");
        }
    }
}
