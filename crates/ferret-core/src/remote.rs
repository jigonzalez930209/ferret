//! Remote file systems: SFTP, SMB, WebDAV and FTP servers.
//!
//! On Linux a server is mounted through GVFS (`gio mount`), which gives it a local path under
//! `/run/user/<uid>/gvfs`. Everything else (listing, previews, thumbnails, the copier
//! with its resume and speed limit) then works on it as on a local folder, reading
//! only the bytes it needs. SSH keys and the agent are used by GVFS itself; passwords
//! are passed once on standard input and never stored by Ferret. Windows and macOS do the
//! same with their own tools: see `os_servers`.
use crate::i18n::tr;
use crate::trf;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Protocol {
    #[default]
    Sftp,
    Smb,
    WebDav,
    WebDavs,
    Ftp,
    Ftps,
}

impl Protocol {
    pub const ALL: [Self; 6] = [
        Self::Sftp,
        Self::Smb,
        Self::WebDav,
        Self::WebDavs,
        Self::Ftp,
        Self::Ftps,
    ];

    pub fn scheme(self) -> &'static str {
        match self {
            Self::Sftp => "sftp",
            Self::Smb => "smb",
            Self::WebDav => "dav",
            Self::WebDavs => "davs",
            Self::Ftp => "ftp",
            Self::Ftps => "ftps",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sftp => "SFTP (SSH)",
            Self::Smb => tr("Windows share (SMB)"),
            Self::WebDav => "WebDAV",
            Self::WebDavs => tr("WebDAV over HTTPS (Nextcloud, ownCloud)"),
            Self::Ftp => "FTP",
            Self::Ftps => tr("FTP over TLS"),
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            Self::Sftp => 22,
            Self::Smb => 445,
            Self::WebDav => 80,
            Self::WebDavs => 443,
            Self::Ftp | Self::Ftps => 21,
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Sftp => "terminal",
            Self::Smb => "network",
            Self::WebDav | Self::WebDavs => "cloud",
            Self::Ftp | Self::Ftps => "server",
        }
    }

    pub(crate) fn from_scheme(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "sftp" | "ssh" => Self::Sftp,
            "smb" | "cifs" => Self::Smb,
            "dav" | "webdav" | "http" => Self::WebDav,
            "davs" | "webdavs" | "https" => Self::WebDavs,
            "ftp" => Self::Ftp,
            "ftps" => Self::Ftps,
            _ => return None,
        })
    }
}

/// A saved connection. Secrets are not part of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub protocol: Protocol,
    pub host: String,
    /// 0 = the protocol's default.
    pub port: u16,
    pub user: String,
    /// Folder (or share, for SMB) to open, without the leading slash.
    pub path: String,
}

impl Profile {
    /// The address GVFS mounts, e.g. `sftp://ana@host:2222/srv`.
    pub fn uri(&self) -> String {
        let mut uri = format!("{}://", self.protocol.scheme());
        if !self.user.is_empty() {
            uri.push_str(&encode(&self.user));
            uri.push('@');
        }
        uri.push_str(self.host.trim());
        if self.port != 0 && self.port != self.protocol.default_port() {
            uri.push_str(&format!(":{}", self.port));
        }
        uri.push('/');
        uri.push_str(self.path.trim().trim_start_matches('/'));
        uri
    }

    /// Whether something answers at its address, as fast as `wait`.
    pub fn answers(&self, wait: Duration) -> bool {
        use std::net::{TcpStream, ToSocketAddrs};
        let port = if self.port == 0 {
            self.protocol.default_port()
        } else {
            self.port
        };
        let host = self.host.trim().trim_matches(['[', ']']);
        (host, port)
            .to_socket_addrs()
            .is_ok_and(|mut all| all.any(|at| TcpStream::connect_timeout(&at, wait).is_ok()))
    }

    /// The name to show: the given one, or `user@host`.
    pub fn title(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_owned();
        }
        if self.user.is_empty() {
            self.host.clone()
        } else {
            format!("{}@{}", self.user, self.host)
        }
    }

    /// Reads `sftp://user@host:port/path` (and `ssh://`, `smb://`, `https://`…).
    pub fn parse(uri: &str) -> Option<Self> {
        let (scheme, rest) = uri.trim().split_once("://")?;
        let protocol = Protocol::from_scheme(scheme)?;
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (user, hostport) = match authority.rsplit_once('@') {
            Some((u, h)) => (crate::places::percent_decode(u), h),
            None => (String::new(), authority),
        };
        // `[v6]:port` or `host:port`.
        let (host, port) = if let Some(v6) = hostport.strip_prefix('[') {
            let (h, after) = v6.split_once(']')?;
            (format!("[{h}]"), after.strip_prefix(':').and_then(|p| p.parse().ok()))
        } else {
            match hostport.rsplit_once(':') {
                Some((h, p)) => (h.to_owned(), Some(p.parse().ok()?)),
                None => (hostport.to_owned(), None),
            }
        };
        if host.is_empty() {
            return None;
        }
        Some(Self {
            name: String::new(),
            protocol,
            host,
            port: port.unwrap_or(0),
            user,
            path: crate::places::percent_decode(path.trim_end_matches('/')),
        })
    }
}

pub(crate) fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Whether servers are connected by GVFS, and not by the system itself.
const GVFS: bool = cfg!(not(any(windows, target_os = "macos")));

/// Whether the system can open servers as folders (on Linux, GVFS's `gio` is installed).
pub fn available() -> bool {
    !GVFS || kio() || crate::media::has_tool("gio")
}

/// Whether it is KDE who opens them.
#[cfg(target_os = "linux")]
fn kio() -> bool {
    crate::kio::in_use()
}

#[cfg(not(target_os = "linux"))]
fn kio() -> bool {
    false
}

/// Whether what is open can be closed from here. KDE closes them on its own.
pub fn can_disconnect() -> bool {
    !kio()
}

/// Whether Ferret opens these servers itself ([`crate::net_client`]), because the system
/// does not make folders of them.
pub fn own_client(protocol: Protocol) -> bool {
    crate::net_client::PROTOCOLS.contains(&protocol) && !(GVFS && available())
}

/// The kinds of server that can be connected here.
pub fn protocols() -> &'static [Protocol] {
    if !GVFS || available() {
        &Protocol::ALL
    } else {
        &crate::net_client::PROTOCOLS
    }
}

/// Mounts `uri` and returns its local folder. `password` is answered to GVFS's
/// prompt (empty = keys, agent or anonymous). Gives up after `timeout`.
pub fn mount(uri: &str, password: Option<&str>, timeout: Duration) -> Result<PathBuf, String> {
    if !GVFS {
        let profile = Profile::parse(uri).ok_or_else(|| tr("That address is not complete.").to_owned())?;
        return crate::os_servers::mount(&profile, password, timeout);
    }
    #[cfg(target_os = "linux")]
    if kio() {
        // It is KDE who asks for the password, and the user can take a while.
        let wait = timeout.max(Duration::from_secs(120));
        return crate::kio::mount(uri, wait).map_err(|e| friendly_error(&e.to_string()));
    }
    if let Some(path) = local_path(uri) {
        return Ok(path);
    }
    // GVFS asks for whatever it needs (user, domain, password) in order; the user and
    // domain come from the address, so each prompt is answered with the password.
    let answer = password.unwrap_or_default();
    let mut cmd = Command::new("gio");
    cmd.args(["mount", uri]);
    let out = run_tool(cmd, &format!("{answer}\n{answer}\n{answer}\n"), timeout)?;
    if !out.ok && !out.err.contains("already mounted") {
        return Err(friendly_error(&out.err));
    }
    local_path(uri)
        .ok_or_else(|| tr("Mounted, but the system gave it no local folder (is gvfs-fuse installed?)").to_owned())
}

/// What a tool of the system answered.
pub(crate) struct Answer {
    pub ok: bool,
    pub text: String,
    pub err: String,
}

/// Runs a tool that answers little, with `input` on its standard input.
pub(crate) fn run_tool(mut cmd: Command, input: &str, timeout: Duration) -> Result<Answer, String> {
    crate::platform::hide_console(&mut cmd);
    let name = cmd.get_program().to_string_lossy().into_owned();
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| trf!("cannot run {name}: {e}", name = name, e = e))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    // Read while it runs: one that fills its pipe would wait for ever.
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let text = reader(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = reader(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(trf!(
                    "No answer from the server after {as_secs} s. Check the address and your network.",
                    as_secs = timeout.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    };
    Ok(Answer {
        ok: status.success(),
        text: text.join().unwrap_or_default(),
        err: err.join().unwrap_or_default(),
    })
}

/// The local folder of a mounted `uri`, if it is mounted.
pub fn local_path(uri: &str) -> Option<PathBuf> {
    let out = Command::new("gio")
        .args(["info", "-a", "standard::name", uri])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_local_path(&String::from_utf8_lossy(&out.stdout))
}

/// The `local path:` line of `gio info`.
pub fn parse_local_path(info: &str) -> Option<PathBuf> {
    info.lines()
        .find_map(|l| l.trim().strip_prefix("local path:"))
        .map(|p| PathBuf::from(p.trim()))
        .filter(|p| !p.as_os_str().is_empty())
}

pub fn unmount(uri: &str) -> Result<(), String> {
    if !GVFS {
        return crate::os_servers::unmount(uri);
    }
    let out = Command::new("gio")
        .args(["mount", "-u", uri])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(friendly_error(&String::from_utf8_lossy(&out.stderr)))
    }
}

/// Turns GVFS's messages into something a person can act on.
pub fn friendly_error(err: &str) -> String {
    let lower = err.to_ascii_lowercase();
    let line = err
        .lines()
        .map(|l| l.trim().trim_start_matches("gio:").trim())
        .rfind(|l| !l.is_empty())
        .unwrap_or(tr("The connection failed"))
        .to_owned();
    if lower.contains("operation canceled") {
        tr("It was not connected: a password or a permission is missing.").to_owned()
    } else if lower.contains("permission denied") || lower.contains("login") || lower.contains("password") {
        tr("The server refused the user name or password.").to_owned()
    } else if lower.contains("host key") || lower.contains("identity") {
        trf!("The server's identity could not be verified. {line}", line = line)
    } else if lower.contains("could not resolve") || lower.contains("name or service not known") {
        tr("That server name was not found. Check the address.").to_owned()
    } else if lower.contains("connection refused") {
        tr("The server refused the connection. Is the service running on that port?").to_owned()
    } else if lower.contains("not supported") {
        trf!(
            "{line}. The GVFS backend for this protocol may not be installed.",
            line = line
        )
    } else {
        line
    }
}

/// A server mounted right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mounted {
    pub path: PathBuf,
    pub protocol: Option<Protocol>,
    pub host: String,
    pub user: String,
    /// The share or folder, when the mount is of one.
    pub share: String,
}

impl Mounted {
    pub fn title(&self) -> String {
        let mut t = if self.user.is_empty() {
            self.host.clone()
        } else {
            format!("{}@{}", self.user, self.host)
        };
        if !self.share.is_empty() {
            t.push_str(" · ");
            t.push_str(&self.share);
        }
        t
    }

    /// The address to unmount it with.
    pub fn uri(&self) -> String {
        Profile {
            protocol: self.protocol.unwrap_or_default(),
            host: self.host.clone(),
            user: self.user.clone(),
            path: self.share.clone(),
            ..Profile::default()
        }
        .uri()
    }
}

/// The folder GVFS mounts into.
pub fn gvfs_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        return Some(PathBuf::from(dir).join("gvfs"));
    }
    let uid = std::fs::metadata("/proc/self").ok().map(|m| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            m.uid()
        }
        #[cfg(not(unix))]
        {
            let _ = m;
            0
        }
    })?;
    Some(PathBuf::from(format!("/run/user/{uid}/gvfs")))
}

/// Servers mounted now (also those mounted by other apps).
pub fn mounted() -> Vec<Mounted> {
    if !GVFS {
        return crate::os_servers::mounted();
    }
    #[cfg(target_os = "linux")]
    if kio() {
        return crate::kio::mounted();
    }
    let Some(root) = gvfs_root() else { return Vec::new() };
    let Ok(read) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut out: Vec<Mounted> = read
        .flatten()
        .filter_map(|e| parse_mount_name(&e.path()))
        .filter(|m| m.protocol.is_some())
        .collect();
    out.sort_by_key(Mounted::title);
    out
}

/// Reads a GVFS mount folder name: `sftp:host=example.com,user=ana`.
pub fn parse_mount_name(path: &Path) -> Option<Mounted> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let (scheme, rest) = name.split_once(':')?;
    let mut m = Mounted {
        path: path.to_path_buf(),
        protocol: match scheme {
            "smb-share" => Some(Protocol::Smb),
            other => Protocol::from_scheme(other),
        },
        host: String::new(),
        user: String::new(),
        share: String::new(),
    };
    let mut ssl = false;
    for pair in rest.split(',') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let v = crate::places::percent_decode(v);
        match k {
            "host" | "server" => m.host = v,
            "user" => m.user = v,
            "share" => m.share = v,
            "prefix" => m.share = v.trim_matches('/').to_owned(),
            "ssl" => ssl = v == "true",
            _ => {}
        }
    }
    if ssl && m.protocol == Some(Protocol::WebDav) {
        m.protocol = Some(Protocol::WebDavs);
    }
    (!m.host.is_empty()).then_some(m)
}

/// A server announced on the local network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discovered {
    pub name: String,
    pub protocol: Protocol,
    pub host: String,
    pub port: u16,
}

impl Discovered {
    pub fn profile(&self) -> Profile {
        Profile {
            name: self.name.clone(),
            protocol: self.protocol,
            host: self.host.clone(),
            port: self.port,
            ..Profile::default()
        }
    }
}

/// Servers announced on the local network: over mDNS (Avahi, on Linux) and, for the
/// computers with Windows, over WS-Discovery. Waits about `timeout` for each kind.
pub fn discover(timeout: Duration) -> Vec<Discovered> {
    let windows = std::thread::spawn(move || crate::wsd::discover(timeout));
    let mut all = discover_mdns(timeout);
    for found in windows.join().unwrap_or_default() {
        // A computer can announce itself in both ways.
        let same = |d: &Discovered| {
            let name = |n: &str| n.trim_end_matches(".local").to_lowercase();
            d.protocol == found.protocol && (name(&d.name) == name(&found.name) || name(&d.host) == name(&found.name))
        };
        if !all.iter().any(same) {
            all.push(found);
        }
    }
    all.sort_by(|a, b| a.name.cmp(&b.name).then(a.port.cmp(&b.port)));
    all
}

fn discover_mdns(timeout: Duration) -> Vec<Discovered> {
    if !crate::media::has_tool("avahi-browse") {
        return Vec::new();
    }
    let mut all = Vec::new();
    for service in [
        "_smb._tcp",
        "_sftp-ssh._tcp",
        "_webdav._tcp",
        "_webdavs._tcp",
        "_ftp._tcp",
    ] {
        let Ok(mut child) = Command::new("avahi-browse")
            .args(["-t", "-r", "-p", service])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if started.elapsed() > timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(40)),
                Err(_) => break,
            }
        }
        let mut text = String::new();
        if let Some(mut out) = child.stdout.take() {
            let _ = out.read_to_string(&mut text);
        }
        all.extend(parse_avahi(&text));
    }
    all.sort_by(|a, b| a.name.cmp(&b.name).then(a.port.cmp(&b.port)));
    all.dedup_by(|a, b| a.host == b.host && a.protocol == b.protocol);
    all
}

/// Reads `avahi-browse -p -r` output: resolved lines start with `=`.
pub fn parse_avahi(text: &str) -> Vec<Discovered> {
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(';').collect();
            if f.first() != Some(&"=") || f.len() < 9 {
                return None;
            }
            let protocol = match *f.get(4)? {
                "_smb._tcp" => Protocol::Smb,
                "_sftp-ssh._tcp" => Protocol::Sftp,
                "_webdav._tcp" => Protocol::WebDav,
                "_webdavs._tcp" => Protocol::WebDavs,
                "_ftp._tcp" => Protocol::Ftp,
                _ => return None,
            };
            Some(Discovered {
                name: unescape_avahi(f.get(3)?),
                protocol,
                host: f.get(6)?.trim_end_matches(".local").to_owned() + ".local",
                port: f.get(8)?.parse().ok()?,
            })
        })
        .collect()
}

/// Avahi writes special characters as `\DDD` (decimal).
fn unescape_avahi(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && let Some(code) = s.get(i + 1..i + 4).and_then(|d| d.parse::<u8>().ok())
        {
            out.push(code);
            i += 4;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The saved server a folder belongs to, by the name GVFS gives its mount
/// (`sftp:host=nas,user=ana`, `smb-share:server=nas,share=music`).
pub fn profile_of<'a>(path: &Path, profiles: &'a [Profile]) -> Option<&'a Profile> {
    if !GVFS {
        let server = crate::os_servers::server_of(path)?;
        return profiles.iter().find(|p| crate::os_servers::is_of(&server, p));
    }
    let mount = path
        .strip_prefix(gvfs_root()?)
        .ok()?
        .iter()
        .next()?
        .to_str()?
        .to_lowercase();
    profiles.iter().find(|p| is_mount_of(&mount, p))
}

fn is_mount_of(mount: &str, p: &Profile) -> bool {
    let Some((kind, rest)) = mount.split_once(':') else {
        return false;
    };
    let get = |key: &str| rest.split(',').find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='));
    let user = p.user.trim().to_lowercase();
    let kinds: &[&str] = match p.protocol.scheme() {
        "smb" => &["smb-share", "smb-server"],
        "sftp" => &["sftp"],
        "ftp" | "ftps" => &["ftp", "ftps"],
        _ => &["dav", "davs"],
    };
    let share = p
        .path
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or_default()
        .to_lowercase();
    kinds.contains(&kind)
        && get("host").or_else(|| get("server")) == Some(p.host.trim().to_lowercase().as_str())
        && (user.is_empty() || get("user").is_none_or(|u| u == user))
        && (kind != "smb-share" || share.is_empty() || get("share") == Some(share.as_str()))
}

/// Whether `path` is on a remote mount (slow: listings run with a spinner and a
/// timeout, and nothing walks it in the background).
pub fn is_remote(path: &Path) -> bool {
    if !GVFS {
        return crate::os_servers::server_of(path).is_some();
    }
    gvfs_root().is_some_and(|root| path.starts_with(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_knows_its_server() {
        let profile = |uri: &str| Profile::parse(uri).unwrap();
        let sftp = profile("sftp://Ana@nas/srv");
        assert!(is_mount_of("sftp:host=nas,user=ana", &sftp));
        assert!(!is_mount_of("sftp:host=nas,user=eva", &sftp));
        assert!(!is_mount_of("sftp:host=nas2,user=ana", &sftp));
        let smb = profile("smb://nas/music/rock");
        assert!(is_mount_of("smb-share:server=nas,share=music", &smb));
        assert!(!is_mount_of("smb-share:server=nas,share=films", &smb));
        assert!(!is_mount_of("sftp:host=nas", &smb));
    }
}
