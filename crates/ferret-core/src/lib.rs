//! Ferret's file-system core. Nothing here knows about the UI: every function is either
//! cheap and pure (sorting, filtering, formatting) or meant to run on a worker thread
//! (listing, search, sizes, hashes, previews), reporting through channels.

pub mod admin;
pub mod archive;
pub mod attributes;
pub mod cleanup;
pub mod cloud;
pub mod compare;
#[cfg(target_os = "linux")]
pub mod dbus;
pub mod default_manager;
pub mod desktop;
pub mod devices;
pub mod diff;
pub mod dirsize;
pub mod drawer;
pub mod drive_tools;
pub mod dupes;
pub mod entry;
pub mod error;
pub mod facts;
pub mod firewall;
pub mod fold;
pub mod format;
pub mod group;
pub mod hidden;
pub mod history;
pub mod i18n;
#[cfg(target_os = "linux")]
pub mod icon_theme;
pub mod image_ops;
pub mod index;
#[cfg(target_os = "linux")]
pub mod kio;
pub mod labels;
pub mod links;
pub mod live;
pub mod media;
pub mod net_client;
pub mod network_drives;
pub mod ops;
pub mod os_servers;
pub mod phones;
pub mod photos;
pub mod places;
pub mod platform;
pub mod player;
pub mod presets;
pub mod preview;
pub mod props;
pub mod query;
pub mod reach;
pub mod remote;
pub mod rename;
pub mod rules;
pub mod scene;
pub mod search;
pub mod secrets;
pub mod settings;
pub mod shortcut;
#[cfg(target_os = "linux")]
pub mod show_items;
pub mod templates;
pub mod terminals;
pub mod theme_file;
pub mod thumbcache;
pub mod treemap;
pub mod undo;
pub mod usage;
pub mod usage_chart;
pub mod watch;
pub mod worker;
pub mod wsd;

pub use entry::{Entry, EntryKind, SortDir, SortKey, filter_entries, list_dir, sort_entries};
pub use error::{Error, Result};
