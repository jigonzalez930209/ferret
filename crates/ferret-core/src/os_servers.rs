//! Servers on Windows and macOS, connected by the system itself: shared folders (SMB) and
//! WebDAV. As with GVFS on Linux, the system gives them a path and the rest of Ferret
//! works on it as on any folder.
//!
//! The password goes to the system's tool on standard input: the arguments of a program
//! can be read by the others.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::i18n::tr;
use crate::remote::{Mounted, Profile, Protocol};
use crate::trf;

/// What the system can connect to without installing anything.
pub const PROTOCOLS: [Protocol; 3] = [Protocol::Smb, Protocol::WebDav, Protocol::WebDavs];

pub fn mount(profile: &Profile, password: Option<&str>, timeout: Duration) -> Result<PathBuf, String> {
    if !PROTOCOLS.contains(&profile.protocol) {
        return Err(trf!(
            "{protocol} servers can only be opened on Linux for now.",
            protocol = profile.protocol.label()
        ));
    }
    let password = password.unwrap_or_default();
    if cfg!(windows) {
        let network = unc(profile)?;
        // A computer without a share is entered through the one that all of them have.
        let whole = profile.protocol == Protocol::Smb && share_of(profile).is_empty();
        let target = if whole {
            format!("{network}\\IPC$")
        } else {
            network.clone()
        };
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", "-"]);
        let script = windows_script(&target, profile.user.trim(), password);
        let out = crate::remote::run_tool(cmd, &script, timeout)?;
        if !out.ok {
            return Err(windows_error(&out.err));
        }
        return Ok(with_folder(PathBuf::from(network), profile, '\\'));
    }
    if profile.protocol == Protocol::Smb && share_of(profile).is_empty() {
        return Err(tr("Write the name of the shared folder too.").to_owned());
    }
    let mut cmd = Command::new("osascript");
    cmd.arg("-");
    let out = crate::remote::run_tool(cmd, &mac_script(profile, password), timeout)?;
    forget_mounts();
    if !out.ok {
        return Err(mac_error(&out.err));
    }
    Ok(with_folder(PathBuf::from(out.text.trim()), profile, '/'))
}

pub fn unmount(uri: &str) -> Result<(), String> {
    let found = mounted().into_iter().find(|m| m.uri() == uri);
    let Some(found) = found else {
        return Err(tr("That server is not connected any more.").to_owned());
    };
    let mut cmd;
    if cfg!(windows) {
        cmd = Command::new("net");
        let name = if found.share.is_empty() {
            found.path.join("IPC$")
        } else {
            found.path
        };
        cmd.arg("use").arg(name).args(["/delete", "/y"]);
    } else {
        cmd = Command::new("diskutil");
        cmd.arg("unmount").arg(found.path);
    }
    let out = crate::remote::run_tool(cmd, "", Duration::from_secs(20))?;
    forget_mounts();
    if out.ok {
        Ok(())
    } else {
        Err(tr("The system could not disconnect it. Close what is using it and try again.").to_owned())
    }
}

/// Servers connected now, also by other programs.
pub fn mounted() -> Vec<Mounted> {
    let cmd = if cfg!(windows) {
        let mut cmd = Command::new("net");
        cmd.arg("use");
        cmd
    } else {
        Command::new("mount")
    };
    let text = crate::remote::run_tool(cmd, "", Duration::from_secs(5)).map_or_else(|_| String::new(), |o| o.text);
    let mut all = if cfg!(windows) {
        parse_net_use(&text)
    } else {
        parse_mac_mounts(&text)
    };
    all.sort_by_key(Mounted::title);
    all
}

/// The mounts of macOS, asked for again every few seconds: this is looked at for every
/// folder that is listed.
static MOUNTS: Mutex<Option<(Instant, Vec<Mounted>)>> = Mutex::new(None);

fn forget_mounts() {
    if let Ok(mut known) = MOUNTS.lock() {
        *known = None;
    }
}

/// The connected server `path` is in.
pub fn server_of(path: &Path) -> Option<Mounted> {
    if cfg!(windows) {
        return parse_unc(path.to_str()?);
    }
    if !path.starts_with("/Volumes") {
        return None;
    }
    let mut known = MOUNTS.lock().ok()?;
    if known
        .as_ref()
        .is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(5))
    {
        let mut now = mounted();
        // One that was lost is still the server of its folders.
        for old in known.take().map(|(_, m)| m).unwrap_or_default() {
            if !now.iter().any(|m| m.path == old.path) {
                now.push(old);
            }
        }
        *known = Some((Instant::now(), now));
    }
    let (_, mounts) = known.as_ref()?;
    mounts.iter().find(|m| path.starts_with(&m.path)).cloned()
}

/// Whether `profile` is the saved server of `mounted`.
pub fn is_of(mounted: &Mounted, profile: &Profile) -> bool {
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    let web = |p: Protocol| p != Protocol::Smb;
    let share = share_of(profile);
    same(&mounted.host, &profile.host)
        && mounted.protocol.map(web) == Some(web(profile.protocol))
        && (mounted.user.is_empty() || profile.user.trim().is_empty() || same(&mounted.user, &profile.user))
        && (web(profile.protocol) || share.is_empty() || same(&mounted.share, share))
}

fn parts(profile: &Profile) -> impl Iterator<Item = &str> {
    profile.path.split(['/', '\\']).filter(|p| !p.is_empty() && *p != "..")
}

fn share_of(profile: &Profile) -> &str {
    parts(profile).next().unwrap_or_default()
}

/// The folder inside the share that the address asks for.
fn with_folder(root: PathBuf, profile: &Profile, separator: char) -> PathBuf {
    // WebDAV is mounted at the folder itself.
    if profile.protocol != Protocol::Smb {
        return root;
    }
    let inside: Vec<&str> = parts(profile).skip(1).collect();
    if inside.is_empty() {
        return root;
    }
    let root = root.to_string_lossy();
    PathBuf::from(format!(
        "{}{separator}{}",
        root.trim_end_matches(separator),
        inside.join(&separator.to_string())
    ))
}

/// `\\nas\music`, or `\\cloud@SSL@8443\DavWWWRoot\files` for WebDAV.
fn unc(profile: &Profile) -> Result<String, String> {
    let host = profile.host.trim();
    let port = Some(profile.port).filter(|p| *p != 0 && *p != profile.protocol.default_port());
    if profile.protocol == Protocol::Smb {
        if port.is_some() {
            return Err(tr("Windows only connects to shared folders on port 445.").to_owned());
        }
        let share = share_of(profile);
        return Ok(if share.is_empty() {
            format!("\\\\{host}")
        } else {
            format!("\\\\{host}\\{share}")
        });
    }
    let mut out = format!("\\\\{host}");
    if profile.protocol == Protocol::WebDavs {
        out.push_str("@SSL");
    }
    if let Some(port) = port {
        out.push_str(&format!("@{port}"));
    }
    out.push_str("\\DavWWWRoot");
    for part in parts(profile) {
        out.push('\\');
        out.push_str(part);
    }
    Ok(out)
}

/// A text for PowerShell as the numbers of its characters: nothing in it can be read as
/// code, and it does not depend on the encoding of the console.
pub(crate) fn powershell_text(text: &str) -> String {
    let numbers: Vec<String> = text.encode_utf16().map(|c| c.to_string()).collect();
    if numbers.is_empty() {
        "''".to_owned()
    } else {
        format!("(-join[char[]]({}))", numbers.join(","))
    }
}

fn windows_script(network: &str, user: &str, password: &str) -> String {
    let mut call = format!("'',{}", powershell_text(network));
    if !user.is_empty() || !password.is_empty() {
        call.push_str(&format!(
            ",$false,{},{}",
            powershell_text(user),
            powershell_text(password)
        ));
    }
    format!(
        "try {{ (New-Object -ComObject WScript.Network).MapNetworkDrive({call}); exit 0 }} \
         catch {{ [Console]::Error.WriteLine('code {{0:X8}}' -f $_.Exception.GetBaseException().HResult); \
         [Console]::Error.WriteLine($_.Exception.GetBaseException().Message); exit 1 }}\r\n"
    )
}

/// The number of the error, since its words come in the language of the system.
fn windows_error(err: &str) -> String {
    let code = err
        .lines()
        .find_map(|l| l.trim().strip_prefix("code 8007"))
        .and_then(|c| u32::from_str_radix(c.trim(), 16).ok());
    match code {
        Some(5 | 86 | 1326 | 1327 | 2202) => tr("The server refused the user name or password.").to_owned(),
        Some(53 | 1203 | 1231) => tr("That server name was not found. Check the address.").to_owned(),
        Some(67) => tr("The server has no shared folder with that name.").to_owned(),
        Some(1219) => tr("You are already connected to that server as another user. Disconnect it first.").to_owned(),
        _ => err
            .lines()
            .map(str::trim)
            .rfind(|l| !l.is_empty() && !l.starts_with("code "))
            .unwrap_or(tr("The connection failed"))
            .to_owned(),
    }
}

fn mac_script(profile: &Profile, password: &str) -> String {
    let quoted = |s: &str| {
        let plain: String = s.chars().filter(|c| !c.is_control()).collect();
        format!("\"{}\"", plain.replace('\\', "\\\\").replace('"', "\\\""))
    };
    let scheme = match profile.protocol {
        Protocol::WebDav => "http",
        Protocol::WebDavs => "https",
        _ => "smb",
    };
    // Only the share is mounted; the folder is entered later.
    let path: Vec<String> = if profile.protocol == Protocol::Smb {
        parts(profile).take(1).map(crate::remote::encode).collect()
    } else {
        parts(profile).map(crate::remote::encode).collect()
    };
    let mut address = format!("{scheme}://{}", profile.host.trim());
    if profile.port != 0 && profile.port != profile.protocol.default_port() {
        address.push_str(&format!(":{}", profile.port));
    }
    address.push_str(&format!("/{}", path.join("/")));
    let mut script = format!("POSIX path of (mount volume {}", quoted(&address));
    if !profile.user.trim().is_empty() {
        script.push_str(&format!(" as user name {}", quoted(profile.user.trim())));
        if !password.is_empty() {
            script.push_str(&format!(" with password {}", quoted(password)));
        }
    }
    script.push_str(")\n");
    script
}

fn mac_error(err: &str) -> String {
    // `… execution error: … (-5023)`
    let code = err
        .trim()
        .rsplit_once('(')
        .and_then(|(_, c)| c.trim_end_matches(')').parse::<i32>().ok());
    match code {
        Some(-5023 | -5000 | 80 | 13) => tr("The server refused the user name or password.").to_owned(),
        Some(-5016 | -5019 | -1069 | 64 | 65) => tr("That server name was not found. Check the address.").to_owned(),
        Some(-128) => tr("The connection was cancelled.").to_owned(),
        _ => crate::remote::friendly_error(err),
    }
}

/// `\\nas\music\rock` → the share `music` of `nas`.
fn parse_unc(path: &str) -> Option<Mounted> {
    let rest = path
        .strip_prefix("\\\\?\\UNC\\")
        .or_else(|| path.strip_prefix("\\\\").filter(|r| !r.starts_with(['?', '.'])))?;
    let mut names = rest.split('\\').filter(|p| !p.is_empty());
    let server = names.next()?;
    let share = names.next().unwrap_or_default();
    let mut marks = server.split('@');
    let host = marks.next()?.to_owned();
    let marks: Vec<&str> = marks.collect();
    let web = share.eq_ignore_ascii_case("DavWWWRoot") || !marks.is_empty();
    let protocol = match (web, marks.iter().any(|m| m.eq_ignore_ascii_case("SSL"))) {
        (false, _) => Protocol::Smb,
        (true, false) => Protocol::WebDav,
        (true, true) => Protocol::WebDavs,
    };
    let whole = share.is_empty() || share.eq_ignore_ascii_case("IPC$");
    let share = if whole || web { "" } else { share };
    let mut root = format!("\\\\{server}");
    if web {
        root.push_str("\\DavWWWRoot");
    } else if !share.is_empty() {
        root.push_str(&format!("\\{share}"));
    }
    Some(Mounted {
        path: PathBuf::from(root),
        protocol: Some(protocol),
        host,
        user: String::new(),
        share: share.to_owned(),
    })
}

/// The connections without a drive letter in the output of `net use`: those with one are
/// among the devices.
fn parse_net_use(text: &str) -> Vec<Mounted> {
    text.lines()
        .filter_map(|line| {
            let at = line.find("\\\\")?;
            let has_letter = line[..at].split_whitespace().last().is_some_and(|d| d.ends_with(':'));
            if has_letter {
                return None;
            }
            parse_unc(line[at..].split("  ").next()?.trim())
        })
        .collect()
}

/// `//ana@nas/music on /Volumes/music (smbfs, nodev, …)`.
fn parse_mac_mounts(text: &str) -> Vec<Mounted> {
    text.lines()
        .filter_map(|line| {
            let (rest, options) = line.rsplit_once(" (")?;
            let (from, path) = rest.split_once(" on /")?;
            let kind = options.split([',', ')']).next()?.trim();
            let address = match kind {
                "smbfs" => format!("smb:{from}"),
                "webdav" => from.to_owned(),
                _ => return None,
            };
            let profile = Profile::parse(&address)?;
            let smb = profile.protocol == Protocol::Smb;
            Some(Mounted {
                path: PathBuf::from(format!("/{path}")),
                protocol: Some(profile.protocol),
                share: if smb {
                    share_of(&profile).to_owned()
                } else {
                    String::new()
                },
                host: profile.host,
                user: profile.user,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(uri: &str) -> Profile {
        Profile::parse(uri).unwrap()
    }

    #[test]
    fn addresses_become_windows_paths() {
        assert_eq!(unc(&profile("smb://nas/music/rock")).unwrap(), "\\\\nas\\music");
        assert_eq!(unc(&profile("smb://nas")).unwrap(), "\\\\nas");
        assert!(unc(&profile("smb://nas:1445/music")).is_err());
        assert_eq!(
            unc(&profile("davs://cloud:8443/files/ana")).unwrap(),
            "\\\\cloud@SSL@8443\\DavWWWRoot\\files\\ana"
        );
        assert_eq!(unc(&profile("dav://cloud/")).unwrap(), "\\\\cloud\\DavWWWRoot");
        let inside = with_folder(
            PathBuf::from("\\\\nas\\music"),
            &profile("smb://nas/music/a/../b"),
            '\\',
        );
        assert_eq!(inside, PathBuf::from("\\\\nas\\music\\a\\b"));
    }

    #[test]
    fn a_password_cannot_be_code() {
        let script = windows_script("\\\\nas\\x", "ana", "'); calc; ('ñ");
        assert!(!script.contains("calc") && !script.contains("ana"), "{script}");
        assert!(script.contains("241"));
        assert_eq!(script.lines().count(), 1);
        let script = mac_script(&profile("smb://ana@nas/my music/rock"), "a\"b\\c\nd");
        assert_eq!(
            script,
            "POSIX path of (mount volume \"smb://nas/my%20music\" as user name \"ana\" with password \"a\\\"b\\\\cd\")\n"
        );
    }

    #[test]
    fn connections_are_read_in_any_language() {
        let text = "Se registrarán las nuevas conexiones.\r\n\r\n\
                    Estado       Local     Remoto                    Red\r\n\r\n\
                    -----------------------------------------\r\n\
                    Conectado    Z:        \\\\nas\\films               Microsoft Windows Network\r\n\
                    Conectado              \\\\nas\\music               Microsoft Windows Network\r\n\
                    Conectado              \\\\pc\\IPC$                 Microsoft Windows Network\r\n\
                                           \\\\cloud@SSL\\DavWWWRoot   Web Client Network\r\n";
        let found = parse_net_use(text);
        let titles: Vec<String> = found.iter().map(Mounted::title).collect();
        assert_eq!(titles, ["nas · music", "pc", "cloud"]);
        assert_eq!(found[1].path, PathBuf::from("\\\\pc"));
        assert_eq!(found[2].protocol, Some(Protocol::WebDavs));
        assert!(is_of(&found[0], &profile("smb://ana@NAS/music/rock")));
        assert!(!is_of(&found[0], &profile("smb://nas/films")));
        assert!(!is_of(&found[2], &profile("smb://cloud/x")));
        assert!(parse_unc("C:\\x").is_none() && parse_unc("\\\\?\\C:\\x").is_none());
    }

    #[test]
    fn mac_mounts_are_read() {
        let text = "/dev/disk3s1 on / (apfs, local, read-only)\n\
                    //ana@nas._smb._tcp.local/my%20music on /Volumes/my music (smbfs, nodev, mounted by ana)\n\
                    https://cloud.example/files/ on /Volumes/files (webdav, nodev)\n\
                    map auto_home on /System/Volumes/Data/home (autofs)\n";
        let found = parse_mac_mounts(text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].path, PathBuf::from("/Volumes/my music"));
        assert_eq!(found[0].title(), "ana@nas._smb._tcp.local · my music");
        assert_eq!(found[1].protocol, Some(Protocol::WebDavs));
        assert_eq!(found[1].host, "cloud.example");
    }

    #[test]
    fn errors_say_what_to_do() {
        assert_eq!(
            windows_error("code 8007052E\r\nEl nombre no es correcto."),
            tr("The server refused the user name or password.")
        );
        assert_eq!(windows_error("code 80004005\r\nAlgo falló.\r\n"), "Algo falló.");
        assert_eq!(
            mac_error("12:30: execution error: An error of type -5023 has occurred. (-5023)\n"),
            tr("The server refused the user name or password.")
        );
    }

    /// The build machines of Windows share their own disk with administrators.
    #[test]
    fn windows_opens_a_real_share() {
        if !cfg!(windows) || std::env::var_os("GITHUB_ACTIONS").is_none() {
            return;
        }
        let wait = Duration::from_secs(60);
        let disk = profile("smb://localhost/C$/Windows");
        let folder = mount(&disk, None, wait).unwrap();
        assert!(folder.join("System32").is_dir(), "{folder:?}");
        let now = mounted();
        let ours = now
            .iter()
            .find(|m| is_of(m, &disk))
            .unwrap_or_else(|| panic!("{now:?}"));
        assert!(server_of(&folder).is_some_and(|s| s.path == ours.path));
        unmount(&ours.uri()).unwrap();
        assert!(!mounted().iter().any(|m| is_of(m, &disk)));
        let wrong = mount(&profile("smb://nobody@127.0.0.1/C$"), Some("wrong ' ñ"), wait);
        assert_eq!(wrong.unwrap_err(), tr("The server refused the user name or password."));
    }

    /// The script has to be right for the system that reads it.
    #[test]
    fn macos_understands_the_script() {
        if !cfg!(target_os = "macos") || std::env::var_os("GITHUB_ACTIONS").is_none() {
            return;
        }
        let err = mount(
            &profile("dav://ana@127.0.0.1:9/x"),
            Some("a \"quote\""),
            Duration::from_secs(60),
        )
        .unwrap_err();
        assert!(!err.contains("syntax"), "{err}");
    }
}
