//! The icons of the system, as one more family. They are looked for away from the window: until
//! one is here, and when the system has none, Ferret's own is shown.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use crisol::egui;
use crossbeam_channel::Sender;

/// Whether this system has them.
pub(crate) const CAN: bool = cfg!(any(target_os = "linux", windows));
/// Sizes for which a picture is looked for, in pixels.
const SIZES: [u32; 6] = [16, 24, 32, 48, 96, 256];
/// Pictures kept at once.
const MOST: usize = 1500;

#[derive(Clone)]
enum Slot {
    Asked,
    Missing,
    Picture(egui::TextureHandle),
}

type Key = (String, u32);

struct Ask {
    key: Key,
    path: PathBuf,
    #[cfg(target_os = "linux")]
    folder: bool,
    ctx: egui::Context,
}

static SLOTS: LazyLock<Mutex<HashMap<Key, Slot>>> = LazyLock::new(Mutex::default);
static WORKER: LazyLock<Option<Sender<Ask>>> = LazyLock::new(|| {
    let (tx, rx) = crossbeam_channel::unbounded::<Ask>();
    let spawned = std::thread::Builder::new()
        .name("ferret-system-icons".into())
        .spawn(move || {
            #[cfg(target_os = "linux")]
            let theme = ferret_core::icon_theme::Theme::load();
            for ask in rx {
                #[cfg(target_os = "linux")]
                let slot = from_theme(&theme, &ask);
                #[cfg(not(target_os = "linux"))]
                let slot = from_shell(&ask);
                if let Ok(mut slots) = SLOTS.lock() {
                    slots.insert(ask.key, slot.unwrap_or(Slot::Missing));
                }
                ask.ctx.request_repaint();
            }
        });
    spawned.ok().map(|_| tx)
});

fn texture(ctx: &egui::Context, key: &Key, image: egui::ColorImage) -> Slot {
    let name = format!("ferret-system-{}-{}", key.0, key.1);
    // Shown at other sizes than its own.
    let options = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
    Slot::Picture(ctx.load_texture(name, image, options))
}

#[cfg(target_os = "linux")]
fn from_theme(theme: &ferret_core::icon_theme::Theme, ask: &Ask) -> Option<Slot> {
    /// More than this is not an icon.
    const LARGE: u64 = 4 * 1024 * 1024;
    let file = theme.picture(&ask.path, ask.folder, ask.key.1)?;
    let small = std::fs::metadata(&file).is_ok_and(|m| m.len() < LARGE);
    let bytes = small.then(|| std::fs::read(&file).ok()).flatten()?;
    if file.extension().is_some_and(|e| e == "svg") {
        // Its own ones, and not those of the window, which are drawn there.
        let mut icons = crisol::Icons::new();
        icons.register("system", bytes);
        let size = ask.key.1 as f32 / ask.ctx.pixels_per_point();
        return icons.texture_sized(&ask.ctx, "system", size).map(Slot::Picture);
    }
    let image = image::load_from_memory(&bytes).ok()?.into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    Some(texture(&ask.ctx, &ask.key, image))
}

#[cfg(windows)]
fn from_shell(ask: &Ask) -> Option<Slot> {
    let icon = file_icon_provider::get_file_icon(&ask.path, u16::try_from(ask.key.1).ok()?).ok()?;
    let size = [icon.width as usize, icon.height as usize];
    let whole = icon.pixels.len() == size[0] * size[1] * 4;
    let image = || egui::ColorImage::from_rgba_unmultiplied(size, &icon.pixels);
    whole.then(|| texture(&ask.ctx, &ask.key, image()))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn from_shell(_: &Ask) -> Option<Slot> {
    None
}

/// What has the same icon: files by the end of their name, and folders and programs each one.
fn kind_of(path: &Path, folder: bool) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    if folder {
        return format!("/{}", path.display());
    }
    let own = cfg!(windows) && [".exe", ".lnk", ".ico", ".url"].iter().any(|e| name.ends_with(e));
    if own {
        return path.display().to_string();
    }
    // Two ends, for `.tar.gz`; a name without them is a kind by itself, such as `makefile`.
    let mut ends = name.match_indices('.').map(|(at, _)| at).rev();
    let last = ends.next();
    match ends.next().filter(|at| name.len() - at <= 12).or(last) {
        Some(at) => name.get(at..).unwrap_or_default().to_owned(),
        None => name,
    }
}

/// The icon, when it is here.
pub(crate) fn icon(ctx: &egui::Context, path: &Path, folder: bool, size: f32) -> Option<egui::TextureHandle> {
    let pixels = (size * ctx.pixels_per_point()).ceil() as u32;
    let wanted = SIZES.into_iter().find(|s| *s >= pixels).unwrap_or(256);
    let key = (kind_of(path, folder), wanted);
    let slot = {
        let mut slots = SLOTS.lock().ok()?;
        if let Some(slot) = slots.get(&key) {
            slot.clone()
        } else {
            if slots.len() >= MOST {
                slots.clear();
            }
            slots.insert(key.clone(), Slot::Asked);
            let ask = Ask {
                key,
                path: path.to_path_buf(),
                #[cfg(target_os = "linux")]
                folder,
                ctx: ctx.clone(),
            };
            let _ = WORKER.as_ref()?.send(ask);
            return None;
        }
    };
    match slot {
        Slot::Asked | Slot::Missing => None,
        Slot::Picture(texture) => Some(texture),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_of_a_kind_share_the_icon() {
        let kind = |p: &str| kind_of(Path::new(p), false);
        assert_eq!(kind("/a/Photo.JPG"), kind("/b/other.jpg"));
        assert_eq!(kind("/a/x.tar.gz"), ".tar.gz");
        assert_eq!(kind("/a/a long name. with a dot.pdf"), ".pdf");
        assert_eq!(kind("/a/Makefile"), "makefile");
        assert_ne!(kind_of(Path::new("/a"), true), kind_of(Path::new("/b"), true));
    }
}
