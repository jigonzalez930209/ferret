//! Files on the clipboard of Windows, as the Explorer puts and takes them.
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{GlobalFree, HGLOBAL, POINT};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY, DROPEFFECT_MOVE};
use windows_sys::Win32::UI::Shell::{DROPFILES, DragQueryFileW};

/// The clipboard, open for this program until it is dropped.
struct Open;

impl Open {
    fn new() -> io::Result<Self> {
        // Another program may have it for a moment.
        for _ in 0..10 {
            // SAFETY: without a window, the clipboard is of this thread.
            if unsafe { OpenClipboard(null_mut()) } != 0 {
                return Ok(Self);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Err(io::Error::last_os_error())
    }

    fn put(&self, format: u32, bytes: &[u8]) -> io::Result<()> {
        // SAFETY: the memory has room for `bytes`, is locked while it is written, and is either
        // given to the clipboard or freed.
        unsafe {
            let memory: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
            if memory.is_null() {
                return Err(io::Error::last_os_error());
            }
            let place = GlobalLock(memory).cast::<u8>();
            if place.is_null() {
                let error = io::Error::last_os_error();
                GlobalFree(memory);
                return Err(error);
            }
            place.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            GlobalUnlock(memory);
            if SetClipboardData(format, memory).is_null() {
                let error = io::Error::last_os_error();
                GlobalFree(memory);
                return Err(error);
            }
        }
        Ok(())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: it was opened by this thread.
        unsafe { CloseClipboard() };
    }
}

/// Says whether the files were cut.
fn effect_format() -> u32 {
    let name: Vec<u16> = "Preferred DropEffect\0".encode_utf16().collect();
    // SAFETY: the name has its final zero.
    unsafe { RegisterClipboardFormatW(name.as_ptr()) }
}

fn bytes(units: impl IntoIterator<Item = u16>) -> Vec<u8> {
    units.into_iter().flat_map(u16::to_ne_bytes).collect()
}

/// Puts files on the clipboard, and their paths as text.
pub fn write(paths: &[PathBuf], cut: bool) -> io::Result<()> {
    let head = DROPFILES {
        pFiles: size_of::<DROPFILES>() as u32,
        pt: POINT { x: 0, y: 0 },
        fNC: 0,
        fWide: 1,
    };
    // SAFETY: a plain structure without gaps (it is packed), read as bytes.
    let head = unsafe { std::slice::from_raw_parts((&raw const head).cast::<u8>(), size_of::<DROPFILES>()) };
    let mut files = head.to_vec();
    for path in paths {
        files.extend(bytes(path.as_os_str().encode_wide().chain([0])));
    }
    files.extend(bytes([0]));
    let text: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let text = bytes(text.join("\r\n").encode_utf16().chain([0]));
    let effect = if cut { DROPEFFECT_MOVE } else { DROPEFFECT_COPY };

    let open = Open::new()?;
    // SAFETY: the clipboard is open.
    if unsafe { EmptyClipboard() } == 0 {
        return Err(io::Error::last_os_error());
    }
    open.put(u32::from(CF_HDROP), &files)?;
    open.put(effect_format(), &effect.to_ne_bytes())?;
    open.put(u32::from(CF_UNICODETEXT), &text)
}

/// The files on the clipboard, and whether they were cut.
pub fn read() -> Option<(Vec<PathBuf>, bool)> {
    // SAFETY: it only asks.
    if unsafe { IsClipboardFormatAvailable(u32::from(CF_HDROP)) } == 0 {
        return None;
    }
    let _open = Open::new().ok()?;
    let mut paths = Vec::new();
    // SAFETY: the clipboard is open, so what it gives is valid; each name is read into a room of
    // the length that was asked before.
    unsafe {
        let files = GetClipboardData(u32::from(CF_HDROP));
        if files.is_null() {
            return None;
        }
        for i in 0..DragQueryFileW(files, u32::MAX, null_mut(), 0) {
            let length = DragQueryFileW(files, i, null_mut(), 0);
            let mut name = vec![0u16; length as usize + 1];
            let got = DragQueryFileW(files, i, name.as_mut_ptr(), length + 1);
            name.truncate(got as usize);
            paths.push(PathBuf::from(OsString::from_wide(&name)));
        }
    }
    (!paths.is_empty()).then(|| (paths, was_cut()))
}

/// With the clipboard open.
fn was_cut() -> bool {
    // SAFETY: the clipboard is open; the memory is locked while it is read, and it is as long as
    // the number.
    unsafe {
        let memory = GetClipboardData(effect_format());
        if memory.is_null() || GlobalSize(memory) < size_of::<u32>() {
            return false;
        }
        let place = GlobalLock(memory).cast::<u32>();
        if place == null::<u32>().cast_mut() {
            return false;
        }
        let effect = place.read_unaligned();
        GlobalUnlock(memory);
        effect & DROPEFFECT_MOVE != 0 && effect & DROPEFFECT_COPY == 0
    }
}
