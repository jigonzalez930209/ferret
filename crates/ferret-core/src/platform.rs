//! The few file-system facts that differ between Unix (Linux, macOS) and Windows,
//! behind one portable API. Everything else in Ferret uses `std` directly.
use crate::i18n::tr;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};

/// Permission bits as POSIX mode (`0o7777`). On Windows: 0o555 / 0o777 for folders,
/// 0o444 / 0o666 for files, from the read-only attribute.
pub fn mode(meta: &Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        meta.mode() & 0o7777
    }
    #[cfg(not(unix))]
    {
        let base = if meta.is_dir() { 0o555 } else { 0o444 };
        if meta.permissions().readonly() {
            base
        } else {
            base | 0o222
        }
    }
}

/// Owner and group ids; `None` where the platform has no such ids.
pub fn owner(meta: &Metadata) -> Option<(u32, u32)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((meta.uid(), meta.gid()))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

/// Whether the platform can edit every permission bit (Windows only has read-only).
pub const FULL_PERMISSIONS: bool = cfg!(unix);

/// Applies permission bits (`chmod`); on Windows, clearing every write bit sets the
/// read-only attribute and any write bit clears it.
pub fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o7777))
    }
    #[cfg(not(unix))]
    {
        let mut perms = fs::metadata(path)?.permissions();
        perms.set_readonly(mode & 0o222 == 0);
        fs::set_permissions(path, perms)
    }
}

/// Changes the owner and group of a file (`chown`), never following a link.
pub fn set_owner(path: &Path, uid: Option<u32>, gid: Option<u32>) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::lchown(path, uid, gid)
    }
    #[cfg(not(unix))]
    {
        let _ = (path, uid, gid);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// Opens a file or folder only to change its dates.
pub fn open_for_times(path: &Path) -> io::Result<fs::File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        // Needed to open folders.
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        fs::OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
    }
    #[cfg(not(windows))]
    {
        fs::File::open(path)
    }
}

/// Runs a system tool without a console window flashing on Windows.
pub fn hide_console(command: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// A (device, inode) identity to count hard links once; `None` when unknown.
pub fn file_id(meta: &Metadata) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (meta.nlink() > 1).then(|| (meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

/// The device (file system) holding a file; `None` where unknown (Windows).
pub fn device(meta: &Metadata) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(meta.dev())
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

/// Whether two paths name the same file system object.
pub fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
            (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        match (fs::canonicalize(a), fs::canonicalize(b)) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        }
    }
}

/// Creates a symbolic link at `link` pointing to `target`.
pub fn symlink(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        let resolved = link
            .parent()
            .map(|p| p.join(target))
            .unwrap_or_else(|| target.to_path_buf());
        if resolved.is_dir() {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (target, link);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            tr("symbolic links are not supported"),
        ))
    }
}

/// Opens a system terminal window with `dir` as its working directory.
pub fn open_in_terminal(dir: &Path) -> io::Result<()> {
    if !dir.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, tr("not a folder")));
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["-a", tr("Terminal")])
            .arg(dir)
            .spawn()
            .map(|_| ())
    }

    #[cfg(windows)]
    {
        if std::process::Command::new("wt")
            .arg("-d")
            .arg(dir)
            .current_dir(dir)
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
        std::process::Command::new("cmd")
            .args(["/c", "start", "", "cmd.exe"])
            .current_dir(dir)
            .spawn()
            .map(|_| ())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(term) = std::env::var_os("TERMINAL").filter(|v| !v.is_empty())
            && std::process::Command::new(term).current_dir(dir).spawn().is_ok()
        {
            return Ok(());
        }
        let candidates: &[(&str, &[&str])] = &[
            ("ptyxis", &["--tab", "--working-directory"]),
            ("kgx", &["--tab", "--working-directory"]),
            ("gnome-terminal", &["--working-directory"]),
            ("konsole", &["--new-tab", "--workdir"]),
            ("xfce4-terminal", &["--tab", "--working-directory"]),
            ("kitty", &["--directory"]),
            ("alacritty", &["--working-directory"]),
            ("wezterm", &["start", "--cwd"]),
            ("foot", &["--working-directory"]),
            ("tilix", &["--working-directory"]),
            ("terminator", &["--working-directory"]),
            ("mate-terminal", &["--working-directory"]),
            ("x-terminal-emulator", &[]),
            ("xterm", &[]),
        ];
        for (bin, args) in candidates {
            let mut cmd = std::process::Command::new(bin);
            cmd.current_dir(dir);
            if !args.is_empty() {
                cmd.args(*args).arg(dir);
            }
            if cmd.spawn().is_ok() {
                return Ok(());
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            tr("No terminal emulator found"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_in_terminal_rejects_missing_dir() {
        let missing = std::env::temp_dir().join("ferret-nonexistent-terminal-dir-12345");
        let err = open_in_terminal(&missing).err();
        assert!(err.is_some());
    }
}

/// Safely removes a drive: unmounts `mount` and, where the system supports it, powers
/// the device off so a USB stick or external disk can be unplugged.
pub fn eject(mount: &Path) -> io::Result<()> {
    use std::process::Command;
    let run = |cmd: &mut Command| -> io::Result<()> {
        let out = cmd.output()?;
        if out.status.success() {
            Ok(())
        } else {
            let msg = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            Err(io::Error::other(if msg.is_empty() {
                "the system refused (device busy?)".into()
            } else {
                msg
            }))
        }
    };

    #[cfg(target_os = "macos")]
    {
        run(Command::new("diskutil").arg("eject").arg(mount))
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let drive = mount.to_string_lossy().trim_end_matches('\\').to_owned();
        let script = format!(
            "(New-Object -comObject Shell.Application).Namespace(17).ParseName('{}').InvokeVerb('Eject')",
            drive.replace('\'', "")
        );
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW);
        run(&mut cmd)?;
        // The shell says nothing when it could not: the drive is still there.
        for _ in 0..40 {
            if std::fs::metadata(mount).is_err() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Err(io::Error::other("the system refused (device busy?)"))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // A device that was never mounted: just power it off.
        if let Some(dev) = mount.to_str().filter(|m| m.starts_with("/dev/")) {
            return run(Command::new("udisksctl").args(["power-off", "-b", &parent_disk(dev)]));
        }
        let device = device_of(mount);
        if let Some(dev) = &device
            && run(Command::new("udisksctl").args(["unmount", "-b", dev])).is_ok()
        {
            // Power-off is best effort: not every device supports it.
            let _ = run(Command::new("udisksctl").args(["power-off", "-b", &parent_disk(dev)]));
            return Ok(());
        }
        if run(Command::new("gio").args(["mount", "-u"]).arg(mount)).is_ok() {
            return Ok(());
        }
        run(Command::new("umount").arg(mount))
    }
}

/// Mounts a plugged-in device (`/dev/sdb1`) for the user, as the desktop's automounter
/// would, and returns where it landed. Linux: udisks (no root needed), then gio.
pub fn mount_device(device: &str) -> io::Result<PathBuf> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::process::Command;
        let attempt = |cmd: &mut Command| -> Result<String, String> {
            match cmd.output() {
                Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).into_owned()),
                Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_owned()),
                Err(e) => Err(e.to_string()),
            }
        };
        let first = attempt(Command::new("udisksctl").args(["mount", "-b", device]));
        // Mounted by someone else meanwhile (the automounter won the race): fine.
        let ok = first.is_ok()
            || first.as_ref().is_err_and(|e| e.contains("AlreadyMounted"))
            || attempt(Command::new("gio").args(["mount", "-d", device])).is_ok();
        if let Ok(out) = &first
            && let Some(at) = parse_mounted_at(out)
        {
            return Ok(at);
        }
        if ok && let Some(at) = mount_of(device) {
            return Ok(at);
        }
        Err(io::Error::other(
            first
                .err()
                .filter(|e| !e.is_empty())
                .unwrap_or_else(|| "the system refused".into()),
        ))
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let _ = device;
        Err(io::Error::other("mounting is done by the system on this platform"))
    }
}

/// `Mounted /dev/sdb1 at /run/media/u/STICK` (udisks 2.x; older ones end with a dot).
pub fn parse_mounted_at(out: &str) -> Option<PathBuf> {
    let at = out.trim().split_once(" at ")?.1.trim().trim_end_matches('.');
    (!at.is_empty()).then(|| PathBuf::from(at))
}

/// Where `device` is mounted, from `/proc/self/mounts`.
#[cfg(all(unix, not(target_os = "macos")))]
fn mount_of(device: &str) -> Option<PathBuf> {
    let table = fs::read_to_string("/proc/self/mounts").ok()?;
    table.lines().find_map(|line| {
        let mut f = line.split_whitespace();
        let dev = f.next()?;
        let at = f.next()?.replace("\\040", " ");
        (dev == device).then(|| PathBuf::from(at))
    })
}

/// The block device mounted at `mount`, from `/proc/self/mounts`.
#[cfg(all(unix, not(target_os = "macos")))]
fn device_of(mount: &Path) -> Option<String> {
    let table = fs::read_to_string("/proc/self/mounts").ok()?;
    table.lines().find_map(|line| {
        let mut f = line.split_whitespace();
        let dev = f.next()?;
        let at = f.next()?.replace("\\040", " ");
        (Path::new(&at) == mount && dev.starts_with("/dev/")).then(|| dev.to_owned())
    })
}

/// The whole disk of a partition: `/dev/sdb1` → `/dev/sdb`, `/dev/mmcblk0p1` →
/// `/dev/mmcblk0`.
pub fn parent_disk(dev: &str) -> String {
    let base = dev.trim_end_matches(|c: char| c.is_ascii_digit());
    if let Some(stem) = base.strip_suffix('p')
        && stem.chars().last().is_some_and(|c| c.is_ascii_digit())
    {
        return stem.to_owned();
    }
    base.to_owned()
}

#[cfg(test)]
mod mount_tests {
    use super::parse_mounted_at;
    use std::path::PathBuf;

    #[test]
    fn reads_udisks_output() {
        assert_eq!(
            parse_mounted_at("Mounted /dev/sdb1 at /run/media/me/MY STICK\n"),
            Some(PathBuf::from("/run/media/me/MY STICK"))
        );
        assert_eq!(
            parse_mounted_at("Mounted /dev/sdb1 at /media/x."),
            Some(PathBuf::from("/media/x"))
        );
        assert_eq!(parse_mounted_at("nope"), None);
    }
}

#[cfg(all(test, unix, not(target_os = "macos")))]
mod eject_tests {
    use super::parent_disk;

    #[test]
    fn finds_parent_disk() {
        assert_eq!(parent_disk("/dev/sdb1"), "/dev/sdb");
        assert_eq!(parent_disk("/dev/mmcblk0p1"), "/dev/mmcblk0");
        assert_eq!(parent_disk("/dev/nvme0n1p2"), "/dev/nvme0n1");
    }
}
