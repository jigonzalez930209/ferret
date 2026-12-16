//! Ferret: a native file explorer on crisol. The UI layer only; the file system,
//! copier and plugins live in `ferret-core`, `ferret-copy` and `ferret-plugins`.
pub mod anim;
pub mod app;
pub mod archive_ui;
pub mod automation_ui;
pub mod batch_rename;
pub mod chrome;
pub mod cleanup_ui;
pub mod columns;
pub mod commands;
pub mod copier;
pub mod details;
pub mod dnd;
pub mod fonts;
pub mod lightbox;
pub mod map;
pub mod media_ui;
pub mod menu;
pub mod mypc;
pub mod overlays;
pub mod plugin_v2;
pub mod plugins;
pub mod preview;
pub mod preview_tools;
pub mod remote_ui;
pub mod settings_ui;
pub mod sizes;
pub mod tab;
pub mod theme_editor;
pub mod themes;
pub mod thumbs;
pub mod update_ui;
pub mod updater;
pub mod usage_ui;
pub mod views;

pub use app::App;
