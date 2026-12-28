//! The drives of Windows: who uses them, their name, and the window to format them.
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::null;

use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, SetVolumeLabelW};
use windows_sys::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources, RmStartSession,
};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOVABLE;
use windows_sys::Win32::UI::Shell::{SHFMT_CANCEL, SHFMT_ERROR, SHFMT_ID_DEFAULT, SHFMT_NOFORMAT, SHFormatDrive};
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// Ends the session of the Restart Manager.
struct Session(u32);

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the session was started, and it ends only here.
        unsafe { RmEndSession(self.0) };
    }
}

/// The programs that have any of `files` open: their process and their name.
pub fn users_of(files: &[PathBuf]) -> io::Result<Vec<(u32, String)>> {
    let failed = |code: u32| io::Error::from_raw_os_error(code as i32);
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let mut session = 0;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: `key` has the room that is asked for, with its final zero.
    let code = unsafe { RmStartSession(&mut session, 0, key.as_mut_ptr()) };
    if code != ERROR_SUCCESS {
        return Err(failed(code));
    }
    let session = Session(session);
    let names: Vec<Vec<u16>> = files.iter().map(|f| wide(f.as_os_str())).collect();
    let pointers: Vec<*const u16> = names.iter().map(|n| n.as_ptr()).collect();
    // SAFETY: as many names as said, each with its final zero, alive during the call.
    let code = unsafe {
        RmRegisterResources(
            session.0,
            pointers.len() as u32,
            pointers.as_ptr(),
            0,
            null(),
            0,
            null(),
        )
    };
    if code != ERROR_SUCCESS {
        return Err(failed(code));
    }
    let mut room = 16u32;
    // Others can begin between two calls.
    for _ in 0..5 {
        // SAFETY: it is plain data, for which zeros are valid.
        let empty: RM_PROCESS_INFO = unsafe { std::mem::zeroed() };
        let mut found = vec![empty; room as usize];
        let (mut needed, mut count, mut reasons) = (0, room, 0);
        // SAFETY: `found` has room for `count`.
        let code = unsafe { RmGetList(session.0, &mut needed, &mut count, found.as_mut_ptr(), &mut reasons) };
        if code == ERROR_MORE_DATA {
            room = needed.saturating_add(8);
            continue;
        }
        if code != ERROR_SUCCESS {
            return Err(failed(code));
        }
        found.truncate(count as usize);
        let name = |p: &RM_PROCESS_INFO| {
            let end = p.strAppName.iter().position(|c| *c == 0);
            String::from_utf16_lossy(&p.strAppName[..end.unwrap_or(p.strAppName.len())])
        };
        return Ok(found.iter().map(|p| (p.Process.dwProcessId, name(p))).collect());
    }
    Ok(Vec::new())
}

/// Whether Windows says that its media can be taken out: a USB stick or a card. The disks of
/// USB are not.
pub fn is_removable(root: &Path) -> bool {
    let root = wide(root.as_os_str());
    // SAFETY: it ends in zero.
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOVABLE }
}

/// Another name for the drive at `root` (`E:\`).
pub fn set_label(root: &Path, label: &str) -> io::Result<()> {
    let (root, label) = (wide(root.as_os_str()), wide(label.as_ref()));
    // SAFETY: both end in zero.
    if unsafe { SetVolumeLabelW(root.as_ptr(), label.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The window of Windows to format the drive at `root`. It asks again, and the user begins
/// there. False if they did not format it. Any drive that is not removable is refused.
pub fn format_window(root: &Path) -> io::Result<bool> {
    let letter = match root.as_os_str().to_string_lossy().as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => letter.to_ascii_uppercase(),
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    if !is_removable(root) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // It has to have an owner: that of Ferret, where it was asked.
    // SAFETY: it asks for nothing.
    let owner = unsafe { GetForegroundWindow() };
    // SAFETY: the window exists, and the number is that of a drive that can be taken out.
    match unsafe { SHFormatDrive(owner, u32::from(letter - b'A'), SHFMT_ID_DEFAULT, 0) } {
        SHFMT_CANCEL => Ok(false),
        SHFMT_ERROR => Err(io::Error::other("it could not be formatted")),
        SHFMT_NOFORMAT => Err(io::Error::other("this drive cannot be formatted")),
        _ => Ok(true),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn who_has_a_file_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("abierto ñ.txt");
        let file = std::fs::File::create(&path).unwrap();
        let users = users_of(std::slice::from_ref(&path)).unwrap();
        assert!(users.iter().any(|(pid, _)| *pid == std::process::id()), "{users:?}");
        std::mem::drop(file);
        assert_eq!(users_of(&[path]).unwrap(), []);
    }

    #[test]
    fn the_disk_of_the_system_is_never_formatted() {
        assert!(!is_removable(Path::new(r"C:\")));
        assert!(format_window(Path::new(r"C:\")).is_err());
        assert!(format_window(Path::new(r"\\server\share")).is_err());
    }
}
