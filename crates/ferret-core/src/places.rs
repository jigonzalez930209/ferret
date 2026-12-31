//! Sidebar places: user folders, mounted volumes, trash and recent files.
use crate::i18n::tr;
use crate::trf;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub label: String,
    pub path: PathBuf,
    /// Lucide icon name.
    pub icon: &'static str,
}

/// The name of a user folder: the one it has on disk, but `translated` when that is only the
/// English name the system gave it, as Windows does with its own.
fn user_folder_label(path: &Path, translated: &str) -> String {
    let standard = ["Documents", "Downloads", "Music", "Pictures", "Videos", "Desktop"];
    match path.file_name().map(|n| n.to_string_lossy()) {
        Some(name) if !standard.contains(&&*name) => name.into_owned(),
        _ => translated.into(),
    }
}

/// XDG user directories that exist.
pub fn user_places() -> Vec<Place> {
    let candidates: [(Option<PathBuf>, &str, &'static str); 6] = [
        (dirs::document_dir(), tr("Documents"), "file-text"),
        (dirs::download_dir(), tr("Downloads"), "download"),
        (dirs::audio_dir(), tr("Music"), "music"),
        (dirs::picture_dir(), tr("Pictures"), "image"),
        (dirs::video_dir(), tr("Videos"), "film"),
        (dirs::desktop_dir(), tr("Desktop"), "monitor"),
    ];
    let home = dirs::home_dir();
    candidates
        .into_iter()
        .filter_map(|(path, label, icon)| {
            let path = path?;
            (path.is_dir() && Some(&path) != home.as_ref()).then(|| Place {
                label: user_folder_label(&path, label),
                path,
                icon,
            })
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volume {
    pub label: String,
    pub mount: PathBuf,
    pub fs_type: String,
    pub total: u64,
    pub free: u64,
    pub is_removable: bool,
    pub kind: DriveKind,
    /// The block device (`/dev/sdb1`), when known.
    pub device: Option<String>,
    /// Plugged in but not mounted (Linux without an automounter, or automount off):
    /// `mount` then holds the device path, and opening it mounts it first.
    pub unmounted: bool,
}

/// What kind of storage backs a volume, shown as a badge in My PC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DriveKind {
    Nvme,
    Ssd,
    Hdd,
    Usb,
    Network,
    #[default]
    Unknown,
}

impl DriveKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Nvme => "NVMe",
            Self::Ssd => "SSD",
            Self::Hdd => "HDD",
            Self::Usb => "USB",
            Self::Network => tr("Network"),
            Self::Unknown => tr("Disk"),
        }
    }

    /// Classifies a volume from its device name, file system and sysinfo's hints.
    pub fn classify(device: &str, fs_type: &str, removable: bool, rotational: Option<bool>) -> Self {
        const NETWORK: [&str; 7] = ["nfs", "nfs4", "cifs", "smb", "smbfs", "sshfs", "afpfs"];
        let fs = fs_type.to_ascii_lowercase();
        if NETWORK.contains(&fs.as_str()) || device.starts_with("//") || device.contains(":/") {
            Self::Network
        } else if removable {
            Self::Usb
        } else if device.contains("nvme") {
            Self::Nvme
        } else {
            match rotational {
                Some(true) => Self::Hdd,
                Some(false) => Self::Ssd,
                None => Self::Unknown,
            }
        }
    }
}

impl Volume {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }
}

/// File systems worth listing on Linux (pseudo, snap and overlay mounts are noise).
const REAL_FS: [&str; 24] = [
    "ext2",
    "ext3",
    "ext4",
    "btrfs",
    "bcachefs",
    "xfs",
    "zfs",
    "vfat",
    "msdos",
    "exfat",
    "ntfs",
    "ntfs3",
    "fuseblk",
    "f2fs",
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "apfs",
    "hfs",
    "hfsplus",
    "iso9660",
    "udf",
    "fuse.sshfs",
];

/// File systems a plugged-in device may carry that are not mountable as files.
const NOT_FILES: [&str; 6] = [
    "swap",
    "crypto_LUKS",
    "LVM2_member",
    "linux_raid_member",
    "zfs_member",
    "BitLocker",
];

/// A block device as `lsblk` reports it (Linux only).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockDev {
    pub path: String,
    pub label: String,
    pub fs_type: String,
    pub size: u64,
    pub mount: String,
    /// Removable media, hot-pluggable or on the USB / MMC bus.
    pub external: bool,
    pub rotational: Option<bool>,
}

/// Parses `lsblk -P -b -o PATH,LABEL,FSTYPE,SIZE,MOUNTPOINT,RM,HOTPLUG,TRAN,ROTA,TYPE` output.
/// A partition inherits the bus of its disk (TRAN is only set on the disk).
pub fn parse_lsblk(text: &str) -> Vec<BlockDev> {
    fn unescape(v: &str) -> String {
        let mut out = String::new();
        let mut rest = v;
        while let Some(i) = rest.find("\\x") {
            out.push_str(&rest[..i]);
            match rest.get(i + 2..i + 4).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(b) => {
                    out.push(b as char);
                    rest = &rest[i + 4..];
                }
                None => {
                    out.push('\\');
                    rest = &rest[i + 1..];
                }
            }
        }
        out.push_str(rest);
        out
    }
    let mut out = Vec::new();
    let mut disk_external = false;
    for line in text.lines() {
        let mut field = std::collections::HashMap::new();
        let mut rest = line.trim();
        while let Some(eq) = rest.find("=\"") {
            let key = rest[..eq].trim().to_owned();
            let after = &rest[eq + 2..];
            let Some(end) = after.find('"') else { break };
            field.insert(key, unescape(&after[..end]));
            rest = &after[end + 1..];
        }
        let get = |k: &str| field.get(k).cloned().unwrap_or_default();
        let flag = |k: &str| get(k) == "1";
        let tran = get("TRAN");
        let own = flag("RM") || flag("HOTPLUG") || matches!(tran.as_str(), "usb" | "mmc" | "ieee1394");
        if get("TYPE") == "disk" {
            disk_external = own;
        }
        out.push(BlockDev {
            path: get("PATH"),
            label: get("LABEL"),
            fs_type: get("FSTYPE"),
            size: get("SIZE").parse().unwrap_or(0),
            mount: get("MOUNTPOINT"),
            external: own || (get("TYPE") == "part" && disk_external),
            rotational: match get("ROTA").as_str() {
                "1" => Some(true),
                "0" => Some(false),
                _ => None,
            },
        });
    }
    out
}

/// Block devices from `lsblk` (empty where it does not exist).
pub fn block_devices() -> Vec<BlockDev> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let out = std::process::Command::new("lsblk")
        .args([
            "-P",
            "-b",
            "-o",
            "PATH,LABEL,FSTYPE,SIZE,MOUNTPOINT,RM,HOTPLUG,TRAN,ROTA,TYPE",
        ])
        .output();
    match out {
        Ok(o) if o.status.success() => parse_lsblk(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

/// External devices that carry a file system but are not mounted.
pub fn unmounted_volumes(devs: &[BlockDev]) -> Vec<Volume> {
    devs.iter()
        .filter(|d| {
            d.external
                && d.mount.is_empty()
                && d.size > 0
                && !d.fs_type.is_empty()
                && !NOT_FILES.contains(&d.fs_type.as_str())
                // A disk with partitions shows its partitions instead.
                && !devs.iter().any(|p| p.path != d.path && p.path.starts_with(&d.path) && !p.fs_type.is_empty())
        })
        .map(|d| Volume {
            label: if d.label.is_empty() {
                trf!(
                    "{format_size_short} drive",
                    format_size_short = format_size_short(d.size)
                )
            } else {
                d.label.clone()
            },
            mount: PathBuf::from(&d.path),
            fs_type: d.fs_type.clone(),
            total: d.size,
            free: 0,
            is_removable: true,
            kind: DriveKind::Usb,
            device: Some(d.path.clone()),
            unmounted: true,
        })
        .collect()
}

fn format_size_short(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 1.0 {
        format!("{gb:.0} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / 1e6)
    }
}

fn listed(mount: &Path, fs_type: &str) -> bool {
    if cfg!(windows) {
        return true;
    }
    if cfg!(target_os = "macos") {
        // The sealed system volume and its siblings live under /System/Volumes.
        return !mount.starts_with("/System/Volumes") || mount == Path::new("/System/Volumes/Data");
    }
    REAL_FS.contains(&fs_type)
        && !mount.starts_with("/boot")
        && !mount.starts_with("/snap")
        && !mount.starts_with("/var/snap")
}

/// Mounted disks with their free space (Windows drives, macOS volumes, Linux mounts).
/// Blocking: call from a worker.
pub fn volumes() -> Vec<Volume> {
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
        return Vec::new();
    };
    let devs = block_devices();
    let mut out: Vec<Volume> = Vec::new();
    for disk in disks.iter() {
        let mount = disk.mount_point().to_path_buf();
        let fs_type = disk.file_system().to_string_lossy().into_owned();
        if !listed(&mount, &fs_type) || out.iter().any(|v| v.mount == mount) || disk.total_space() == 0 {
            continue;
        }
        let name = disk.name().to_string_lossy().into_owned();
        let dev = devs.iter().find(|d| d.path == name || Path::new(&d.mount) == mount);
        let label = if mount == Path::new("/") || mount == Path::new("/System/Volumes/Data") {
            tr("File System").to_owned()
        } else if cfg!(windows) {
            let drive = mount.display().to_string();
            if name.is_empty() {
                drive
            } else {
                format!("{name} ({})", drive.trim_end_matches('\\'))
            }
        } else if let Some(d) = dev.filter(|d| !d.label.is_empty()) {
            // The disk's own name ("MY STICK") beats a mount folder like
            // /mnt/usb-Kingston_DataTraveler_3.0_D067E5…-0:0.
            d.label.clone()
        } else {
            mount
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.clone())
        };
        // sysinfo only reads the "removable media" flag, which most USB sticks and
        // every USB SSD leave at 0: lsblk also knows the bus and hot-plug flag.
        let removable = disk.is_removable() || dev.is_some_and(|d| d.external);
        let kind = DriveKind::classify(
            &name,
            &fs_type,
            removable,
            match disk.kind() {
                sysinfo::DiskKind::HDD => Some(true),
                sysinfo::DiskKind::SSD => Some(false),
                _ => None,
            },
        );
        out.push(Volume {
            label,
            mount,
            fs_type,
            total: disk.total_space(),
            free: disk.available_space(),
            is_removable: removable,
            kind,
            device: name.starts_with("/dev/").then(|| name.clone()),
            unmounted: false,
        });
    }
    out.extend(unmounted_volumes(&devs));
    for drive in crate::network_drives::mapped() {
        if !out.iter().any(|v| v.mount == drive.mount) {
            out.push(drive);
        }
    }
    out
}

/// The name of a folder, also of the root: "/" or, on Windows, its drive ("C:").
pub fn folder_name(path: &Path) -> String {
    if let Some(name) = path.file_name() {
        return name.to_string_lossy().into_owned();
    }
    let root = path.to_string_lossy();
    match root.trim_end_matches(['/', '\\']) {
        "" => "/".into(),
        drive => drive.to_owned(),
    }
}

/// A path of Windows as people and other programs write it, without the `\\?\` that
/// `canonicalize` puts before it.
pub fn strip_verbatim(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{unc}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

/// (total, available) bytes of the file system holding `path`: the disk with the
/// longest mount point that contains it.
pub fn space(path: &Path) -> Option<(u64, u64)> {
    let path = strip_verbatim(&path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    disks
        .iter()
        .filter(|d| path.starts_with(strip_verbatim(d.mount_point())))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| (d.total_space(), d.available_space()))
}

/// Recently used files from `~/.local/share/recently-used.xbel` (newest first).
pub fn recent_files(limit: usize) -> Vec<PathBuf> {
    let Some(file) = dirs::data_local_dir().map(|d| d.join("recently-used.xbel")) else {
        return Vec::new();
    };
    let Ok(text) = fs::read_to_string(file) else {
        return Vec::new();
    };
    let mut items: Vec<(String, PathBuf)> = Vec::new();
    for chunk in text.split("<bookmark ").skip(1) {
        let attr = |name: &str| {
            let key = format!("{name}=\"");
            let start = chunk.find(&key)? + key.len();
            let end = chunk.get(start..)?.find('"')? + start;
            chunk.get(start..end).map(str::to_owned)
        };
        let (Some(href), Some(modified)) = (attr("href"), attr("modified")) else {
            continue;
        };
        let Some(path) = href.strip_prefix("file://").map(percent_decode) else {
            continue;
        };
        let path = PathBuf::from(path);
        if path.exists() {
            items.push((modified, path));
        }
    }
    items.sort_by(|a, b| b.0.cmp(&a.0));
    items.dedup_by(|a, b| a.1 == b.1);
    items.into_iter().take(limit).map(|(_, p)| p).collect()
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(v) = u8::from_str_radix(hex, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LSBLK: &str = r#"PATH="/dev/nvme0n1" LABEL="" FSTYPE="" SIZE="500107862016" MOUNTPOINT="" RM="0" HOTPLUG="0" TRAN="nvme" ROTA="0" TYPE="disk"
PATH="/dev/nvme0n1p2" LABEL="" FSTYPE="ext4" SIZE="124999467008" MOUNTPOINT="/" RM="0" HOTPLUG="0" TRAN="" ROTA="0" TYPE="part"
PATH="/dev/nvme0n1p4" LABEL="Windows" FSTYPE="ntfs" SIZE="100000000000" MOUNTPOINT="" RM="0" HOTPLUG="0" TRAN="" ROTA="0" TYPE="part"
PATH="/dev/sda" LABEL="" FSTYPE="" SIZE="31004295168" MOUNTPOINT="" RM="0" HOTPLUG="1" TRAN="usb" ROTA="0" TYPE="disk"
PATH="/dev/sda1" LABEL="MY\x20STICK" FSTYPE="exfat" SIZE="31003246592" MOUNTPOINT="" RM="0" HOTPLUG="1" TRAN="" ROTA="0" TYPE="part"
PATH="/dev/sda2" LABEL="" FSTYPE="swap" SIZE="1000" MOUNTPOINT="" RM="0" HOTPLUG="1" TRAN="" ROTA="0" TYPE="part"
PATH="/dev/sdb" LABEL="CAM" FSTYPE="vfat" SIZE="8000000000" MOUNTPOINT="" RM="1" HOTPLUG="1" TRAN="usb" ROTA="0" TYPE="disk"
PATH="/dev/sdc1" LABEL="BACKUP" FSTYPE="ext4" SIZE="2000000000000" MOUNTPOINT="/media/u/BACKUP" RM="0" HOTPLUG="1" TRAN="" ROTA="1" TYPE="part"
PATH="/dev/sr0" LABEL="DVD" FSTYPE="iso9660" SIZE="4000000000" MOUNTPOINT="" RM="1" HOTPLUG="0" TRAN="sata" ROTA="1" TYPE="rom""#;

    #[test]
    fn lsblk_finds_unmounted_external_devices_only() {
        let devs = parse_lsblk(LSBLK);
        assert_eq!(devs.len(), 9);
        assert!(
            devs.iter().find(|d| d.path == "/dev/sda1").unwrap().external,
            "partition inherits USB"
        );
        let names: Vec<_> = unmounted_volumes(&devs)
            .into_iter()
            .map(|v| (v.label, v.mount))
            .collect();
        assert_eq!(
            names,
            [
                ("MY STICK".to_owned(), PathBuf::from("/dev/sda1")),
                ("CAM".to_owned(), PathBuf::from("/dev/sdb")),
                ("DVD".to_owned(), PathBuf::from("/dev/sr0")),
            ],
            "no internal Windows partition, no swap, no mounted disk, no bare disk with partitions"
        );
    }

    #[test]
    fn decode() {
        assert_eq!(percent_decode("/a%20b/%C3%B1"), "/a b/ñ");
    }

    #[test]
    fn root_has_space() {
        let (total, free) = space(&std::env::temp_dir()).unwrap();
        assert!(total >= free && total > 0);
    }

    #[test]
    fn strip_verbatim_handles_windows_prefix() {
        assert_eq!(
            strip_verbatim(Path::new(r"\\?\C:\Users\Temp")),
            PathBuf::from(r"C:\Users\Temp")
        );
        assert_eq!(
            strip_verbatim(Path::new(r"\\?\UNC\server\share\dir")),
            PathBuf::from(r"\\server\share\dir")
        );
        assert_eq!(strip_verbatim(Path::new("/tmp/test")), PathBuf::from("/tmp/test"));
    }
}

#[cfg(test)]
mod kind_tests {
    use super::DriveKind;

    #[test]
    fn classifies_drives() {
        assert_eq!(
            DriveKind::classify("/dev/nvme0n1p2", "ext4", false, Some(false)),
            DriveKind::Nvme
        );
        assert_eq!(
            DriveKind::classify("/dev/sda1", "ext4", false, Some(false)),
            DriveKind::Ssd
        );
        assert_eq!(
            DriveKind::classify("/dev/sdb1", "ntfs", false, Some(true)),
            DriveKind::Hdd
        );
        assert_eq!(DriveKind::classify("/dev/sdc1", "vfat", true, None), DriveKind::Usb);
        assert_eq!(
            DriveKind::classify("srv:/export", "nfs4", false, None),
            DriveKind::Network
        );
        assert_eq!(DriveKind::classify("C:", "NTFS", false, None), DriveKind::Unknown);
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn only_the_standard_english_names_are_translated() {
        let label = |p: &str| user_folder_label(Path::new(p), "Documentos");
        assert_eq!(label("/home/a/Documents"), "Documentos");
        assert_eq!(label("/home/a/Papers"), "Papers");
    }
}
