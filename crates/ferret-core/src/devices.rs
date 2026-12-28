//! What a drive is, who is using it and how healthy it is; phones, cameras and cloud
//! drives that GVFS mounts; and which drives were just plugged in.
use crate::i18n::tr;
use crate::trf;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::places::Volume;

/// The details shown for a drive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceInfo {
    pub device: String,
    pub uuid: String,
    pub label: String,
    pub fs_type: String,
    pub model: String,
    pub serial: String,
    pub read_only: bool,
    /// Behind LUKS (or another dm-crypt layer).
    pub encrypted: bool,
    /// Options it is mounted with (`rw,nosuid,…`).
    pub options: String,
}

/// Reads `lsblk -J -o NAME,PATH,UUID,LABEL,FSTYPE,RO,TYPE,MODEL,SERIAL` for `device`,
/// walking up to its disk for the model and to dm-crypt parents for encryption.
pub fn parse_lsblk_json(json: &str, device: &str) -> Option<DeviceInfo> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    fn walk<'a>(nodes: &'a [serde_json::Value], device: &str, chain: &mut Vec<&'a serde_json::Value>) -> bool {
        for n in nodes {
            chain.push(n);
            if n.get("path").and_then(|p| p.as_str()) == Some(device) {
                return true;
            }
            if let Some(kids) = n.get("children").and_then(|c| c.as_array())
                && walk(kids, device, chain)
            {
                return true;
            }
            chain.pop();
        }
        false
    }
    let mut chain = Vec::new();
    walk(v.get("blockdevices")?.as_array()?, device, &mut chain);
    let node = *chain.last()?;
    let s = |n: &serde_json::Value, k: &str| n.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
    let first = |k: &str| {
        chain
            .iter()
            .rev()
            .map(|n| s(n, k))
            .find(|v| !v.trim().is_empty())
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    Some(DeviceInfo {
        device: device.to_owned(),
        uuid: s(node, "uuid"),
        label: s(node, "label"),
        fs_type: s(node, "fstype"),
        model: first("model"),
        serial: first("serial"),
        read_only: node.get("ro").and_then(serde_json::Value::as_bool).unwrap_or(false),
        encrypted: chain
            .iter()
            .any(|n| s(n, "type") == "crypt" || s(n, "fstype") == "crypto_LUKS" || s(n, "fstype") == "BitLocker"),
        options: String::new(),
    })
}

/// The options `mount` is mounted with, from `/proc/self/mounts`.
pub fn parse_mount_options(mounts: &str, mount: &Path) -> Option<String> {
    let want = mount.to_string_lossy();
    mounts.lines().find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        let point = f.get(1)?.replace("\\040", " ");
        if point == want {
            f.get(3).map(|o| (*o).to_owned())
        } else {
            None
        }
    })
}

/// Everything known about the drive behind `vol` (Linux: lsblk and /proc/mounts).
pub fn info(vol: &Volume) -> DeviceInfo {
    let device = vol.device.clone().unwrap_or_default();
    let mut info = Command::new("lsblk")
        .args(["-J", "-o", "NAME,PATH,UUID,LABEL,FSTYPE,RO,TYPE,MODEL,SERIAL"])
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| parse_lsblk_json(&String::from_utf8_lossy(&o.stdout), &device))
        .unwrap_or_else(|| DeviceInfo {
            device: device.clone(),
            label: vol.label.clone(),
            fs_type: vol.fs_type.clone(),
            ..DeviceInfo::default()
        });
    if let Ok(mounts) = std::fs::read_to_string("/proc/self/mounts")
        && let Some(opts) = parse_mount_options(&mounts, &vol.mount)
    {
        info.read_only |= opts.split(',').any(|o| o == "ro");
        info.options = opts;
    }
    info
}

/// A program keeping a drive busy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub pid: u32,
    pub name: String,
}

/// Reads `fuser -m` output: process ids, each perhaps followed by access letters.
pub fn parse_fuser(text: &str) -> Vec<u32> {
    let mut pids: Vec<u32> = text
        .split_whitespace()
        .filter_map(|w| w.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse().ok())
        .collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// Programs with files open on the drive mounted at `mount`: those of its first files.
#[cfg(windows)]
pub fn holders(mount: &Path) -> Vec<Holder> {
    /// For each question. A stick can have a million files, and the user waits.
    const AT_ONCE: usize = 500;
    let until = Instant::now() + Duration::from_secs(6);
    let mut found: Vec<Holder> = Vec::new();
    let walk = ignore::WalkBuilder::new(mount).standard_filters(false).build();
    let files = walk.flatten().filter(|e| e.file_type().is_some_and(|t| t.is_file()));
    let mut files = files.map(ignore::DirEntry::into_path).peekable();
    while files.peek().is_some() && Instant::now() < until {
        let some: Vec<PathBuf> = files.by_ref().take(AT_ONCE).collect();
        match ferret_confine::drives::users_of(&some) {
            Ok(users) => found.extend(users.into_iter().map(|(pid, name)| Holder { pid, name })),
            Err(e) => log::warn!("who uses {}: {e}", mount.display()),
        }
    }
    found.sort_by_key(|h| h.pid);
    found.dedup_by_key(|h| h.pid);
    found
}

/// Programs with files open on the drive mounted at `mount` (Linux: `fuser`).
#[cfg(not(windows))]
pub fn holders(mount: &Path) -> Vec<Holder> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let Ok(out) = Command::new("fuser").arg("-m").arg(mount).output() else {
        return Vec::new();
    };
    // The ids go to standard output, the path and letters to standard error.
    parse_fuser(&String::from_utf8_lossy(&out.stdout))
        .into_iter()
        .map(|pid| Holder {
            pid,
            name: std::fs::read_to_string(format!("/proc/{pid}/comm"))
                .map(|s| s.trim().to_owned())
                .unwrap_or_else(|_| trf!("process {pid}", pid = pid)),
        })
        .collect()
}

/// "Used by Firefox, bash and 2 more": for an eject that failed because of them.
pub fn describe_holders(holders: &[Holder]) -> String {
    let mut names: Vec<&str> = holders.iter().map(|h| h.name.as_str()).collect();
    names.dedup();
    match names.as_slice() {
        [] => String::new(),
        [a] => trf!("Used by {a}", a = a),
        [a, b] => trf!("Used by {a} and {b}", a = a, b = b),
        [a, b, c] => trf!("Used by {a}, {b} and {c}", a = a, b = b, c = c),
        [a, b, rest @ ..] => trf!("Used by {a}, {b} and {n} more", a = a, b = b, n = rest.len()),
    }
}

/// How a drive says it is doing (SMART).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Health {
    pub passed: bool,
    pub temperature_c: Option<i64>,
    pub power_on_hours: Option<u64>,
    /// NVMe: share of the rated writes used up.
    pub percentage_used: Option<u8>,
    pub model: String,
}

impl Health {
    pub fn summary(&self) -> String {
        let mut parts = vec![
            if self.passed {
                tr("Healthy")
            } else {
                tr("Failing: back it up now")
            }
            .to_owned(),
        ];
        if let Some(t) = self.temperature_c {
            parts.push(format!("{t} °C"));
        }
        if let Some(h) = self.power_on_hours {
            parts.push(trf!("{x} days in use", x = h / 24));
        }
        if let Some(p) = self.percentage_used {
            parts.push(trf!("{p}% worn", p = p));
        }
        parts.join(" · ")
    }
}

/// Reads `smartctl --json -H -A` output.
pub fn parse_smart(json: &str) -> Option<Health> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let passed = v.pointer("/smart_status/passed")?.as_bool()?;
    Some(Health {
        passed,
        temperature_c: v.pointer("/temperature/current").and_then(serde_json::Value::as_i64),
        power_on_hours: v.pointer("/power_on_time/hours").and_then(serde_json::Value::as_u64),
        percentage_used: v
            .pointer("/nvme_smart_health_information_log/percentage_used")
            .and_then(serde_json::Value::as_u64)
            .map(|p| p.min(255) as u8),
        model: v
            .get("model_name")
            .and_then(|m| m.as_str())
            .unwrap_or_default()
            .to_owned(),
    })
}

/// SMART health of the disk holding `device`, when `smartctl` is installed and may
/// read it (usually it needs administrator rights; then this is None).
pub fn health(device: &str) -> Option<Health> {
    if device.is_empty() || !crate::media::has_tool("smartctl") {
        return None;
    }
    let out = Command::new("smartctl")
        .args(["--json", "-H", "-A", device])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    parse_smart(&String::from_utf8_lossy(&out.stdout))
}

/// What a GVFS mount is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GvfsKind {
    Phone,
    Camera,
    IPhone,
    Cloud,
}

impl GvfsKind {
    pub fn icon(self) -> &'static str {
        match self {
            Self::Phone | Self::IPhone => "smartphone",
            Self::Camera => "camera",
            Self::Cloud => "cloud",
        }
    }
}

/// A phone, camera or cloud drive that GVFS knows about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GvfsDevice {
    pub name: String,
    pub kind: GvfsKind,
    /// Its folder, when mounted.
    pub path: Option<PathBuf>,
    /// The address to mount it with (`mtp://Pixel_7_1234/`).
    pub uri: String,
}

fn kind_of(scheme: &str) -> Option<GvfsKind> {
    Some(match scheme {
        "mtp" => GvfsKind::Phone,
        "gphoto2" => GvfsKind::Camera,
        "afc" => GvfsKind::IPhone,
        "google-drive" | "onedrive" => GvfsKind::Cloud,
        _ => return None,
    })
}

/// A GVFS mount folder name (`mtp:host=Google_Pixel_7_1234`) as a device.
pub fn parse_gvfs_dir(path: &Path) -> Option<GvfsDevice> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let (scheme, rest) = name.split_once(':')?;
    let kind = kind_of(scheme)?;
    let mut host = String::new();
    let mut user = String::new();
    for pair in rest.split(',') {
        match pair.split_once('=') {
            Some(("host", v)) => host = crate::places::percent_decode(v),
            Some(("user", v)) => user = crate::places::percent_decode(v),
            _ => {}
        }
    }
    let shown = match kind {
        GvfsKind::Cloud if !user.is_empty() => format!("{user}@{host}"),
        _ => host.replace('_', " "),
    };
    Some(GvfsDevice {
        name: shown,
        kind,
        path: Some(path.to_path_buf()),
        uri: format!(
            "{scheme}://{}/",
            if user.is_empty() {
                host
            } else {
                format!("{user}@{host}")
            }
        ),
    })
}

/// Volumes in `gio mount -li` output that are phones or cameras (mounted or not).
pub fn parse_gio_volumes(text: &str) -> Vec<GvfsDevice> {
    let mut out = Vec::new();
    let mut name: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Volume(") {
            name = rest.split_once("): ").map(|(_, n)| n.trim().to_owned());
        } else if let Some(root) = trimmed.strip_prefix("activation_root=")
            && let Some(n) = name.take()
            && let Some((scheme, _)) = root.split_once("://")
            && let Some(kind) = kind_of(scheme)
        {
            out.push(GvfsDevice {
                name: n,
                kind,
                path: None,
                uri: root.to_owned(),
            });
        }
    }
    out
}

/// Phones, cameras and cloud drives: those mounted and those GVFS can mount.
pub fn gvfs_devices() -> Vec<GvfsDevice> {
    #[cfg(target_os = "linux")]
    if crate::kio::in_use() {
        return crate::kio::devices();
    }
    let mut all: Vec<GvfsDevice> = crate::remote::gvfs_root()
        .and_then(|root| std::fs::read_dir(root).ok())
        .map(|read| read.flatten().filter_map(|e| parse_gvfs_dir(&e.path())).collect())
        .unwrap_or_default();
    if crate::media::has_tool("gio")
        && let Some(text) = run_with_timeout(Command::new("gio").args(["mount", "-li"]), Duration::from_secs(3))
    {
        for v in parse_gio_volumes(&text) {
            let same = |d: &GvfsDevice| d.uri.trim_end_matches('/') == v.uri.trim_end_matches('/');
            if !all.iter().any(same) {
                all.push(v);
            }
        }
    }
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

fn run_with_timeout(cmd: &mut Command, timeout: Duration) -> Option<String> {
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return None,
        }
    }
    reader.join().ok()
}

/// Drives in `now` that were not in `before`: just plugged in (removable ones only,
/// so mounting a partition by hand does not announce itself).
pub fn plugged_in(before: &[Volume], now: &[Volume]) -> Vec<Volume> {
    now.iter()
        .filter(|v| v.is_removable)
        .filter(|v| {
            !before
                .iter()
                .any(|b| b.mount == v.mount || (b.device.is_some() && b.device == v.device))
        })
        .cloned()
        .collect()
}
