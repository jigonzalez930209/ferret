//! Phones paired with KDE Connect, on Linux: their files, and sending them some. It is only
//! talked to while it is running.
#[cfg(not(target_os = "linux"))]
use std::path::PathBuf;

/// Whether the phones of this system can be asked for.
pub const CAN: bool = cfg!(target_os = "linux");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phone {
    pub id: String,
    pub name: String,
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::Phone;
    use crate::dbus::{At, Bus, Line, Refused};
    use crate::i18n::tr;

    const SERVICE: &str = "org.kde.kdeconnect";
    const WAIT: Duration = Duration::from_secs(5);

    fn line() -> Result<Option<Line>, Refused> {
        let line = Line::open(Bus::Session)?;
        Ok(line.runs(SERVICE).then_some(line))
    }

    /// Those that are paired and within reach.
    pub fn list() -> Vec<Phone> {
        let at = At {
            service: SERVICE,
            path: "/modules/kdeconnect",
            interface: "org.kde.kdeconnect.daemon",
        };
        let Ok(Some(line)) = line() else {
            return Vec::new();
        };
        let names: HashMap<String, String> = line.call(at, "deviceNames", &(true, true), WAIT).unwrap_or_default();
        let mut all: Vec<Phone> = names
            .into_iter()
            .filter(|(id, _)| is_id(id))
            .map(|(id, name)| Phone { id, name })
            .collect();
        all.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        all
    }

    /// Part of a path of D-Bus: letters, numbers and underscores.
    fn is_id(id: &str) -> bool {
        !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    }

    fn with<R>(id: &str, part: &str, ask: impl FnOnce(&Line, At<'_>) -> Result<R, String>) -> Result<R, String> {
        let gone = || tr("The phone is not within reach.").to_owned();
        let line = line().map_err(|e| e.to_string())?.ok_or_else(gone)?;
        if !is_id(id) {
            return Err(gone());
        }
        let path = format!("/modules/kdeconnect/devices/{id}/{part}");
        let interface = format!("org.kde.kdeconnect.device.{part}");
        let at = At {
            service: SERVICE,
            path: &path,
            interface: &interface,
        };
        ask(&line, at)
    }

    pub fn send(id: &str, files: &[PathBuf]) -> Result<(), String> {
        let addresses: Vec<String> = files.iter().map(|f| address(f)).collect();
        with(id, "share", |line, at| {
            line.call(at, "shareUrls", &(addresses,), WAIT)
                .map_err(|e| e.to_string())
        })
    }

    /// Opens the files of the phone, and says in which folder they are.
    pub fn mount(id: &str) -> Result<PathBuf, String> {
        with(id, "sftp", |line, at| {
            let text = |e: Refused| e.to_string();
            let done: bool = line
                .call(at, "mountAndWait", &(), Duration::from_secs(30))
                .map_err(text)?;
            if !done {
                let why: String = line.call(at, "getMountError", &(), WAIT).unwrap_or_default();
                let usual = tr("The phone did not show its files. Allow it in KDE Connect on the phone.");
                return Err(if why.is_empty() { usual.to_owned() } else { why });
            }
            let point: String = line.call(at, "mountPoint", &(), WAIT).map_err(text)?;
            // The folders it lets see are inside: the root of a phone cannot be read.
            let inside = std::fs::read_dir(&point).into_iter().flatten().flatten().count();
            let shared = Path::new(&point).join("storage/emulated/0");
            Ok(if inside == 0 || shared.is_dir() {
                shared
            } else {
                point.into()
            })
        })
    }

    /// `file:///a%20b`.
    fn address(path: &Path) -> String {
        use std::os::unix::ffi::OsStrExt;
        let mut out = String::from("file://");
        for b in path.as_os_str().as_bytes() {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => out.push(*b as char),
                other => out.push_str(&format!("%{other:02X}")),
            }
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn addresses_and_names() {
            assert_eq!(address(Path::new("/a b/ñ#.txt")), "file:///a%20b/%C3%B1%23.txt");
            assert!(is_id("a1_b2"));
            assert!(!is_id("../x") && !is_id(""));
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::{list, mount, send};

#[cfg(not(target_os = "linux"))]
pub fn list() -> Vec<Phone> {
    Vec::new()
}

#[cfg(not(target_os = "linux"))]
pub fn send(_id: &str, _files: &[PathBuf]) -> Result<(), String> {
    Err(crate::i18n::tr("The phone is not within reach.").into())
}

#[cfg(not(target_os = "linux"))]
pub fn mount(_id: &str) -> Result<PathBuf, String> {
    Err(crate::i18n::tr("The phone is not within reach.").into())
}
