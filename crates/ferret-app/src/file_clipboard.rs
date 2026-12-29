//! Files on the clipboard of the system, as other file managers put and take them. Text goes
//! with egui; here, the files themselves and whether they were cut.
use std::path::PathBuf;

use crate::app::Clip;

#[cfg(target_os = "linux")]
mod formats;
#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
mod x11_drag;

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

/// Files start being dragged on X11, inside the window.
#[cfg(target_os = "linux")]
pub fn prepare_x11(paths: &[PathBuf]) {
    if winit::platform::wayland::has_clipboard() {
        return;
    }
    let mut formats = formats::all(paths, false);
    // What a target of X11 looks for, and no more than three.
    formats.retain(|(f, _)| f.starts_with("text/"));
    x11_drag::prepare(formats);
}

/// They were let go inside the window.
#[cfg(target_os = "linux")]
pub fn forget_x11() {
    x11_drag::forget();
}

/// They go out of the window. False when there is no X11.
#[cfg(target_os = "linux")]
pub fn drag_x11(badge: Option<&winit::platform::wayland::DragIcon>) -> bool {
    let badge = badge.and_then(|b| {
        Some(x11_drag::Badge {
            width: b.width.try_into().ok()?,
            height: b.height.try_into().ok()?,
            pixels: b.argb8888.clone(),
        })
    });
    x11_drag::start(badge)
}

#[cfg(windows)]
pub fn write(paths: &[PathBuf], cut: bool) -> bool {
    // Many programs do not take them with `\\?\`.
    let paths: Vec<PathBuf> = paths.iter().map(|p| ferret_core::places::strip_verbatim(p)).collect();
    match ferret_confine::clipboard::write(&paths, cut) {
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
