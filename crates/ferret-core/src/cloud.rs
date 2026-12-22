//! Files kept by a cloud service: whether each is on this computer or only online.
use crate::i18n::tr;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Only online: opening it downloads it.
    Online,
    /// Here and online.
    Here,
    /// Here, and asked to stay here always.
    Kept,
    /// Two versions that the service could not join.
    Conflict,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Online => tr("Only online"),
            Self::Here => tr("On this computer"),
            Self::Kept => tr("Always on this computer"),
            Self::Conflict => tr("Conflicting copy"),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Online => "cloud",
            Self::Here => "circle-check",
            Self::Kept => "pin",
            Self::Conflict => "triangle-alert",
        }
    }
}

/// Folders kept in sync on this computer, and the service of each.
pub fn roots() -> &'static [(PathBuf, &'static str)] {
    static ROOTS: OnceLock<Vec<(PathBuf, &'static str)>> = OnceLock::new();
    ROOTS.get_or_init(find_roots)
}

fn find_roots() -> Vec<(PathBuf, &'static str)> {
    let mut all: Vec<(PathBuf, &'static str)> = Vec::new();
    let mut add = |path: PathBuf, name| {
        if path.is_dir() && !all.iter().any(|(p, _)| *p == path) {
            all.push((path, name));
        }
    };
    if cfg!(windows) {
        for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
            if let Some(path) = std::env::var_os(var) {
                add(path.into(), "OneDrive");
            }
        }
    }
    let home = dirs::home_dir().unwrap_or_default();
    let info = [
        Some(home.join(".dropbox/info.json")),
        dirs::config_dir().map(|d| d.join("Dropbox/info.json")),
        dirs::data_local_dir().map(|d| d.join("Dropbox/info.json")),
    ];
    for file in info.into_iter().flatten() {
        for path in dropbox_folders(&std::fs::read_to_string(file).unwrap_or_default()) {
            add(path, "Dropbox");
        }
    }
    let config = dirs::config_dir().unwrap_or_default().join("Nextcloud/nextcloud.cfg");
    for path in nextcloud_folders(&std::fs::read_to_string(config).unwrap_or_default()) {
        add(path, "Nextcloud");
    }
    if cfg!(target_os = "macos") {
        add(
            home.join("Library/Mobile Documents/com~apple~CloudDocs"),
            "iCloud Drive",
        );
        let others = std::fs::read_dir(home.join("Library/CloudStorage"));
        for item in others.into_iter().flatten().flatten() {
            let name = item.file_name().to_string_lossy().to_lowercase();
            let known = [
                ("onedrive", "OneDrive"),
                ("dropbox", "Dropbox"),
                ("google", "Google Drive"),
            ];
            let service = known.iter().find(|(start, _)| name.starts_with(start));
            add(item.path(), service.map_or(tr("Cloud"), |(_, service)| service));
        }
    }
    all
}

fn dropbox_folders(info: &str) -> Vec<PathBuf> {
    let Ok(serde_json::Value::Object(accounts)) = serde_json::from_str(info) else {
        return Vec::new();
    };
    accounts
        .values()
        .filter_map(|a| a.get("path")?.as_str().map(PathBuf::from))
        .collect()
}

fn nextcloud_folders(config: &str) -> Vec<PathBuf> {
    config
        .lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(key, _)| key.ends_with("\\localPath"))
        .map(|(_, value)| PathBuf::from(value.trim()))
        .collect()
}

/// The service that keeps `path`, if any.
pub fn service(path: &Path) -> Option<&'static str> {
    let root = roots().iter().find(|(root, _)| path.starts_with(root));
    root.map(|(_, name)| *name)
}

/// The state of a file. `None` outside the folders of a service.
pub fn state(path: &Path, meta: &Metadata) -> Option<State> {
    let inside = service(path).is_some();
    let name = path.file_name()?.to_string_lossy();
    if inside && is_conflict(&name) {
        return Some(State::Conflict);
    }
    from_flags(meta).or_else(|| inside.then(|| from_name(&name)))
}

/// Placeholders of iCloud (`.a.txt.icloud`) and Nextcloud (`a.txt.nextcloud`).
fn from_name(name: &str) -> State {
    if name.starts_with('.') && name.ends_with(".icloud") || name.ends_with(".nextcloud") {
        State::Online
    } else {
        State::Here
    }
}

/// How Dropbox, Nextcloud and ownCloud name the second version of a file.
fn is_conflict(name: &str) -> bool {
    let low = name.to_lowercase();
    low.contains("conflicted copy") || low.contains("copia en conflicto")
}

/// Windows marks the files of every service the same way (OneDrive, iCloud, Dropbox…).
#[cfg(windows)]
fn from_flags(meta: &Metadata) -> Option<State> {
    use std::os::windows::fs::MetadataExt;
    windows_state(meta.file_attributes())
}

/// macOS marks files whose contents are not here.
#[cfg(target_os = "macos")]
fn from_flags(meta: &Metadata) -> Option<State> {
    use std::os::darwin::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    (meta.st_flags() & SF_DATALESS != 0).then_some(State::Online)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn from_flags(_meta: &Metadata) -> Option<State> {
    None
}

#[cfg_attr(not(windows), allow(dead_code))]
fn windows_state(attributes: u32) -> Option<State> {
    const PINNED: u32 = 0x0008_0000;
    const UNPINNED: u32 = 0x0010_0000;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    if attributes & (RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0 {
        Some(State::Online)
    } else if attributes & PINNED != 0 {
        Some(State::Kept)
    } else if attributes & UNPINNED != 0 {
        Some(State::Here)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_and_folders() {
        assert_eq!(windows_state(0x0040_0020), Some(State::Online));
        assert_eq!(windows_state(0x0008_0020), Some(State::Kept));
        assert_eq!(windows_state(0x20), None);
        assert_eq!(from_name(".a.txt.icloud"), State::Online);
        assert_eq!(from_name("a.txt.nextcloud"), State::Online);
        assert_eq!(from_name("a.txt"), State::Here);
        assert!(is_conflict("a (Ana's conflicted copy 2026-01-02).txt"));
        let info = r#"{"personal": {"path": "/home/a/Dropbox", "host": 1}, "business": {"path": "/home/a/Work"}}"#;
        let folders = dropbox_folders(info);
        assert_eq!(folders.len(), 2);
        assert!(folders.contains(&PathBuf::from("/home/a/Dropbox")));
        assert!(dropbox_folders("nope").is_empty());
        let config = "[Accounts]\n0\\Folders\\1\\localPath=/home/a/Nextcloud/\n0\\Folders\\1\\paused=false\n";
        assert_eq!(nextcloud_folders(config), [PathBuf::from("/home/a/Nextcloud/")]);
    }
}
