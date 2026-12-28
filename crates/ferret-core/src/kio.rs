//! Servers and phones as folders on KDE, where it is KIO who opens them and not GVFS.
//! KIOFuse gives them a local path; KDE itself asks for the passwords, and keeps them.
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::dbus::{At, Bus, Line, Refused};
use crate::devices::{GvfsDevice, GvfsKind};
use crate::remote::{Mounted, Protocol};

const SERVICE: &str = "org.kde.KIOFuse";
const AT: At<'static> = At {
    service: SERVICE,
    path: "/org/kde/KIOFuse",
    interface: "org.kde.KIOFuse.VFS",
};

/// Whether servers have to be opened with KIO: it is here, and GVFS is not.
pub fn in_use() -> bool {
    static ANSWER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ANSWER.get_or_init(|| {
        Line::open(Bus::Session).is_ok_and(|bus| {
            bus.offers(SERVICE) && !(crate::media::has_tool("gio") && bus.offers("org.gtk.vfs.Daemon"))
        })
    })
}

/// The local folder of an address. KDE asks for what it needs.
pub fn mount(uri: &str, wait: Duration) -> Result<PathBuf, Refused> {
    let path: String = Line::open(Bus::Session)?.call(AT, "mountUrl", &(address(uri),), wait)?;
    Ok(PathBuf::from(path))
}

/// The same address with the names of KIO.
fn address(uri: &str) -> String {
    match uri.split_once("://") {
        Some(("dav", rest)) => format!("webdav://{rest}"),
        Some(("davs", rest)) => format!("webdavs://{rest}"),
        _ => uri.to_owned(),
    }
}

/// The folder where KIOFuse puts all of them.
fn root() -> Option<PathBuf> {
    let run = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let ours = |e: &std::fs::DirEntry| e.file_name().to_string_lossy().starts_with("kio-fuse-");
    let found = std::fs::read_dir(run).ok()?.flatten().find(ours);
    found.map(|e| e.path())
}

/// `<root>/sftp/ana@example.com` as a server.
pub fn parse_folder(path: &Path) -> Option<Mounted> {
    let scheme = path.parent()?.file_name()?.to_string_lossy().into_owned();
    let protocol = match scheme.as_str() {
        "webdav" => Protocol::WebDav,
        "webdavs" => Protocol::WebDavs,
        other => Protocol::from_scheme(other)?,
    };
    let name = path.file_name()?.to_string_lossy().into_owned();
    let (user, host) = name.rsplit_once('@').unwrap_or(("", &name));
    Some(Mounted {
        path: path.to_path_buf(),
        protocol: Some(protocol),
        host: host.to_owned(),
        user: crate::places::percent_decode(user),
        share: String::new(),
    })
}

fn folders(path: &Path) -> Vec<PathBuf> {
    let read = std::fs::read_dir(path).into_iter().flatten().flatten();
    read.map(|e| e.path()).collect()
}

/// Servers open now.
pub fn mounted() -> Vec<Mounted> {
    let Some(root) = root() else { return Vec::new() };
    let hosts = folders(&root).into_iter().flat_map(|scheme| folders(&scheme));
    let mut out: Vec<Mounted> = hosts.filter_map(|h| parse_folder(&h)).collect();
    out.sort_by_key(Mounted::title);
    out
}

/// The phones that are plugged in.
pub fn devices() -> Vec<GvfsDevice> {
    let Ok(root) = mount("mtp:/", Duration::from_secs(8)) else {
        return Vec::new();
    };
    let phones = folders(&root).into_iter().filter(|p| p.is_dir());
    let phones = phones.filter_map(|path| {
        let name = path.file_name()?.to_string_lossy().into_owned();
        Some(GvfsDevice {
            uri: format!("mtp:/{}/", crate::remote::encode(&name)),
            name,
            kind: GvfsKind::Phone,
            path: Some(path),
        })
    });
    let mut out: Vec<_> = phones.collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}
