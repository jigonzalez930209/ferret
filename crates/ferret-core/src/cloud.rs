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

/// Whether a file can be asked to stay on this computer, or to be only online.
pub const CAN_ASK: bool = cfg!(windows);

/// What `attrib` of Windows is told. It is the way that Microsoft gives for OneDrive, and the
/// other services read the same marks.
#[cfg_attr(not(windows), allow(dead_code))]
fn marks(keep: bool) -> [&'static str; 2] {
    if keep { ["+P", "-U"] } else { ["+U", "-P"] }
}

/// Asks the service to keep these on this computer always, or to free their space. The service
/// does it in its own time, and never frees what it has not sent yet.
pub fn ask(paths: &[PathBuf], keep: bool) -> Result<(), String> {
    #[cfg(windows)]
    for path in paths {
        mark(path, keep)?;
    }
    #[cfg(not(windows))]
    let _ = (paths, keep);
    Ok(())
}

#[cfg(windows)]
fn mark(path: &Path, keep: bool) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let attrib = PathBuf::from(system).join(r"System32\attrib.exe");
    let told = |what: &Path, inside: bool| {
        let mut command = Command::new(&attrib);
        command.args(marks(keep)).arg(what);
        if inside {
            command.args(["/S", "/D"]);
        }
        let command = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        command
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| e.to_string())
    };
    told(path, false)?;
    if path.is_dir() {
        told(&path.join("*"), true)?;
    }
    // It says that all went well also when it did not.
    let now = std::fs::metadata(path).map_err(|e| e.to_string())?.file_attributes();
    let done = if keep { now & PINNED != 0 } else { now & PINNED == 0 };
    if done {
        Ok(())
    } else {
        Err(crate::trf!("{path}: Windows did not take it", path = path.display()))
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
const PINNED: u32 = 0x0008_0000;

#[cfg_attr(not(windows), allow(dead_code))]
fn windows_state(attributes: u32) -> Option<State> {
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

    /// `FERRET_CLOUD` is a folder made by the example `fake_cloud` of `ferret-confine`, and
    /// `OneDrive` says that it is the one of OneDrive.
    #[cfg(windows)]
    #[test]
    fn a_folder_of_a_cloud_tells_the_state_and_takes_orders() {
        use std::os::windows::fs::MetadataExt;
        const UNPINNED: u32 = 0x0010_0000;
        let Some(cloud) = std::env::var_os("FERRET_CLOUD").map(PathBuf::from) else {
            return;
        };
        assert_eq!(service(&cloud.join("online.txt")), Some("OneDrive"));
        let file = cloud.join("online.txt");
        let now = || std::fs::metadata(&file).unwrap();
        assert_eq!(
            state(&file, &now()),
            Some(State::Online),
            "{:#x}",
            now().file_attributes()
        );
        let paths = [file.clone()];
        ask(&paths, true).unwrap();
        assert!(now().file_attributes() & PINNED != 0, "not pinned");
        ask(&paths, false).unwrap();
        let marks = now().file_attributes();
        assert!(marks & PINNED == 0 && marks & UNPINNED != 0, "{marks:#x}");
        // Still only known: asking did not bring it.
        assert_eq!(state(&file, &now()), Some(State::Online));
        // One that is here, in the same folder.
        let local = cloud.join("local.txt");
        std::fs::write(&local, "x").unwrap();
        assert_eq!(state(&local, &std::fs::metadata(&local).unwrap()), Some(State::Here));
    }

    #[test]
    fn states_and_folders() {
        assert_eq!(windows_state(0x0040_0020), Some(State::Online));
        assert_eq!(windows_state(0x0008_0020), Some(State::Kept));
        assert_eq!(windows_state(0x20), None);
        assert_eq!((marks(true), marks(false)), (["+P", "-U"], ["+U", "-P"]));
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
