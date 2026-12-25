//! Application state and the single command handler.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crisol::app::{Keymap, ThemeState, WorkbenchApp, show_workbench};
use crisol::components::prelude::*;
use crisol::egui::{self, Color32};
use crisol::{Icons, ThemeId, WindowAction, apply_window_action, eframe, style};
use crossbeam_channel::Receiver;
use ferret_core::entry::{Sort, SortDir, SortKey};
use ferret_core::history::History;
use ferret_core::places::{self, Place, Volume};
use ferret_core::settings::{self, Settings, ViewMode};
use ferret_core::theme_file::LoadedTheme;
use ferret_core::undo::Step;
use ferret_core::worker::{self, Job, Waker};
use ferret_core::{format, ops};
use ferret_plugins::Plugin;

use crate::commands::{self, Command};
use crate::copier::CopyUi;
use crate::details::Details;
use crate::preview::PreviewState;
use crate::tab::{Location, Rename, Tab};
use crate::thumbs::Thumbs;
use crate::{plugins, themes};

#[derive(Clone, Debug)]
pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    NewFolder,
    NewFile,
    CopyTo,
    MoveTo,
    ExtractTo,
    ArchivePassword,
    ResizeImages,
    ConvertImages,
    SaveWorkspace,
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
}

impl SidePane {
    pub(crate) fn new(location: Location, view: ViewMode) -> Self {
        Self {
            tabs: vec![Tab::new(location, view)],
            active: 0,
            closed_tabs: Vec::new(),
        }
    }

    pub(crate) fn tab(&self) -> &Tab {
        let i = self.active.min(self.tabs.len().saturating_sub(1));
        &self.tabs[i]
    }

    pub(crate) fn dir(&self) -> Option<PathBuf> {
        self.tab().location.dir().map(Path::to_path_buf)
    }

    fn reload(&mut self, settings: &Settings, history: &History, waker: &Waker) {
        for tab in &mut self.tabs {
            reload_tab(tab, settings, history, waker);
        }
    }
}

pub struct App {
    pub icons: Icons,
    pub theme: ThemeState,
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
    /// What plugins answered, the last one in front.
    pub plugin_windows: Vec<crate::plugin_v3::PluginWindow>,
    /// A plugin action waiting for the user to answer its permission request.
    pub plugin_consent: Option<crate::plugin_v3::Pending>,
    /// One waiting for a text or for a "yes".
    pub plugin_ask: Option<(crate::plugin_v3::Pending, String)>,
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
    op_jobs: Vec<Job<OpDone>>,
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
    dir_stamp: Option<(PathBuf, Option<std::time::SystemTime>, std::time::Instant)>,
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
    /// Where the half without the keyboard was drawn, to drop tabs on it.
    pub(crate) other_rect: egui::Rect,
    pub playback: crate::player_ui::PlayerState,
    pub(crate) indexing: crate::index_ui::Indexing,
    pub attributes: Option<crate::attributes_ui::Attributes>,
    /// The pointer is on a sidebar item with its own menu.
    pub(crate) sidebar_hot: bool,
    pub(crate) ctx: egui::Context,
    last_window_sync: f64,
    pub closed_tabs: Vec<(Location, ViewMode)>,
    /// The folder pane that is not receiving keys. `None` is a single pane.
    pub other: Option<SidePane>,
    /// Share of the width given to the left pane.
    pub split_ratio: f32,
    /// `tabs` (the focused pane) is drawn on the right.
    pub focused_right: bool,
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_selected: usize,
    pub dnd: crate::dnd::DndState,
}

impl App {
    pub fn new(ctx: &egui::Context, start: Option<PathBuf>) -> Self {
        let mut app = Self::with_config_dir(ctx, start, settings::config_dir());
        app.greet();
        app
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
        let (tabs, active) = if let Some(dir) = start.filter(|p| p.is_dir()) {
            let view = settings.view_for(&dir);
            (vec![Tab::new(Location::Dir(dir), view)], 0)
        } else if !settings.open_tabs.is_empty() {
            let restored: Vec<Tab> = settings
                .open_tabs
                .iter()
                .filter(|t| t.location.is_dir())
                .map(|t| {
                    let mut tab = Tab::new(Location::Dir(t.location.clone()), t.view);
                    tab.pinned = t.pinned;
                    tab.color = t.color.clone();
                    tab
                })
                .collect();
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
        let focused_right = settings.focused_right;
        let map_mode = crate::map::MapMode::from_name(&settings.map_mode);
        let themes_dir = config_dir.as_ref().map(|d| d.join("themes"));
        let (custom_themes, theme_errors) = themes::load_all(themes_dir.as_deref());
        let (plugins, plugin_errors) = plugins::discover();
        let mut icons = Icons::new();
        crate::views::register_filled(&mut icons);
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
            context_target: None,
            preview: PreviewState::default(),
            other_preview: PreviewState::default(),
            other_show_preview: false,
            thumbs: Thumbs::new(waker, thumb_disk),
            details: None,
            copies: Vec::new(),
            prompt: None,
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
            settings_open: false,
            settings_page: SettingsPage::Appearance,
            custom_themes,
            theme_draft: None,
            theme_errors,
            plugins,
            plugin_errors,
            plugin_jobs: Vec::new(),
            plugin_working: Vec::new(),
            plugin_windows: Vec::new(),
            plugin_consent: None,
            plugin_ask: None,
            marks: Default::default(),
            plugin_turn: 0,
            batch: None,
            widgets: Default::default(),
            automation: Default::default(),
            plugin_catalog: plugins::CatalogState::default(),
            toasts: Toasts::new(),
            path_edit: None,
            focus_path_edit: false,
            focus_filter: false,
            folder_names: Default::default(),
            op_jobs: Vec::new(),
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
            dir_stamp: None,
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
            last_background: None,
            leaving: None,
            pointer_in: false,
            other_rect: egui::Rect::NOTHING,
            playback: Default::default(),
            indexing: Default::default(),
            attributes: None,
            sidebar_hot: false,
            ctx: ctx.clone(),
            last_window_sync: 0.0,
            closed_tabs: Vec::new(),
            other: None,
            split_ratio,
            focused_right,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            dnd,
        };
        crate::fonts::install(ctx);
        app.apply_appearance(ctx);
        app.apply_plugin_policies();
        app.reload_current();
        app.restore_other_pane();
        app.refresh_volumes();
        app.start_auto_update();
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
        self.settings.sort_for(self.tab().location.dir())
    }

    pub fn reload_current(&mut self) {
        let i = self.active.min(self.tabs.len().saturating_sub(1));
        reload_tab(&mut self.tabs[i], &self.settings, &self.history, &self.waker);
    }

    pub(crate) fn reload_all(&mut self) {
        for tab in &mut self.tabs {
            reload_tab(tab, &self.settings, &self.history, &self.waker);
        }
        if let Some(side) = &mut self.other {
            side.reload(&self.settings, &self.history, &self.waker);
        }
    }

    /// Opens a plugged-in device that is not mounted yet: mounts it in the background,
    /// then navigates there (see `poll`).
    fn mount_and_open(&mut self, device: PathBuf) {
        let dev = device.to_string_lossy().into_owned();
        self.last_mount = Some(device);
        if self.suppress_window_spawn {
            return;
        }
        self.toasts.info(trf!("Mounting {dev}…", dev = dev));
        self.mount_job = Some(worker::spawn("mount", self.waker.clone(), move |out, _| {
            out.send(
                ferret_core::platform::mount_device(&dev).map_err(|e| trf!("Cannot open {dev}: {e}", dev = dev, e = e)),
            );
        }));
    }

    /// Starts reading the details of the drive at `vol` (lsblk, mount options, SMART).
    pub(crate) fn load_device_info(&mut self, vol: &Volume) {
        if self.device_info_job.is_some() || self.device_info.as_ref().is_some_and(|(m, _, _)| *m == vol.mount) {
            return;
        }
        let vol = vol.clone();
        self.device_info_job = Some(worker::spawn("device-info", self.waker.clone(), move |out, _| {
            let info = ferret_core::devices::info(&vol);
            // SMART reads the whole disk, not the partition.
            let disk = ferret_core::platform::parent_disk(&info.device);
            let health = ferret_core::devices::health(&disk);
            out.send((vol.mount.clone(), info, health));
        }));
    }

    /// Tabs showing a folder on a drive about to go away move to My PC.
    pub fn leave_mount(&mut self, mount: &Path) {
        for tab in &mut self.tabs {
            if let Location::Dir(dir) = &tab.location
                && dir.starts_with(mount)
            {
                tab.location = Location::MyPc;
                tab.selected.clear();
            }
        }
        if self.selected_device.as_deref() == Some(mount) {
            self.selected_device = None;
        }
        // The folder watcher and listings of the active tab follow the new location.
        if self.tab().location == Location::MyPc {
            self.navigate(Location::MyPc);
        }
    }

    /// A removable drive just appeared: say so, with a button to open it.
    pub fn announce_plugged(&mut self, old: &[Volume], new: &[Volume]) {
        if old.is_empty() || !self.settings.notify_devices {
            return;
        }
        for v in ferret_core::devices::plugged_in(old, new) {
            let (title, cmd) = if v.unmounted {
                (
                    trf!("{what} plugged in", what = v.label),
                    Command::Go(Location::Dir(v.mount.clone())),
                )
            } else {
                (
                    trf!("{what} is ready", what = v.label),
                    Command::Go(Location::Dir(v.mount.clone())),
                )
            };
            let id = self.toasts.add(
                Toast::new(ToastKind::Info, title)
                    .description(format!("{} · {}", format::size(v.total), v.fs_type))
                    .action(tr("Open"))
                    .duration(8.0),
            );
            self.toast_actions.push((id, cmd));
        }
    }

    fn refresh_volumes(&mut self) {
        self.volumes_job = Some(worker::spawn("volumes", self.waker.clone(), |out, _| {
            out.send(places::volumes());
        }));
    }

    pub fn save_settings(&mut self) {
        self.settings.theme = self.theme_setting();
        self.settings.follow_system = self.theme.follow_system();
        self.settings.reduced_motion = self.theme.reduced_motion();
        let Some(path) = self.config_dir.as_ref().map(|d| d.join("settings.toml")) else {
            return;
        };
        if let Err(e) = settings::save_to(&self.settings, &path) {
            self.toasts.error(trf!("Cannot save settings: {e}", e = e));
        }
    }

    fn theme_setting(&self) -> String {
        if self.settings.theme.starts_with("custom:") && self.theme.custom().is_some() {
            self.settings.theme.clone()
        } else {
            self.theme.theme_setting().to_owned()
        }
    }

    /// Installs density, text size, interface scale, accent and the custom theme from
    /// the settings.
    pub fn apply_appearance(&mut self, ctx: &egui::Context) {
        self.apply_language();
        let mut density = style::Density::from_setting(&self.settings.density);
        if self.settings.touch && density.factor() < style::Density::Comfortable.factor() {
            density = style::Density::Comfortable;
        }
        let base = match self.settings.corner_style.as_str() {
            "sharp" => style::WorkbenchStyle::sharp(),
            "pill" => style::WorkbenchStyle::rounded(),
            _ => style::WorkbenchStyle::default(),
        };
        let mut workbench = base.with_density(density);
        match self.settings.card_corners.as_str() {
            "sharp" => (workbench.container_radius, workbench.dialog_radius) = (0, 0),
            "rounded" => (workbench.container_radius, workbench.dialog_radius) = (8, 10),
            "pill" => (workbench.container_radius, workbench.dialog_radius) = (14, 16),
            _ => {}
        }
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::unique("ferret-flat-shadows"), self.settings.flat_shadows);
            d.insert_temp(egui::Id::unique("ferret-touch"), self.settings.touch);
        });
        workbench.text_scale = self.settings.text_scale();
        if self.settings.touch {
            workbench.text_scale = workbench.text_scale.max(1.25);
        }
        style::set(ctx, workbench);
        // Thin bars that widen under the pointer and fade when nothing scrolls.
        ctx.all_styles_mut(|s| {
            s.spacing.scroll = egui::style::ScrollStyle {
                bar_width: 8.0,
                floating_width: 3.0,
                floating_allocated_width: 0.0,
                dormant_handle_opacity: 0.0,
                dormant_background_opacity: 0.0,
                ..egui::style::ScrollStyle::floating()
            };
        });
        // The interface scale is the app's own setting: eframe's Ctrl+/- zoom would
        // change it behind the settings' back, so the app's commands handle those keys.
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        let mut zoom = self.settings.ui_zoom();
        if self.settings.touch {
            zoom = zoom.max(1.1);
        }
        if (ctx.zoom_factor() - zoom).abs() > f32::EPSILON {
            ctx.set_zoom_factor(zoom);
        }
        crate::views::set_icon_look(
            ctx,
            crate::views::IconLook {
                plain: self.settings.plain_icons,
                filled: self.settings.filled_icons,
                colors: self.settings.icon_colors.clone(),
            },
        );
        let fonts = (self.settings.ui_font.clone(), self.settings.mono_font.clone());
        if self.fonts_in_use != fonts {
            crate::fonts::install_named(ctx, &fonts.0, &fonts.1);
            self.fonts_in_use = fonts;
        }
        let desktop = self.desktop_accent.filter(|_| self.settings.system_accent);
        let desktop = desktop.map(ferret_core::theme_file::to_hex);
        let accent = desktop
            .as_deref()
            .or(self.settings.accent.as_deref())
            .and_then(ferret_core::theme_file::parse_hex)
            .map(|[r, g, b]| Color32::from_rgb(r, g, b));
        // Built-in themes pick this up inside crisol. Custom themes (Ferret Dark
        // included) replace those tokens wholesale, so the accent is painted onto
        // them here or the setting would only show on the nine built-ins.
        self.theme.set_accent(ctx, accent);
        let draft = self.theme_draft.as_ref().map(|d| themes::to_crisol(&d.as_theme()));
        let custom = self
            .settings
            .theme
            .strip_prefix("custom:")
            .and_then(|id| self.custom_themes.iter().find(|t| t.id == id))
            .map(themes::to_crisol);
        let installed = draft.or(custom).map(|theme| match accent {
            Some(color) => theme.with_accent(color),
            None => theme,
        });
        self.theme.set_custom(ctx, installed);
        // Menus and dialogs too: their shadows are drawn by egui.
        let flat = self.settings.flat_shadows;
        ctx.all_styles_mut(|s| {
            let usual = if s.visuals.dark_mode {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            let shadow = |usual| if flat { egui::Shadow::NONE } else { usual };
            s.visuals.window_shadow = shadow(usual.window_shadow);
            s.visuals.popup_shadow = shadow(usual.popup_shadow);
        });
        // Theme application rewrites text styles at fractional point sizes.
        crate::fonts::snap_text_styles(ctx);
    }

    /// The language of the settings, or of the system when they do not say. Tests, which
    /// have no tips, stay in English.
    pub(crate) fn apply_language(&self) {
        use ferret_core::i18n::{self, Language};
        if self.tips_on || !self.settings.language.is_empty() {
            i18n::set(Language::of_setting(&self.settings.language));
        }
    }

    /// Sets the interface scale (percent), applies and saves it.
    pub fn set_ui_scale(&mut self, ctx: &egui::Context, percent: u16) {
        if self.settings.ui_scale == percent {
            return;
        }
        self.settings.ui_scale = percent;
        self.apply_appearance(ctx);
        self.save_settings();
    }

    /// Sets the text size (percent), applies and saves it.
    pub fn set_text_size(&mut self, ctx: &egui::Context, percent: u16) {
        if self.settings.text_size == percent {
            return;
        }
        self.settings.text_size = percent;
        self.apply_appearance(ctx);
        self.save_settings();
    }

    /// Hides files in Ferret, or stops hiding them. Nothing changes on the disk.
    fn set_hidden(&mut self, paths: Vec<PathBuf>, hide: bool) {
        if paths.is_empty() {
            return;
        }
        for path in &paths {
            if hide {
                self.settings.hidden_items.insert(path.clone());
            } else {
                self.settings.hidden_items.remove(path);
            }
        }
        ferret_core::hidden::sync(&self.settings.hidden_items);
        self.save_settings();
        self.reload_all();
        if hide {
            let title = trf!("Hidden: {what}", what = format::items(paths.len() as u64));
            let id = self.toasts.add(
                Toast::new(ToastKind::Info, title)
                    .description(tr("Only in Ferret. Ctrl+H shows the hidden files."))
                    .action(tr("Undo"))
                    .duration(8.0),
            );
            self.toast_actions.push((id, Command::SetHidden(paths, false)));
        }
    }

    /// Labels and hidden items go with what is renamed or moved.
    pub(crate) fn follow_move(&mut self, from: &Path, to: &Path) {
        ferret_core::labels::follow_move(&mut self.settings.file_labels, from, to);
        ferret_core::hidden::follow_move(&mut self.settings.hidden_items, from, to);
        ferret_core::hidden::sync(&self.settings.hidden_items);
    }

    /// Gives every tab the current color labels; cheap unless the labels changed.
    fn sync_labels(&mut self) {
        if *self.labels_arc != self.settings.file_labels {
            self.labels_arc = Arc::new(self.settings.file_labels.clone());
        }
        for tab in &mut self.tabs {
            if !Arc::ptr_eq(&tab.labels, &self.labels_arc) {
                tab.labels = self.labels_arc.clone();
                if !tab.filter.is_empty() {
                    tab.refilter();
                }
            }
        }
    }

    /// Applies `settings.keybindings` to the live keymaps.
    pub fn rebuild_keymaps(&mut self) {
        self.global_keys = commands::global_keymap_with(&self.settings.keybindings);
        self.list_keys = commands::list_keymap_with(&self.settings.keybindings);
    }

    /// Re-reads the themes folder right away (the watcher would do it within a second).
    pub fn reload_custom_themes(&mut self) {
        let dir = self.themes_dir();
        let (themes, errors) = themes::load_all(dir.as_deref());
        self.custom_themes = themes;
        self.theme_errors = errors;
    }

    pub fn set_builtin_theme(&mut self, ctx: &egui::Context, id: ThemeId) {
        self.settings.theme = id.as_setting().to_owned();
        self.theme.set_custom(ctx, None);
        self.theme.set_requested(ctx, id);
        self.save_settings();
    }

    pub fn set_custom_theme(&mut self, ctx: &egui::Context, id: &str) {
        self.settings.theme = format!("custom:{id}");
        self.apply_appearance(ctx);
        self.save_settings();
    }

    pub fn is_dark(&self) -> bool {
        self.theme.is_dark()
    }

    pub fn toast_result(&mut self, result: Result<String, String>) {
        match result {
            Ok(message) if !message.is_empty() => {
                self.toasts.success(message);
            }
            Ok(_) => {}
            Err(error) => {
                self.toasts.add(
                    Toast::new(ToastKind::Error, tr("Operation failed"))
                        .description(error)
                        .duration(8.0),
                );
            }
        }
    }

    /// Runs a blocking file operation on a worker.
    pub(crate) fn run_op(&mut self, f: impl FnOnce() -> OpDone + Send + 'static) {
        self.op_jobs
            .push(worker::spawn("op", self.waker.clone(), move |out, _| {
                out.send(f());
            }));
    }

    /// Reloads the folder in front (and measures its sizes again, reusing the
    /// unchanged subfolders) when another program changed it.
    fn watch_current_dir(&mut self) {
        let Some(dir) = self.current_dir() else {
            self.dir_stamp = None;
            return;
        };
        let now = std::time::Instant::now();
        if let Some((d, _, at)) = &self.dir_stamp
            && *d == dir
            && now.duration_since(*at) < std::time::Duration::from_millis(1500)
        {
            return;
        }
        let mtime = std::fs::metadata(&dir).and_then(|m| m.modified()).ok();
        let changed = matches!(&self.dir_stamp, Some((d, m, _)) if *d == dir && *m != mtime);
        self.dir_stamp = Some((dir, mtime, now));
        if changed && self.tab().loading.is_none() && self.tab().rename.is_none() {
            self.sizes.forget();
            self.reload_all();
        }
    }

    pub(crate) fn current_dir(&self) -> Option<PathBuf> {
        self.tab().location.dir().map(Path::to_path_buf)
    }

    pub(crate) fn default_place_paths(&self) -> Vec<PathBuf> {
        self.user_places.iter().map(|p| p.path.clone()).collect()
    }

    /// The other pane's folder, or failing that another tab, as the "copy to" target.
    fn other_dir(&self) -> Option<PathBuf> {
        if let Some(dir) = self.other.as_ref().and_then(SidePane::dir) {
            return Some(dir);
        }
        self.tabs
            .iter()
            .enumerate()
            .find(|(i, _)| *i != self.active)
            .and_then(|(_, t)| t.location.dir().map(Path::to_path_buf))
    }

    /// Where "Copy to…" starts: the other folder, which can be one of a server.
    fn copy_target(&self) -> Option<PathBuf> {
        let other = self.other.as_ref().and_then(|side| side.tabs.get(side.active));
        if let Some((base, inner)) = other.and_then(|t| t.location.server())
            && self.tab().location.server().is_none()
        {
            return Some(ferret_core::net_client::address(base, inner));
        }
        self.other_dir().or_else(|| self.current_dir()).or_else(dirs::home_dir)
    }

    /// Opens the second pane on the folder in front, or closes it.
    fn toggle_split(&mut self) {
        if self.other.is_some() {
            self.other = None;
        } else {
            let location = self.tab().location.clone();
            let view = self.tab().view;
            let mut side = SidePane::new(location, view);
            side.reload(&self.settings, &self.history, &self.waker);
            self.other = Some(side);
        }
        self.sync_session_state();
        self.save_settings();
    }

    /// Exchanges which pane is in front. Does not write settings.
    pub(crate) fn swap_panes(&mut self) {
        let Some(side) = self.other.as_mut() else {
            return;
        };
        std::mem::swap(&mut self.tabs, &mut side.tabs);
        std::mem::swap(&mut self.active, &mut side.active);
        std::mem::swap(&mut self.closed_tabs, &mut side.closed_tabs);
        std::mem::swap(&mut self.preview, &mut self.other_preview);
        std::mem::swap(&mut self.preview_tools, &mut self.other_preview_tools);
        std::mem::swap(&mut self.settings.show_preview, &mut self.other_show_preview);
        self.focused_right = !self.focused_right;
    }

    /// The pane on the other side becomes the one with the keyboard.
    fn focus_other(&mut self) {
        self.swap_panes();
        self.path_edit = None;
        self.sync_session_state();
        self.save_settings();
    }

    fn restore_other_pane(&mut self) {
        if !self.settings.split_open {
            return;
        }
        let fallback = self
            .current_dir()
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")));
        let saved = self.settings.other_tabs.clone();
        let mut tabs: Vec<Tab> = saved
            .iter()
            .filter(|t| t.location.is_dir())
            .map(|t| {
                let mut tab = Tab::new(Location::Dir(t.location.clone()), t.view);
                tab.pinned = t.pinned;
                tab.color = t.color.clone();
                tab
            })
            .collect();
        if tabs.is_empty() {
            let view = self.settings.view_for(&fallback);
            tabs.push(Tab::new(Location::Dir(fallback), view));
        }
        let active = self.settings.other_active.min(tabs.len() - 1);
        let mut side = SidePane {
            tabs,
            active,
            closed_tabs: Vec::new(),
        };
        side.reload(&self.settings, &self.history, &self.waker);
        self.other = Some(side);
    }

    /// The remembered view mode of the folder now shown.
    pub(crate) fn restore_view(&mut self) {
        if self.tab().view == ViewMode::Map {
            return;
        }
        if let Some(dir) = self.current_dir() {
            let view = self.settings.view_for(&dir);
            self.tab_mut().view = view;
        }
    }

    pub fn navigate(&mut self, location: Location) {
        let location = location.resolved(&self.tab().location);
        if location != Location::MyPc {
            self.selected_device = None;
        }
        // A map tab stays a map while you move through folders.
        if let Location::Dir(dir) = &location
            && self.tab().view != ViewMode::Map
        {
            let view = self.settings.view_for(dir);
            self.tab_mut().view = view;
        }
        self.follow_in_other(&location);
        if let Location::Dir(dir) = &location {
            self.remember_folder(dir);
        }
        self.tab_mut().go(location, true);
        self.path_edit = None;
        self.reload_current();
        self.sync_session_state();
        self.save_settings();
    }

    pub fn sync_session_state(&mut self) {
        self.settings.open_tabs = self
            .tabs
            .iter()
            .filter_map(|t| {
                t.location.dir().map(|d| settings::SavedTab {
                    location: d.to_path_buf(),
                    view: t.view,
                    pinned: t.pinned,
                    color: t.color.clone(),
                })
            })
            .collect();
        self.settings.active_tab = self.active.min(self.settings.open_tabs.len().saturating_sub(1));
        self.settings.split_open = self.other.is_some();
        self.settings.split_ratio = (self.split_ratio * 100.0).round().clamp(22.0, 78.0) as u8;
        self.settings.focused_right = self.focused_right;
        if let Some(side) = &self.other {
            self.settings.other_tabs = side
                .tabs
                .iter()
                .filter_map(|t| {
                    t.location.dir().map(|d| settings::SavedTab {
                        location: d.to_path_buf(),
                        view: t.view,
                        pinned: t.pinned,
                        color: t.color.clone(),
                    })
                })
                .collect();
            self.settings.other_active = side.active.min(self.settings.other_tabs.len().saturating_sub(1));
        }
        self.settings.sidebar_open = self.sidebar;
        self.settings.map_mode = self.map_mode.as_str().to_string();
    }

    fn sync_window_geometry(&mut self, ctx: &egui::Context) {
        let (outer, inner, maximized, close_requested, now) = ctx.input(|i| {
            (
                i.viewport().outer_rect,
                i.viewport().inner_rect,
                i.viewport().maximized.unwrap_or(false),
                i.viewport().close_requested(),
                i.time,
            )
        });
        if !close_requested && now - self.last_window_sync < 0.5 {
            return;
        }
        self.last_window_sync = now;
        let mut changed = false;
        if self.settings.window_maximized != maximized {
            self.settings.window_maximized = maximized;
            changed = true;
        }
        if !maximized {
            if let Some(rect) = outer {
                let pos = [rect.min.x.round() as i32, rect.min.y.round() as i32];
                if self.settings.window_pos != Some(pos) {
                    self.settings.window_pos = Some(pos);
                    changed = true;
                }
            }
            if let Some(rect) = inner {
                let w = rect.width().round().clamp(720.0, u16::MAX as f32) as u16;
                let h = rect.height().round().clamp(480.0, u16::MAX as f32) as u16;
                if self.settings.window_size != Some([w, h]) {
                    self.settings.window_size = Some([w, h]);
                    changed = true;
                }
            }
        }
        if changed || close_requested {
            self.sync_session_state();
            self.save_settings();
        }
    }

    pub fn start_copy(&mut self, op: ferret_copy::Op, sources: Vec<PathBuf>, dest: PathBuf) {
        if sources.is_empty() {
            return;
        }
        let conflict = self.settings.copy.conflict;
        self.start_copy_with(op, sources, dest, conflict);
    }

    pub(crate) fn start_copy_with(
        &mut self,
        op: ferret_copy::Op,
        sources: Vec<PathBuf>,
        dest: PathBuf,
        conflict: settings::ConflictPolicy,
    ) {
        if self.server_transfer(&sources, &dest) {
            return;
        }
        let mut spec = ferret_copy::JobSpec::new(op, sources, dest);
        let c = &self.settings.copy;
        spec.verify = c.verify.then_some(c.hash);
        spec.conflict = conflict;
        spec.buffer_size = (c.buffer_kib.clamp(64, 64 * 1024) as usize) * 1024;
        spec.resume = c.resume;
        spec.retries = c.retries.min(10);
        spec.limit = (c.limit_mb > 0).then(|| u64::from(c.limit_mb) * 1_000_000);
        self.copies
            .push(CopyUi::new(spec, self.waker.clone(), self.settings.copy.verify));
    }

    pub(crate) fn start_item_drag(&mut self, ctx: &egui::Context, entry_path: &Path) {
        if self.tab().rename.is_some() {
            return;
        }
        let paths = if self.tab().selected.contains(entry_path) {
            self.tab().selected_paths()
        } else {
            let tab = self.tab_mut();
            tab.selected.clear();
            tab.selected.insert(entry_path.to_path_buf());
            vec![entry_path.to_path_buf()]
        };
        self.dnd.start_local(ctx, paths);
    }

    pub fn execute_drop(&mut self, drop: crate::dnd::CompletedDrop) {
        use crate::dnd::DropAction;
        match drop.action {
            DropAction::AddToArchive(archive, inner) => {
                let sources = drop.paths.into_iter().filter(|p| *p != archive && p.exists()).collect();
                self.run_archive(crate::archive_ui::ArchiveAction::Add {
                    archive,
                    inner,
                    sources,
                });
            }
            DropAction::MoveInto(dest) if self.server_transfer(&drop.paths, &dest) => {}
            DropAction::MoveInto(dest) if self.take_from_archive(&drop.paths, &dest) => {}
            DropAction::MoveInto(dest) => {
                let plan = crate::dnd::plan_move(&drop.paths, &dest);
                if plan.accepted.is_empty() {
                    if plan.into_self {
                        self.toasts.warning(tr("Cannot move a folder into itself"));
                    }
                    return;
                }
                let op = if drop.copy {
                    ferret_copy::Op::Copy
                } else {
                    ferret_copy::Op::Move
                };
                self.start_copy(op, plan.accepted, dest);
            }
            DropAction::Favorite => {
                let valid: Vec<PathBuf> = drop
                    .paths
                    .into_iter()
                    .filter(|p| std::fs::symlink_metadata(p).is_ok())
                    .collect();
                if valid.is_empty() {
                    return;
                }
                let mut added = Vec::new();
                for path in &valid {
                    if !self.settings.is_favorite(path) {
                        self.settings.favorites.push(path.clone());
                        added.push(path.clone());
                    }
                }
                if !added.is_empty() {
                    self.save_settings();
                    if self.tab().location == Location::Starred {
                        self.reload_current();
                    }
                    let msg = if let [one] = added.as_slice() {
                        let name = one
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| one.display().to_string());
                        trf!("Added {name} to Starred", name = name)
                    } else {
                        trf!("Added {x} to Starred", x = format::items(added.len() as u64))
                    };
                    self.toasts.info(msg);
                } else {
                    self.toasts.info(tr("Already in Starred"));
                }
            }
            DropAction::PinPlace => {
                let dirs: Vec<PathBuf> = drop.paths.into_iter().filter(|p| crate::dnd::is_real_dir(p)).collect();
                if dirs.is_empty() {
                    self.toasts.warning(tr("Only folders can be pinned to the sidebar"));
                    return;
                }
                let mut added = Vec::new();
                for dir in dirs {
                    let already_user = self.user_places.iter().any(|pl| pl.path == dir);
                    if !already_user && !self.settings.is_pinned_place(&dir) {
                        self.settings.pinned_places.push(dir.clone());
                        if !self.settings.places_order.is_empty()
                            && !self.settings.places_order.iter().any(|p| p == &dir)
                        {
                            self.settings.places_order.push(dir.clone());
                        }
                        added.push(dir);
                    }
                }
                if !added.is_empty() {
                    self.save_settings();
                    let msg = if let [one] = added.as_slice() {
                        let name = one
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| one.display().to_string());
                        trf!("Pinned {name} to Sidebar", name = name)
                    } else {
                        trf!("Pinned {x} to Sidebar", x = format::items(added.len() as u64))
                    };
                    self.toasts.info(msg);
                } else {
                    self.toasts.info(tr("Already pinned in Sidebar"));
                }
            }
            DropAction::Trash => {
                let valid: Vec<PathBuf> = drop
                    .paths
                    .into_iter()
                    .filter(|p| std::fs::symlink_metadata(p).is_ok())
                    .collect();
                if !valid.is_empty() {
                    let count = valid.len() as u64;
                    self.run_op(move || OpDone {
                        undo: Some(trash_step(&valid)),
                        result: ops::trash(&valid)
                            .map(|()| trf!("Moved {items} to the trash", items = format::items(count)))
                            .map_err(|e| e.to_string()),
                        select: None,
                        rename: false,
                    });
                }
            }
            DropAction::ReorderPinned { target, after } => {
                let defaults = self.default_place_paths();
                if let Some(src) = drop.paths.first()
                    && self.settings.reorder_place(&defaults, src, &target, after)
                {
                    self.save_settings();
                }
            }
            DropAction::ReorderFavorite { target, after } => {
                if let Some(src) = drop.paths.first()
                    && self.settings.reorder_favorite(src, &target, after)
                {
                    self.save_settings();
                    if self.tab().location == Location::Starred {
                        self.reload_current();
                    }
                }
            }
        }
    }

    pub fn handle(&mut self, ctx: &egui::Context, command: Command) {
        if self.server_command(&command) {
            return;
        }
        // Inside an archive everything is read-only: say how to get the files out.
        if self.tab().location.archive().is_some()
            && matches!(
                command,
                Command::NewFolder
                    | Command::NewFile
                    | Command::Rename
                    | Command::BatchRename
                    | Command::Cut
                    | Command::Copy
                    | Command::Paste
                    | Command::CopyTo
                    | Command::MoveTo
                    | Command::Trash
                    | Command::DeletePermanently
                    | Command::CompressTo
                    | Command::SetLabel(_)
            )
        {
            self.toasts.info(tr(
                "Archives are read-only here: use Extract Here or Extract To… to get files out",
            ));
            return;
        }
        match command {
            Command::Go(Location::Dir(path)) if self.volumes.iter().any(|v| v.unmounted && v.mount == path) => {
                self.mount_and_open(path);
            }
            Command::Go(location) => self.navigate(location),
            Command::Open(path) => self.open(path),
            Command::OpenSelection => {
                let selected = self.tab().selected_paths();
                if let [one] = selected.as_slice() {
                    self.open(one.clone());
                } else {
                    for p in selected {
                        self.open_default(&p);
                    }
                }
            }
            Command::OpenWithDefault => {
                for p in self.tab().selected_paths() {
                    self.open_default(&p);
                }
            }
            Command::Back => {
                let tab = self.tab_mut();
                if let Some(prev) = tab.back.pop() {
                    let here = tab.location.clone();
                    tab.forward.push(here);
                    tab.go(prev, false);
                    self.restore_view();
                    self.reload_current();
                }
            }
            Command::Forward => {
                let tab = self.tab_mut();
                if let Some(next) = tab.forward.pop() {
                    let here = tab.location.clone();
                    tab.back.push(here);
                    tab.go(next, false);
                    self.restore_view();
                    self.reload_current();
                }
            }
            Command::Up if self.tab().location.archive().is_some() => {
                if let Some((archive, inner)) = self.tab().location.archive() {
                    let archive = archive.to_path_buf();
                    let up = match inner.rsplit_once('/') {
                        Some((parent, _)) => Location::Archive(archive, parent.to_owned()),
                        None if !inner.is_empty() => Location::Archive(archive, String::new()),
                        None => {
                            let parent = archive.parent().map(Path::to_path_buf).unwrap_or_default();
                            self.tab_mut().select_after_load = Some(archive);
                            Location::Dir(parent)
                        }
                    };
                    self.navigate(up);
                }
            }
            Command::Up if self.tab().location.server().is_some() => {
                if let Some((base, inner)) = self.tab().location.server()
                    && !inner.is_empty()
                {
                    let up = inner.rsplit_once('/').map_or("", |(parent, _)| parent);
                    let (from, up) = (
                        ferret_core::net_client::address(base, inner),
                        Location::Server(base.to_owned(), up.to_owned()),
                    );
                    self.tab_mut().select_after_load = Some(from);
                    self.navigate(up);
                }
            }
            Command::Up => {
                if let Some(parent) = self.current_dir().and_then(|d| d.parent().map(Path::to_path_buf)) {
                    self.navigate(Location::Dir(parent));
                }
            }
            Command::Home => {
                if let Some(home) = dirs::home_dir() {
                    self.navigate(Location::Dir(home));
                }
            }
            Command::Refresh => {
                self.sizes.forget();
                self.reload_current();
                self.refresh_volumes();
                if self.tab().location == Location::MyPc
                    && let Some(mount) = self.selected_device.clone()
                {
                    self.sizes.measure(&mount, 1, true);
                }
            }
            Command::EditPath => {
                self.path_edit = Some(
                    self.current_dir()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
                self.focus_path_edit = true;
            }
            Command::Find if self.preview_tools.hovered && self.preview.loaded.is_some() => {
                self.preview_tools.search.get_or_insert_with(String::new);
            }
            Command::Find => self.focus_filter = true,
            Command::CompareFiles => self.open_diff(),
            Command::NewTab => {
                let location = self.tab().location.clone();
                self.open_tab(location);
            }
            Command::TogglePinTab => self.handle(ctx, Command::TogglePinTabAt(self.active)),
            Command::CloseOtherTabs | Command::CloseTabsToRight => {
                let keep = self.active;
                let right_only = command == Command::CloseTabsToRight;
                let mut i = self.tabs.len();
                while i > 0 {
                    i -= 1;
                    let skip = i == keep || self.tabs[i].pinned || (right_only && i < keep);
                    if skip {
                        continue;
                    }
                    let removed = self.tabs.remove(i);
                    self.closed_tabs.push((removed.location, removed.view));
                    if i < self.active {
                        self.active -= 1;
                    }
                }
                self.closed_tabs.truncate(16);
                self.sync_session_state();
                self.save_settings();
            }
            Command::MoveTabLeft | Command::MoveTabRight => {
                let to = if command == Command::MoveTabLeft {
                    self.active.checked_sub(1)
                } else {
                    Some(self.active + 1).filter(|n| *n < self.tabs.len())
                };
                if let Some(to) = to {
                    self.tabs.swap(self.active, to);
                    self.active = to;
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::TogglePinTabAt(i) => {
                if i < self.tabs.len() {
                    let pinned = !self.tabs[i].pinned;
                    self.tabs[i].pinned = pinned;
                    // Pinned tabs live together at the left; keep the active tab selected.
                    let active_id = self.active;
                    let count = self.tabs.iter().filter(|t| t.pinned).count();
                    let target = if pinned { count - 1 } else { count };
                    if target != i {
                        let tab = self.tabs.remove(i);
                        self.tabs.insert(target, tab);
                        self.active = if active_id == i {
                            target
                        } else if i < active_id && target >= active_id {
                            active_id - 1
                        } else if i > active_id && target <= active_id {
                            active_id + 1
                        } else {
                            active_id
                        };
                    }
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::OfferTab(i) if !self.suppress_window_spawn => self.offer_tab(i),
            Command::OfferTab(i) => self.handle(ctx, Command::TearOffTab(i)),
            Command::TearOffTab(i) => {
                if self.tabs.len() > 1
                    && let Some(dir) = self.tabs.get(i).and_then(|t| t.location.dir()).map(Path::to_path_buf)
                {
                    self.open_in_new_window(dir);
                    if !self.suppress_window_spawn {
                        self.tabs.remove(i);
                        if self.active >= self.tabs.len() || self.active > i {
                            self.active = self.active.saturating_sub(1);
                        }
                        self.sync_session_state();
                        self.save_settings();
                    }
                } else {
                    self.toasts.info(tr("Only a folder tab can move to a new window"));
                }
            }
            Command::MoveTab(from, to) => {
                let pinned_count = self.tabs.iter().filter(|t| t.pinned).count();
                // Pinned tabs stay in the pinned group, the rest stay after it.
                let to = match self.tabs.get(from).map(|t| t.pinned) {
                    Some(true) => to.min(pinned_count.saturating_sub(1)),
                    _ => to.max(pinned_count),
                };
                if from < self.tabs.len() && to < self.tabs.len() && from != to {
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    self.active = if self.active == from {
                        to
                    } else if from < self.active && to >= self.active {
                        self.active - 1
                    } else if from > self.active && to <= self.active {
                        self.active + 1
                    } else {
                        self.active
                    };
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::CompareWithNextTab if self.other.is_some() => self.compare_panes(),
            Command::CompareWithNextTab => self.compare_with_next_tab(),
            Command::SyncToOther => self.open_sync(),
            Command::SwapPanes => {
                if self.other.is_some() {
                    // The folders change sides; the keyboard stays with its folder.
                    self.focused_right = !self.focused_right;
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::OpenInOtherPane(dir) => self.open_in_other(dir),
            Command::MoveTabToOtherPane(i) => self.move_tab_to_other(i),
            Command::ToggleSyncPanes => {
                self.settings.sync_panes = !self.settings.sync_panes;
                self.save_settings();
                self.toasts.info(if self.settings.sync_panes {
                    tr("Both folders move and scroll together")
                } else {
                    tr("Each folder moves on its own")
                });
            }
            Command::SetTabColor(i, color) => {
                if let Some(tab) = self.tabs.get_mut(i) {
                    tab.color = color;
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::ToggleFolderSort => {
                if let Some(dir) = self.current_dir() {
                    let key = dir.to_string_lossy().into_owned();
                    let now = self.sort();
                    if self.settings.folder_sorts.remove(&key).is_some() {
                        self.settings.folder_columns.remove(&key);
                    } else {
                        self.settings
                            .folder_columns
                            .insert(key.clone(), self.settings.list_columns);
                        let own = settings::FolderSort {
                            key: now.key,
                            dir: now.dir,
                        };
                        self.settings.folder_sorts.insert(key, own);
                    }
                    self.resort_all();
                    self.save_settings();
                }
            }
            Command::ForgetFolder => {
                if let Some(dir) = self.current_dir() {
                    self.settings.forget_folder(&dir);
                    self.restore_view();
                    self.resort_all();
                    self.save_settings();
                    self.toasts.info(tr("This folder uses the general settings again"));
                }
            }
            Command::Reveal(path) => {
                if let Some(parent) = path.parent().map(Path::to_path_buf) {
                    self.navigate(Location::Dir(parent));
                    self.tab_mut().select_after_load = Some(path);
                }
            }
            Command::RevealInNewTab(path) => {
                if let Some(parent) = path.parent().map(Path::to_path_buf) {
                    self.open_tab(Location::Dir(parent));
                    self.tab_mut().select_after_load = Some(path);
                }
            }
            Command::UpdatePlugins => self.update_all_plugins(),
            Command::Attributes => self.open_attributes(),
            Command::UndoHistory => self.undo_history_open = true,
            Command::ClearHistory => self.clear_history(),
            Command::DuplicateTab => {
                let location = self.tab().location.clone();
                let view = self.tab().view;
                self.tabs.push(Tab::new(location, view));
                self.active = self.tabs.len() - 1;
                self.reload_current();
                self.sync_session_state();
                self.save_settings();
            }
            Command::ReopenClosedTab => {
                if let Some((location, view)) = self.closed_tabs.pop() {
                    self.tabs.push(Tab::new(location, view));
                    self.active = self.tabs.len() - 1;
                    self.reload_current();
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::NextTab => {
                if self.tabs.len() > 1 {
                    let next = (self.active + 1) % self.tabs.len();
                    self.handle(ctx, Command::SelectTab(next));
                }
            }
            Command::PrevTab => {
                if self.tabs.len() > 1 {
                    let prev = if self.active == 0 {
                        self.tabs.len() - 1
                    } else {
                        self.active - 1
                    };
                    self.handle(ctx, Command::SelectTab(prev));
                }
            }
            Command::OpenInNewTab(path) => self.open_tab(Location::Dir(path)),
            Command::OpenInNewWindow(path) => self.open_in_new_window(path),
            Command::OpenInTerminal(path) => self.open_in_terminal(path),
            Command::Eject(mount) => {
                let name = mount.display().to_string();
                self.last_eject = Some(mount.clone());
                self.leave_mount(&mount);
                if self.suppress_window_spawn {
                    return;
                }
                self.toasts.info(trf!("Ejecting {name}…", name = name));
                self.run_op(move || OpDone {
                    result: ferret_core::platform::eject(&mount)
                        .map(|()| trf!("{name} can be removed safely", name = name))
                        .map_err(|e| {
                            // Say who keeps it busy, so they can be closed.
                            let who = ferret_core::devices::describe_holders(&ferret_core::devices::holders(&mount));
                            if who.is_empty() {
                                trf!("Cannot eject {name}: {e}", name = name, e = e)
                            } else {
                                trf!(
                                    "Cannot eject {name}: {who}. Close them and try again.",
                                    name = name,
                                    who = who
                                )
                            }
                        }),
                    select: None,
                    rename: false,
                    undo: None,
                });
            }
            Command::ExtractHere => self.extract_here(),
            Command::ExtractTo => self.extract_to_prompt(),
            Command::CompressTo => self.open_compress(),
            Command::TestArchive => self.test_archives(),
            Command::ImageOp(op) => self.run_image_op(op),
            Command::ResizeImages => self.resize_images_prompt(),
            Command::ConvertImages => self.convert_images_prompt(),
            Command::Cleanup(tab) => self.open_cleanup(tab),
            Command::AutomationRules => self.open_rules(),
            Command::ConnectServer(profile) => self.open_connect(profile),
            Command::ConnectProfile(i) => {
                if let Some(p) = self.settings.remote_profiles.get(i).cloned() {
                    self.connect(p, None);
                }
            }
            Command::ConnectDiscovered(uri) => {
                self.open_connect(None);
                if let Some(d) = &mut self.remote.dialog {
                    d.profile = ferret_core::remote::Profile::parse(&uri).unwrap_or_default();
                    d.address = uri;
                }
            }
            Command::OpenDevice(uri, name) => self.connect_uri(uri, name, None),
            Command::DisconnectServer(uri) => self.disconnect(uri),
            Command::RemoveProfile(i) => self.remove_profile(i),
            Command::UsageReport => {
                if self.current_dir().is_some() {
                    self.usage.open = true;
                    if self.tab().view != ViewMode::Map {
                        self.handle(ctx, Command::SetView(ViewMode::Map));
                    }
                }
            }
            Command::ToggleGallery => {
                self.settings.gallery = !self.settings.gallery;
                if self.settings.gallery && self.tab().view != ViewMode::Grid {
                    self.handle(ctx, Command::SetView(ViewMode::Grid));
                }
                self.save_settings();
            }
            Command::CopyText(text) => {
                ctx.copy_text(text.clone());
                self.toasts.info(trf!("Copied {text}", text = text));
            }
            Command::CloseTab(i) => self.close_tab(ctx, i),
            Command::CloseCurrentTab => self.close_tab(ctx, self.active),
            Command::SelectTab(i) => {
                if i < self.tabs.len() {
                    self.active = i;
                    if self.tab().entries.is_empty() && self.tab().loading.is_none() {
                        self.reload_current();
                    }
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::SelectAll => self.tab_mut().select_all(),
            Command::NewFolder | Command::NewFile => {
                if self.current_dir().or_else(|| self.server_folder()).is_some() {
                    let folder = command == Command::NewFolder;
                    self.prompt = Some(Prompt {
                        kind: if folder {
                            PromptKind::NewFolder
                        } else {
                            PromptKind::NewFile
                        },
                        text: if folder {
                            tr("New Folder").into()
                        } else {
                            "New File.txt".into()
                        },
                        error: None,
                    });
                }
            }
            Command::SetLabel(label) => {
                let paths = self.tab().selected_paths();
                if !paths.is_empty() {
                    let before = paths
                        .iter()
                        .map(|p| (p.clone(), self.settings.file_labels.get(&*p.to_string_lossy()).cloned()))
                        .collect();
                    self.record_step(
                        Step::Label {
                            before,
                            after: label.clone(),
                        },
                        None,
                    );
                    ferret_core::labels::set(&mut self.settings.file_labels, &paths, label.as_deref());
                    self.save_settings();
                }
            }
            Command::SaveFilterAsCollection => {
                let query = self.tab().filter.trim().to_owned();
                if query.is_empty() {
                    self.toasts.info(tr(
                        "Type a filter first (for example: ext:pdf size:>1MB), then save it.",
                    ));
                } else {
                    let root = self.current_dir();
                    let name: String = query.chars().take(28).collect();
                    self.settings.collections.push(settings::Collection {
                        name: name.clone(),
                        query,
                        root,
                    });
                    self.save_settings();
                    self.toasts
                        .success(trf!("Saved smart collection \"{name}\"", name = name));
                }
            }
            Command::RunCollection(i) => {
                if let Some(c) = self.settings.collections.get(i).cloned() {
                    let root = c
                        .root
                        .clone()
                        .or_else(dirs::home_dir)
                        .unwrap_or_else(|| PathBuf::from("/"));
                    self.navigate(Location::Dir(root));
                    let hidden = self.settings.show_hidden;
                    let gitignore = self.settings.search_gitignore;
                    let waker = self.waker.clone();
                    let index = self.index_for(self.tab().location.dir());
                    let tab = self.tab_mut();
                    tab.filter = c.query.clone();
                    tab.start_search(c.query, hidden, gitignore, index, &waker);
                }
            }
            Command::RemoveCollection(i) => {
                if i < self.settings.collections.len() {
                    self.settings.collections.remove(i);
                    self.save_settings();
                }
            }
            Command::Undo => self.undo_last(),
            Command::UndoStep(step) => {
                if self.journal.undo.last() == Some(&*step) {
                    self.undo_last();
                } else {
                    self.toasts
                        .info(tr("Something else was done after it: use Edit › Undo History"));
                }
            }
            Command::Redo => self.redo_last(),
            Command::BatchRename => self.open_batch_rename(),
            Command::Rename if self.tab().selected.len() > 1 => self.open_batch_rename(),
            Command::Rename => {
                if let [entry] = self.tab().selected_entries().as_slice() {
                    let rename = Rename {
                        path: entry.path.clone(),
                        text: entry.name.clone(),
                        focus: true,
                    };
                    self.tab_mut().rename = Some(rename);
                }
            }
            Command::Copy | Command::Cut => {
                let paths = self.tab().selected_paths();
                if !paths.is_empty() {
                    let n = paths.len();
                    let cut = command == Command::Cut;
                    ctx.copy_text(paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n"));
                    self.clipboard = Some(Clip { paths, cut });
                    self.toasts.info(format!(
                        "{} {}",
                        if cut { tr("Cut") } else { tr("Copied") },
                        format::items(n as u64)
                    ));
                }
            }
            Command::Paste | Command::PasteInto(_) => {
                let target = match command {
                    Command::PasteInto(dir) => Some(dir),
                    _ => self.current_dir().or_else(|| self.server_folder()),
                };
                if let (Some(clip), Some(dest)) = (self.clipboard.clone(), target) {
                    let op = if clip.cut {
                        ferret_copy::Op::Move
                    } else {
                        ferret_copy::Op::Copy
                    };
                    if clip.cut {
                        self.clipboard = None;
                    }
                    self.start_copy(op, clip.paths, dest);
                }
            }
            Command::CopyTo | Command::MoveTo => {
                if !self.tab().selected.is_empty() {
                    let target = self.copy_target().unwrap_or_default();
                    self.prompt = Some(Prompt {
                        kind: if command == Command::CopyTo {
                            PromptKind::CopyTo
                        } else {
                            PromptKind::MoveTo
                        },
                        text: target.to_string_lossy().into_owned(),
                        error: None,
                    });
                }
            }
            Command::Trash => {
                let paths = self.tab().selected_paths();
                if !paths.is_empty() {
                    self.run_op(move || OpDone {
                        undo: Some(trash_step(&paths)),
                        result: {
                            // Measured first: the summary says how much space it was.
                            let bytes = ferret_core::cleanup::bytes_of(&paths, &worker::Cancel::new());
                            ops::trash(&paths)
                                .map(|()| {
                                    trf!(
                                        "Moved {x} ({size}) to the trash",
                                        x = format::items(paths.len() as u64),
                                        size = format::size(bytes)
                                    )
                                })
                                .map_err(|e| e.to_string())
                        },
                        select: None,
                        rename: false,
                    });
                }
            }
            Command::DeletePermanently => {
                let paths = self.tab().selected_paths();
                if !paths.is_empty() {
                    self.confirm_delete = Some(paths);
                }
            }
            Command::CopyPath => {
                let text = self
                    .tab()
                    .selected_paths()
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect::<Vec<_>>();
                if !text.is_empty() {
                    ctx.copy_text(text.join("\n"));
                    self.toasts.add(Toast::new(ToastKind::Success, tr("Path copied")));
                }
            }
            Command::ToggleFavorite(path) => {
                self.settings.toggle_favorite(&path);
                self.save_settings();
                if self.tab().location == Location::Starred {
                    self.reload_current();
                }
            }
            Command::TogglePinnedPlace(path) => {
                self.settings.toggle_pinned_place(&path);
                self.save_settings();
            }
            Command::MovePinnedPlace { path, delta } => {
                let defaults = self.default_place_paths();
                if self.settings.shift_place(&defaults, &path, delta) {
                    self.save_settings();
                }
            }
            Command::MoveFavorite { path, delta } => {
                if self.settings.shift_favorite(&path, delta) {
                    self.save_settings();
                    if self.tab().location == Location::Starred {
                        self.reload_current();
                    }
                }
            }
            Command::Details => {
                let target = self
                    .tab()
                    .selected_paths()
                    .first()
                    .cloned()
                    .or_else(|| self.current_dir());
                if let Some(path) = target {
                    self.details = Some(Details::open(path, self.waker.clone()));
                }
            }
            Command::SetView(mode) => {
                self.tab_mut().view = mode;
                // The map needs one level deeper of sizes.
                self.tab_mut().sized = false;
                if mode == ViewMode::Map {
                    self.anim.trigger_map_enter(ctx.input(|i| i.time));
                    return;
                }
                if let Some(dir) = self.current_dir() {
                    self.settings
                        .folder_views
                        .insert(dir.to_string_lossy().into_owned(), mode);
                }
                self.settings.view = mode;
                self.save_settings();
            }
            Command::ApplyViewToSubfolders => {
                if let Some(dir) = self.current_dir() {
                    let view = self.tab().view;
                    if view != ViewMode::Map {
                        self.settings.apply_view_to_subfolders(&dir, view);
                        self.save_settings();
                        self.toasts.info(trf!(
                            "This view applies to all subfolders of {path}",
                            path = dir.display()
                        ));
                    }
                }
            }
            Command::SortBy(key) => {
                let now = self.sort();
                let dir = if now.key == key && now.dir == SortDir::Asc {
                    SortDir::Desc
                } else {
                    SortDir::Asc
                };
                // A folder with its own order keeps the change to itself.
                let own = self
                    .current_dir()
                    .and_then(|d| self.settings.folder_sorts.get_mut(&*d.to_string_lossy()));
                match own {
                    Some(own) => *own = settings::FolderSort { key, dir },
                    None => {
                        self.settings.sort_key = key;
                        self.settings.sort_dir = dir;
                    }
                }
                self.resort_all();
                self.save_settings();
            }
            Command::ToggleHidden => {
                self.settings.show_hidden = !self.settings.show_hidden;
                self.save_settings();
                self.reload_all();
            }
            Command::HideSelection => {
                let paths = self.tab().selected_paths();
                self.handle(ctx, Command::SetHidden(paths, true));
            }
            Command::SetHidden(paths, hide) => self.set_hidden(paths, hide),
            Command::TogglePreview => {
                self.settings.show_preview = !self.settings.show_preview;
                // While split, this flag belongs to whichever pane is in front for this
                // call. Persisting it mid-swap would store the other pane's choice.
                if self.other.is_none() {
                    self.save_settings();
                }
            }
            Command::TogglePreviewLightbox => {
                if self.preview.lightbox_open {
                    self.close_lightbox();
                } else if self.preview.loaded.is_some() {
                    self.preview.lightbox_open = true;
                }
            }
            Command::ToggleSidebar => {
                self.sidebar = !self.sidebar;
                self.sync_session_state();
                self.save_settings();
            }
            Command::ToggleSplit => self.toggle_split(),
            Command::FocusOtherPane => self.focus_other(),
            Command::AnalyzeUsage(path) => {
                let selected_dir = self
                    .tab()
                    .selected_entries()
                    .first()
                    .filter(|e| e.is_dir())
                    .map(|e| e.path.clone());
                if let Some(dir) = path.or(selected_dir).or_else(|| self.current_dir()) {
                    self.open_tab(Location::Dir(dir));
                    self.tab_mut().view = ViewMode::Map;
                    self.sync_session_state();
                    self.save_settings();
                    self.anim.trigger_map_enter(ctx.input(|i| i.time));
                }
            }
            Command::Rescan => {
                if let Some(dir) = self.current_dir() {
                    let depth = if self.tab().view == ViewMode::Map { 4 } else { 1 };
                    self.sizes.measure(&dir, depth, true);
                }
            }
            Command::ZoomIn => self.set_ui_scale(ctx, step_scale(self.settings.ui_scale, 1)),
            Command::ZoomOut => self.set_ui_scale(ctx, step_scale(self.settings.ui_scale, -1)),
            Command::ZoomReset => self.set_ui_scale(ctx, 100),
            Command::CommandPalette => {
                self.palette_open = !self.palette_open;
                if self.palette_open {
                    self.palette_query.clear();
                    self.palette_selected = 0;
                }
            }
            Command::OpenMarketplace => {
                self.settings_open = true;
                self.settings_page = SettingsPage::Plugins;
                self.plugin_catalog.tab = plugins::PluginTab::Marketplace;
                if !self.plugin_catalog.fetched_once && !self.plugin_catalog.loading && !self.suppress_window_spawn {
                    self.refresh_plugin_catalog();
                }
            }
            Command::Settings => self.settings_open = true,
            Command::CheckUpdates => self.check_for_updates(),
            Command::CustomizeToolbar => {
                self.settings_open = true;
                self.settings.advanced_settings = true;
                self.find_setting(&ctx.clone(), SettingsPage::General, "Toolbar");
            }
            Command::ToggleFoldersFirst => {
                self.settings.folders_first = !self.settings.folders_first;
                self.resort_all();
                self.save_settings();
            }
            Command::ResetColumns => {
                if let Some(dir) = self.current_dir() {
                    self.settings.folder_columns.remove(&*dir.to_string_lossy());
                }
                self.settings.list_columns = settings::DEFAULT_LIST_COLUMNS;
                self.save_settings();
            }
            Command::ToggleSection(id) => {
                if !self.settings.collapsed_sections.remove(id) {
                    self.settings.collapsed_sections.insert(id.to_owned());
                }
                self.save_settings();
            }
            Command::MoveSection { id, delta } => {
                self.settings.move_section(id, delta);
                self.save_settings();
            }
            Command::ToggleSidebarSection(id) => {
                let sec = &mut self.settings.sidebar_sections;
                match id {
                    "starred" => sec.starred = !sec.starred,
                    "frequent" => sec.frequent = !sec.frequent,
                    _ => sec.devices = !sec.devices,
                }
                self.save_settings();
            }
            Command::ToggleStatusItem(id) => {
                let sb = &mut self.settings.status_bar;
                let item = match id {
                    "items" => &mut sb.item_count,
                    "selection" => &mut sb.selection,
                    "free" => &mut sb.free_space,
                    "clipboard" => &mut sb.clipboard,
                    "transfers" => &mut sb.transfers,
                    _ => &mut sb.hints,
                };
                *item = !*item;
                self.save_settings();
            }
            Command::PlaceIcon(path) => self.icon_picker = Some((path, String::new())),
            Command::ApplyWorkspace(w) => self.apply_workspace(ctx, &w),
            Command::SaveWorkspace => self.ask(PromptKind::SaveWorkspace, tr("My layout").into()),
            Command::Welcome => self.welcome_step = Some(0),
            Command::Guide => self.guide_open = Some(crate::help::Guide::default()),
            Command::WhatsNew => {
                self.guide_open = Some(crate::help::Guide::at(Some(crate::help::WHATS_NEW)));
            }
            Command::Feedback => self.feedback = Some(String::new()),
            Command::Diagnostics => self.diagnostics = Some(self.diagnostics_report()),
            Command::ExportSettings => self.ask_file(PromptKind::ExportSettings, "ferret-settings.toml"),
            Command::ImportSettings => self.ask_file(PromptKind::ImportSettings, "ferret-settings.toml"),
            Command::ExportKeys => self.ask_file(PromptKind::ExportKeys, "keybindings.toml"),
            Command::ImportKeys => self.ask_file(PromptKind::ImportKeys, "keybindings.toml"),
            Command::CheatSheet => self.cheat_sheet_open = true,
            Command::About => self.about_open = true,
            Command::RunPluginAction { plugin, action } => self.run_plugin_action(&plugin, &action),
            Command::RunPluginOn(pending) => self.start_plugin(*pending),
            Command::Quit => {
                self.sync_session_state();
                self.save_settings();
                apply_window_action(ctx, WindowAction::Close);
            }
        }
    }

    /// Selects, in this tab, what differs from the next tab's folder: files only here,
    /// newer here, or of a different size. The toast tells what was found.
    fn compare_with_next_tab(&mut self) {
        use ferret_core::compare::{Diff, compare};
        if self.tabs.len() < 2 {
            self.toasts.info(tr("Open a second tab to compare folders."));
            return;
        }
        let other = (self.active + 1) % self.tabs.len();
        let diffs = compare(&self.tabs[self.active].entries, &self.tabs[other].entries);
        let count = |d: Diff| diffs.iter().filter(|(_, x)| *x == d).count();
        let (only_here, only_there) = (count(Diff::OnlyLeft), count(Diff::OnlyRight));
        let (newer, older, size) = (
            count(Diff::LeftNewer),
            count(Diff::RightNewer),
            count(Diff::SizeDiffers),
        );
        let here: std::collections::BTreeSet<&str> = diffs
            .iter()
            .filter(|(_, d)| matches!(d, Diff::OnlyLeft | Diff::LeftNewer | Diff::SizeDiffers))
            .map(|(n, _)| n.as_str())
            .collect();
        let selected: std::collections::BTreeSet<PathBuf> = self.tabs[self.active]
            .entries
            .iter()
            .filter(|e| here.contains(e.name.as_str()))
            .map(|e| e.path.clone())
            .collect();
        self.tabs[self.active].selected = selected;
        self.toasts.info(trf!("Compared with tab {x}: {only_here} only here, {only_there} only there, {newer} newer here, {older} newer there, {size} different size", x = other + 1, only_here = only_here, only_there = only_there, newer = newer, older = older, size = size));
    }

    pub(crate) fn resort_all(&mut self) {
        let settings = &self.settings;
        let other = self.other.iter_mut().flat_map(|s| s.tabs.iter_mut());
        for tab in self.tabs.iter_mut().chain(other) {
            tab.resort(settings.sort_for(tab.location.dir()));
        }
    }

    pub(crate) fn open_tab(&mut self, location: Location) {
        let location = location.resolved(&self.tab().location);
        let view = location
            .dir()
            .map(|d| self.settings.view_for(d))
            .unwrap_or(self.settings.view);
        self.tabs.push(Tab::new(location, view));
        self.active = self.tabs.len() - 1;
        self.reload_current();
        self.sync_session_state();
        self.save_settings();
    }

    fn close_tab(&mut self, ctx: &egui::Context, i: usize) {
        if self.tabs.len() <= 1 {
            self.sync_session_state();
            self.save_settings();
            apply_window_action(ctx, WindowAction::Close);
            return;
        }
        if self.tabs.get(i).is_some_and(|t| t.pinned) {
            self.toasts.info(tr("This tab is pinned. Unpin it to close it."));
            return;
        }
        if i < self.tabs.len() {
            let removed = self.tabs.remove(i);
            self.closed_tabs.push((removed.location, removed.view));
            if self.closed_tabs.len() > 16 {
                self.closed_tabs.remove(0);
            }
            if self.active >= self.tabs.len() || self.active > i {
                self.active = self.active.saturating_sub(1);
            }
            self.sync_session_state();
            self.save_settings();
        }
    }

    /// Opens a folder in place or a file with its default application. The kind comes
    /// from the listing, so no file-system call happens here.
    pub fn open(&mut self, path: PathBuf) {
        let is_dir = self.tab().shown().iter().find(|e| e.path == path).map(|e| e.is_dir());
        if let Some((archive, _)) = self.tab().location.archive() {
            let archive = archive.to_path_buf();
            let inner = crate::tab::archive_inner(&archive, &path).unwrap_or_default();
            if is_dir == Some(true) {
                self.navigate(Location::Archive(archive, inner));
            } else {
                self.open_archive_entry(archive, inner);
            }
            return;
        }
        if self.tab().location.server().is_some() && is_dir != Some(true) {
            self.open_from_server(&path);
        } else if is_dir == Some(true) {
            self.navigate(Location::Dir(path));
        } else if self.open_here(&path) {
            self.remember_file(&path);
        } else if self.settings.browse_archives && ferret_core::archive::browse_as_folder(&path) {
            // Archives open like folders (read-only); "Open with Default App" still works.
            self.navigate(Location::Archive(path, String::new()));
        } else {
            self.open_default(&path);
        }
    }

    pub fn open_default(&mut self, path: &Path) {
        if self.open_from_server(path) {
            return;
        }
        self.remember_file(path);
        let path = path.to_path_buf();
        self.run_op(move || OpDone {
            result: open::that_detached(&path)
                .map(|()| String::new())
                .map_err(|e| format!("{}: {e}", path.display())),
            select: None,
            rename: false,
            undo: None,
        });
    }

    pub(crate) fn open_in_new_window(&mut self, path: PathBuf) {
        self.last_window_launch = Some(path.clone());
        if self.suppress_window_spawn {
            return;
        }
        let result = std::env::current_exe()
            .and_then(|exe| std::process::Command::new(exe).arg(&path).spawn())
            .map(|_| ());
        if let Err(e) = result {
            self.toasts.error(trf!("Cannot open new window: {e}", e = e));
        }
    }

    fn open_in_terminal(&mut self, path: Option<PathBuf>) {
        let Some(dir) = path.or_else(|| self.current_dir()) else {
            return;
        };
        self.last_terminal_launch = Some(dir.clone());
        if self.suppress_window_spawn {
            return;
        }
        self.run_op(move || OpDone {
            result: ferret_core::platform::open_in_terminal(&dir)
                .map(|()| String::new())
                .map_err(|e| trf!("Cannot open terminal: {e}", e = e)),
            select: None,
            rename: false,
            undo: None,
        });
    }

    pub fn submit_prompt(&mut self) {
        let Some(prompt) = self.prompt.take() else { return };
        match prompt.kind {
            PromptKind::ExtractTo => return self.submit_extract_to(&prompt.text),
            PromptKind::ArchivePassword => return self.submit_archive_password(prompt.text),
            PromptKind::ResizeImages => return self.submit_resize(&prompt.text),
            PromptKind::ConvertImages => return self.submit_convert(&prompt.text),
            PromptKind::SaveWorkspace
            | PromptKind::ExportSettings
            | PromptKind::ImportSettings
            | PromptKind::ExportKeys
            | PromptKind::ImportKeys => return self.submit_preferences(prompt),
            _ => {}
        }
        let text = prompt.text.trim().to_owned();
        let Some(dir) = self.current_dir().or_else(|| self.server_folder()) else {
            return;
        };
        match prompt.kind {
            PromptKind::NewFolder | PromptKind::NewFile if self.tab().location.server().is_some() => {
                self.make_on_server(text, prompt.kind == PromptKind::NewFolder);
            }
            PromptKind::NewFolder | PromptKind::NewFile => {
                let folder = prompt.kind == PromptKind::NewFolder;
                self.run_op(move || {
                    let made = if folder {
                        ops::create_dir(&dir, &text)
                    } else {
                        ops::create_file(&dir, &text)
                    };
                    match made {
                        Ok(path) => OpDone {
                            result: Ok(String::new()),
                            undo: Some(Step::Create {
                                paths: vec![path.clone()],
                            }),
                            select: Some(path),
                            rename: false,
                        },
                        Err(e) => OpDone {
                            result: Err(e.to_string()),
                            select: None,
                            rename: false,
                            undo: None,
                        },
                    }
                });
            }
            _ => {
                let dest = PathBuf::from(&text);
                let server = ferret_core::net_client::split(&dest)
                    .is_some_and(|(base, _)| ferret_core::net_client::connected().contains(&base));
                if !dest.is_dir() && !server {
                    self.prompt = Some(Prompt {
                        error: Some(tr("Not a folder").into()),
                        ..prompt
                    });
                    return;
                }
                let op = if prompt.kind == PromptKind::CopyTo {
                    ferret_copy::Op::Copy
                } else {
                    ferret_copy::Op::Move
                };
                let sources = self.tab().selected_paths();
                self.start_copy(op, sources, dest);
            }
        }
    }

    pub fn commit_rename(&mut self) {
        let Some(rename) = self.tab_mut().rename.take() else {
            return;
        };
        let current = rename
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if rename.text.trim() == current || rename.text.trim().is_empty() {
            return;
        }
        if self.rename_on_server(&rename.path, &rename.text) {
            return;
        }
        // A rename is one metadata call: done here so it can be recorded for undo.
        match ops::rename(&rename.path, &rename.text) {
            Ok(path) => {
                self.follow_move(&rename.path, &path);
                self.record_step(
                    Step::Rename {
                        pairs: vec![(rename.path.clone(), path.clone())],
                    },
                    None,
                );
                self.tab_mut().select_after_load = Some(path);
                self.reload_current();
            }
            Err(e) => {
                self.toasts.error(e.to_string());
            }
        }
    }

    pub fn delete_permanently(&mut self, paths: Vec<PathBuf>) {
        if self.delete_on_server(&paths) {
            return;
        }
        self.run_op(move || OpDone {
            result: ops::delete_permanently(&paths)
                .map(|()| trf!("Deleted {x}", x = format::items(paths.len() as u64)))
                .map_err(|e| e.to_string()),
            select: None,
            rename: false,
            undo: None,
        });
    }

    /// Drains every worker. Called once per frame from `logic`.
    fn poll_workers(&mut self, ctx: &egui::Context) {
        let (sizes_changed, measured) = self.sizes.poll();
        poll_listings(&mut self.tabs, &self.settings, &self.sizes, sizes_changed, &measured);
        if let Some(side) = &mut self.other {
            poll_listings(&mut side.tabs, &self.settings, &self.sizes, sizes_changed, &measured);
        }
        // Measure the folders of the tab in front once its listing is in.
        let map = self.tab().view == ViewMode::Map;
        let tab = &self.tabs[self.active];
        if !tab.sized
            && tab.loading.is_none()
            && let Some(dir) = tab.location.dir().map(Path::to_path_buf)
        {
            self.sizes.measure(&dir, if map { 4 } else { 1 }, false);
            self.tabs[self.active].sized = true;
        }
        if self.sizes.busy() {
            // The loading dots move.
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        if let Some(job) = &self.volumes_job
            && let Some(v) = job.drain().pop()
        {
            self.volumes = v;
            self.volumes_job = None;
        }
        while let Ok(v) = self.volume_changes.try_recv() {
            let old = std::mem::replace(&mut self.volumes, v);
            let new = self.volumes.clone();
            self.announce_plugged(&old, &new);
        }
        self.poll_archives();
        self.poll_image_jobs();
        self.poll_usage();
        self.poll_cleanup();
        self.poll_remote();
        self.poll_batch();
        self.poll_undo();
        self.poll_sync();
        self.poll_look(ctx);
        self.poll_index();
        self.poll_player();
        self.poll_windows(ctx);
        self.poll_attributes();
        self.poll_widgets();
        self.poll_automation();
        if let Some(job) = &self.device_info_job
            && let Some(info) = job.drain().pop()
        {
            self.device_info = Some(info);
            self.device_info_job = None;
        }
        if !std::mem::replace(&mut self.reminded, true) {
            self.cleanup_reminder();
        }
        self.watch_current_dir();
        if let Some(job) = &self.mount_job
            && let Some(result) = job.drain().pop()
        {
            self.mount_job = None;
            match result {
                Ok(at) => {
                    self.navigate(Location::Dir(at));
                    self.refresh_volumes();
                }
                Err(e) => {
                    self.toasts.error(e);
                }
            }
        }
        let mut finished = Vec::new();
        self.op_jobs.retain(|job| {
            let msgs = job.drain();
            let done = !msgs.is_empty();
            finished.extend(msgs);
            !done
        });
        let any_op = !finished.is_empty();
        for done in finished {
            if let Some(path) = done.select {
                self.anim.pulse_row(path.clone(), ctx.input(|i| i.time));
                let tab = self.tab_mut();
                tab.select_after_load = Some(path.clone());
                if done.rename {
                    let text = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    tab.rename = Some(Rename {
                        path,
                        text,
                        focus: true,
                    });
                }
            }
            match (done.undo, done.result) {
                (Some(step), Ok(message)) => {
                    // A new item is in sight, selected: no message needed.
                    self.record_step(step, (!message.is_empty()).then_some(message));
                }
                (_, result) => self.toast_result(result),
            }
        }
        if any_op {
            self.sizes.forget();
            self.reload_all();
        }
        // Copy jobs: reload the folders when one finishes.
        let mut copy_finished = false;
        let mut steps = Vec::new();
        for copy in &mut self.copies {
            if copy.poll() {
                copy_finished = true;
                steps.extend(copy.undo_step());
            }
        }
        for step in steps {
            if let Step::Move { pairs } = &step {
                for (from, to) in pairs {
                    self.follow_move(from, to);
                }
            }
            let message = step.describe();
            self.record_step(step, Some(message));
        }
        if copy_finished {
            self.sizes.forget();
            self.reload_all();
            self.refresh_volumes();
        }
        self.preview_poll(ctx);
        if let Some(details) = &mut self.details {
            details.poll();
        }
        self.thumbs.poll(ctx);
        self.poll_plugins();
        self.poll_marks(ctx);
        self.poll_plugin_catalog();
        self.poll_updates(ctx);
        if self.theme_changes.try_recv().is_ok() {
            let dir = self.themes_dir();
            let (themes, errors) = themes::load_all(dir.as_deref());
            self.custom_themes = themes;
            for e in &errors {
                self.toasts.warning(trf!("Theme: {e}", e = e));
            }
            self.theme_errors = errors;
            self.apply_appearance(ctx);
        }
    }

    /// Ctrl+V: our own clipboard when the system text is what we put there; otherwise
    /// paths copied by another file manager (`x-special/gnome-copied-files`, `file://`
    /// URIs, or plain absolute paths, one per line).
    pub fn paste_text(&mut self, ctx: &egui::Context, text: &str) {
        let ours = self.clipboard.as_ref().map(|c| {
            c.paths
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\n")
        });
        if self.clipboard.is_some() && (ours.as_deref() == Some(text.trim()) || text.trim().is_empty()) {
            self.handle(ctx, Command::Paste);
            return;
        }
        if let Some(clip) = parse_clipboard_paths(text) {
            self.clipboard = Some(clip);
            self.handle(ctx, Command::Paste);
        } else if self.clipboard.is_some() {
            self.handle(ctx, Command::Paste);
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        // While Settings › Shortcuts waits for a new key, the key belongs to it alone:
        // take it out of the input so neither the dialog (Esc) nor anything else sees it.
        let capture_id = egui::Id::unique("shortcut-capture");
        if self.settings_open && ctx.data(|d| d.get_temp::<String>(capture_id)).is_some() {
            let pressed = ctx.input_mut(|i| {
                let key = i.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                });
                i.events
                    .retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
                if let Some((key, _)) = key {
                    i.keys_down.remove(&key);
                }
                key
            });
            if let Some(pressed) = pressed {
                ctx.data_mut(|d| d.insert_temp(capture_id.with("key"), pressed));
            }
            return;
        }
        if self.lightbox_keys(ctx) {
            return;
        }
        let modal =
            self.prompt.is_some() || self.confirm_delete.is_some() || self.settings_open || self.details.is_some();
        if modal {
            return;
        }
        if let Some(command) = self.global_keys.command_cloned(ctx) {
            self.handle(ctx, command);
            return;
        }
        // Escape pauses what is playing in the previewer. Menus and text fields go first.
        if self.playback.is_playing()
            && !ctx.egui_wants_keyboard_input()
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.pause_player();
            return;
        }
        // Mouse side buttons: back / forward, like every file manager.
        let (back, forward) = ctx.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Extra1),
                i.pointer.button_pressed(egui::PointerButton::Extra2),
            )
        });
        if back {
            self.handle(ctx, Command::Back);
        }
        if forward {
            self.handle(ctx, Command::Forward);
        }
        if ctx.egui_wants_keyboard_input() || self.tab().rename.is_some() {
            return;
        }
        // egui-winit turns Ctrl+C / Ctrl+X / Ctrl+V into clipboard events, not key presses.
        let clip_events: Vec<egui::Event> = ctx.input(|i| {
            i.events
                .iter()
                .filter(|e| matches!(e, egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)))
                .cloned()
                .collect()
        });
        for event in clip_events {
            match event {
                egui::Event::Copy => self.handle(ctx, Command::Copy),
                egui::Event::Cut => self.handle(ctx, Command::Cut),
                egui::Event::Paste(text) => self.paste_text(ctx, &text),
                _ => {}
            }
        }
        if self.typing(ctx) {
            return;
        }
        if let Some(command) = self.list_keys.command_cloned(ctx) {
            // Backspace goes where the user expects it: up, or back.
            let backspace = command == Command::Up && ctx.input(|i| i.keys_down.contains(&egui::Key::Backspace));
            let command = if backspace && self.settings.backspace_back {
                Command::Back
            } else {
                command
            };
            self.handle(ctx, command);
            return;
        }
        let open_menu =
            ctx.input(|i| i.key_pressed(egui::Key::Menu) || (i.key_pressed(egui::Key::F10) && i.modifiers.shift));
        if open_menu {
            self.context_target = self.tab().selected_paths().into_iter().next();
        }
        let (up, down, home, end, pgup, pgdn, shift) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::Home),
                i.key_pressed(egui::Key::End),
                i.key_pressed(egui::Key::PageUp),
                i.key_pressed(egui::Key::PageDown),
                i.modifiers.shift,
            )
        });
        let grid = self.tab().view == ViewMode::Grid;
        let (left, right) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
            )
        });
        let step: isize = if grid {
            crate::views::grid_columns(ctx).max(1) as isize
        } else {
            1
        };
        let tab = self.tab_mut();
        if up {
            tab.move_cursor(-step, shift);
        } else if down {
            tab.move_cursor(step, shift);
        } else if grid && left {
            tab.move_cursor(-1, shift);
        } else if grid && right {
            tab.move_cursor(1, shift);
        } else if home {
            tab.move_cursor(-isize::MAX / 2, shift);
        } else if end {
            tab.move_cursor(isize::MAX / 2, shift);
        } else if pgup {
            tab.move_cursor(-20, shift);
        } else if pgdn {
            tab.move_cursor(20, shift);
        }
    }
}

/// Parses file paths from clipboard text. `None` when it holds no absolute path.
pub fn parse_clipboard_paths(text: &str) -> Option<Clip> {
    let mut cut = false;
    let mut paths = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match line {
            "x-special/gnome-copied-files" | "copy" => {}
            "cut" => cut = true,
            _ => {
                let raw = match line.strip_prefix("file://") {
                    Some(rest) => ferret_core::places::percent_decode(rest),
                    None => line.to_owned(),
                };
                let path = PathBuf::from(raw);
                if !path.is_absolute() {
                    return None;
                }
                paths.push(path);
            }
        }
    }
    (!paths.is_empty()).then_some(Clip { paths, cut })
}

fn suppressed_hand_key() -> egui::Id {
    egui::Id::unique("ferret-suppress-pointing-hand")
}

/// Keeps the default arrow cursor over a clickable background region.
pub fn suppress_pointing_hand(ctx: &egui::Context, id: egui::Id) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<egui::Id>>(suppressed_hand_key())
            .push(id);
    });
}

/// Buttons and links show a hand cursor. Rows that can also be dragged (files, tabs)
/// keep the arrow unless they opt in, and text fields keep their own cursor.
fn pointing_hand_on_clickables(ctx: &egui::Context) {
    let suppressed: Vec<egui::Id> = ctx.data_mut(|d| {
        let list = d.get_temp_mut_or_default::<Vec<egui::Id>>(suppressed_hand_key());
        std::mem::take(list)
    });
    if ctx.output(|o| o.cursor_icon) != egui::CursorIcon::Default {
        return;
    }
    let hovered: Vec<egui::Id> = ctx.interaction_snapshot(|s| s.hovered.iter().copied().collect());
    let clickable = hovered.into_iter().any(|id| {
        !suppressed.contains(&id)
            && ctx
                .read_response(id)
                .is_some_and(|r| r.sense.senses_click() && !r.sense.senses_drag() && r.enabled())
    });
    if clickable {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::preview::forget_server_copy();
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.theme.sync_system(ctx) {
            crate::fonts::snap_text_styles(ctx);
        } else {
            crate::fonts::snap_if_scale_changed(ctx);
        }
        self.poll_workers(ctx);
        self.dnd.poll_remote();
        self.keyboard(ctx);
        self.preview_follow_selection();
        self.sync_window_geometry(ctx);
        self.sync_labels();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.dnd.begin_frame(&ctx);
        for command in show_workbench(ui, self) {
            self.handle(&ctx, command);
        }
        pointing_hand_on_clickables(&ctx);
        // A theme dropped while looking at the settings is installed, not moved.
        let theme =
            |e: &mut crate::dnd::PendingExternal| e.paths.iter().any(|p| p.extension().is_some_and(|x| x == "toml"));
        if self.settings_open
            && let Some(ext) = self.dnd.pending_external.take_if(theme)
        {
            self.install_theme_files(&ctx, &ext.paths);
        }
        if let Some(completed) = self.dnd.finish_frame(&ctx, Some(frame), self.current_dir()) {
            self.execute_drop(completed);
        }
        if !crisol::is_maximized(&ctx) {
            let t = crisol::theme::current(&ctx);
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                ui.scope_id().with("window-border"),
            ));
            painter.rect_stroke(
                ctx.content_rect(),
                egui::CornerRadius::ZERO,
                egui::Stroke::new(1.0, t.border),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.theme.clear_color()
    }
}

impl WorkbenchApp for App {
    type Command = Command;

    fn sidebar_visible(&self) -> bool {
        self.sidebar
    }
    fn sidebar_width(&self) -> f32 {
        self.settings.sidebar_width_f32()
    }
    fn tab_strip_visible(&self) -> bool {
        true
    }
    fn status_bar_visible(&self) -> bool {
        true
    }
    fn right_panel_visible(&self) -> bool {
        // A split puts each preview inside its own column. The shared right panel
        // would be driven by both toolbars at once.
        if self.other.is_some() {
            return false;
        }
        self.settings.show_preview || (self.tab().location == Location::MyPc && self.selected_device.is_some())
    }
    fn right_panel_width(&self) -> f32 {
        self.settings.preview_width_f32()
    }
    fn title_bar(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        self.ui_title_bar(ui)
    }
    fn sidebar(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        crate::fonts::area(ui, self.settings.sidebar_text, |ui| self.ui_sidebar(ui))
    }
    fn tab_strip(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        self.ui_tab_strip(ui)
    }
    fn central(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        crate::fonts::area(ui, self.settings.list_text, |ui| self.ui_central(ui))
    }
    fn right_panel(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        crate::fonts::area(ui, self.settings.preview_text, |ui| self.ui_preview(ui))
    }
    fn status_bar(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        self.ui_status_bar(ui)
    }
    fn overlays(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        self.ui_overlays(ui)
    }
}

/// The offered interface scale `direction` steps away from `current` (which need not be
/// one of the offered ones), held at both ends.
pub fn step_scale(current: u16, direction: i8) -> u16 {
    let scales = ferret_core::settings::UI_SCALES;
    if direction > 0 {
        scales
            .iter()
            .copied()
            .find(|&s| s > current)
            .unwrap_or(scales[scales.len() - 1])
    } else {
        scales.iter().rev().copied().find(|&s| s < current).unwrap_or(scales[0])
    }
}

/// Polls mounted volumes every 2 seconds in the background and wakes the UI whenever a
/// device is mounted or unmounted.
fn watch_volumes(enabled: bool, waker: Waker) -> Receiver<Vec<Volume>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    if !enabled {
        return rx;
    }
    let spawned = std::thread::Builder::new()
        .name("ferret-volumes".into())
        .spawn(move || {
            let key = |volumes: &[Volume]| -> Vec<(PathBuf, String, String, bool)> {
                volumes
                    .iter()
                    .map(|v| (v.mount.clone(), v.label.clone(), v.fs_type.clone(), v.unmounted))
                    .collect()
            };
            let mut last = key(&places::volumes());
            loop {
                // A plugged-in device shows up within a second.
                std::thread::sleep(std::time::Duration::from_secs(1));
                let now = places::volumes();
                let now_key = key(&now);
                if now_key != last {
                    last = now_key;
                    match tx.try_send(now) {
                        Ok(()) => waker(),
                        Err(crossbeam_channel::TrySendError::Full(_)) => {}
                        Err(crossbeam_channel::TrySendError::Disconnected(_)) => break,
                    }
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("volume watcher not started: {e}");
    }
    rx
}

/// The journal entry of moving `paths` to the trash now.
fn trash_step(paths: &[PathBuf]) -> Step {
    Step::Trash {
        paths: paths.to_vec(),
        at: crate::undo_ui::unix_now() as i64,
    }
}

/// Lists a tab's location again, in the order its folder has.
fn reload_tab(tab: &mut Tab, settings: &Settings, history: &History, waker: &Waker) {
    let sort = settings.sort_for(tab.location.dir());
    let listed = match tab.location {
        Location::Starred => settings.favorites.clone(),
        Location::Recent => history.recent_files(),
        _ => Vec::new(),
    };
    tab.reload(settings.show_hidden, &listed, sort, waker);
}

/// Applies finished listings to every tab of one pane, including the one that is not focused.
fn poll_listings(
    tabs: &mut [Tab],
    settings: &Settings,
    sizes: &crate::sizes::Sizes,
    sizes_changed: bool,
    measured: &[PathBuf],
) {
    for tab in tabs {
        let sort = settings.sort_for(tab.location.dir());
        let loaded = tab.poll(sort);
        if loaded || sizes_changed {
            fill_totals(tab, sizes);
        }
        let finished = tab.location.dir().is_some_and(|d| measured.iter().any(|m| m == d));
        if sort.key == SortKey::Size && (finished || (loaded && !sizes.is_measuring_dir(tab))) {
            tab.resort(sort);
        }
    }
}

/// Puts the known folder sizes into a tab's entries (for the size column and sorting).
fn fill_totals(tab: &mut Tab, sizes: &crate::sizes::Sizes) {
    for entry in &mut tab.entries {
        if entry.is_dir() {
            entry.total = sizes.totals(&entry.path).map(|t| t.bytes);
        }
    }
}
