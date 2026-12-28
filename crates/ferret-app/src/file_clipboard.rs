//! Files on the clipboard of the system, as other file managers put and take them. Text goes
//! with egui; here, the files themselves and whether they were cut.
use std::path::PathBuf;

use crate::app::Clip;

#[cfg(target_os = "linux")]
mod formats;
#[cfg(target_os = "linux")]
mod x11;

/// Puts files on the clipboard, and their paths as text. False when the system cannot.
#[cfg(target_os = "linux")]
pub fn write(paths: &[PathBuf], cut: bool) -> bool {
    use winit::platform::wayland;
    let formats = formats::all(paths, cut);
    if wayland::has_clipboard() {
        wayland::offer_clipboard(formats)
    } else {
        x11::offer(formats)
    }
}

/// The files on the clipboard, of this program or another one.
#[cfg(target_os = "linux")]
pub fn read() -> Option<Clip> {
    use winit::platform::wayland;
    if wayland::has_clipboard() {
        formats::read(wayland::read_clipboard)
    } else {
        formats::read(x11::read)
    }
}

#[cfg(windows)]
pub fn write(paths: &[PathBuf], cut: bool) -> bool {
    match ferret_confine::clipboard::write(paths, cut) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("the files were not put on the clipboard: {e}");
            false
        }
    }
}

#[cfg(windows)]
pub fn read() -> Option<Clip> {
    let (paths, cut) = ferret_confine::clipboard::read()?;
    Some(Clip { paths, cut })
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn write(_paths: &[PathBuf], _cut: bool) -> bool {
    false
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn read() -> Option<Clip> {
    None
}
