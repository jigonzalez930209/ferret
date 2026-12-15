//! The few file-system facts that differ between Unix (Linux, macOS) and Windows,
//! behind one portable API. Everything else in Ferret uses `std` directly.
use std::fs::{self, Metadata};
use std::io;
use std::path::Path;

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
            "symbolic links are not supported",
        ))
    }
}

/// Opens a system terminal window with `dir` as its working directory.
pub fn open_in_terminal(dir: &Path) -> io::Result<()> {
    if !dir.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "not a folder"));
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["-a", "Terminal"])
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
        Err(io::Error::new(io::ErrorKind::NotFound, "No terminal emulator found"))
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
