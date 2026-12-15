//! Sidebar places: user folders, mounted volumes, trash and recent files.
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub label: String,
    pub path: PathBuf,
    /// Lucide icon name.
    pub icon: &'static str,
}

/// XDG user directories that exist.
pub fn user_places() -> Vec<Place> {
    let candidates: [(Option<PathBuf>, &str, &'static str); 6] = [
        (dirs::document_dir(), "Documents", "file-text"),
        (dirs::download_dir(), "Downloads", "download"),
        (dirs::audio_dir(), "Music", "music"),
        (dirs::picture_dir(), "Pictures", "image"),
        (dirs::video_dir(), "Videos", "film"),
        (dirs::desktop_dir(), "Desktop", "monitor"),
    ];
    let home = dirs::home_dir();
    candidates
        .into_iter()
        .filter_map(|(path, label, icon)| {
            let path = path?;
            (path.is_dir() && Some(&path) != home.as_ref()).then(|| Place {
                label: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| label.into()),
                path,
                icon,
            })
        })
        .collect()
}

/// The freedesktop trash files folder.
pub fn trash_dir() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("Trash/files"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub label: String,
    pub mount: PathBuf,
    pub fs_type: String,
    pub total: u64,
    pub free: u64,
    pub is_removable: bool,
}

impl Volume {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }
}

/// File systems worth listing on Linux (pseudo, snap and overlay mounts are noise).
const REAL_FS: [&str; 16] = [
    "ext2", "ext3", "ext4", "btrfs", "xfs", "zfs", "vfat", "exfat", "ntfs", "ntfs3", "fuseblk", "f2fs", "nfs", "cifs",
    "apfs", "hfs",
];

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
    let mut out: Vec<Volume> = Vec::new();
    for disk in disks.iter() {
        let mount = disk.mount_point().to_path_buf();
        let fs_type = disk.file_system().to_string_lossy().into_owned();
        if !listed(&mount, &fs_type) || out.iter().any(|v| v.mount == mount) || disk.total_space() == 0 {
            continue;
        }
        let name = disk.name().to_string_lossy().into_owned();
        let label = if mount == Path::new("/") || mount == Path::new("/System/Volumes/Data") {
            "File System".to_owned()
        } else if cfg!(windows) {
            let drive = mount.display().to_string();
            if name.is_empty() {
                drive
            } else {
                format!("{name} ({})", drive.trim_end_matches('\\'))
            }
        } else {
            mount
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or(name)
        };
        out.push(Volume {
            label,
            mount,
            fs_type,
            total: disk.total_space(),
            free: disk.available_space(),
            is_removable: disk.is_removable(),
        });
    }
    out
}

fn strip_verbatim(path: &Path) -> PathBuf {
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
