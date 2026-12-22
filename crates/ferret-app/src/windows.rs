//! Moving tabs between windows of Ferret, each of which is a process of its own.
//!
//! No system tells a program where the windows of others are, and Wayland not even where
//! the pointer is. So a tab let go outside its window is offered in a small file: the
//! window that feels the pointer arrive takes it by removing the file. When nobody does,
//! the tab opens in a new window.
use ferret_core::i18n::tr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crisol::egui;

use crate::app::App;
use crate::tab::Location;

/// How long another window has to take the tab.
const OFFER: Duration = Duration::from_millis(700);

/// A tab on its way out.
pub struct Leaving {
    file: PathBuf,
    folder: PathBuf,
    until: f64,
}

fn offer(dir: &Path, folder: &Path) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let file = dir.join(format!("tab-{}.offer", std::process::id()));
    // Whole or not there: another window may read it at any moment.
    let temp = file.with_extension("part");
    fs::write(&temp, folder.as_os_str().as_encoded_bytes())?;
    fs::rename(&temp, &file)?;
    Ok(file)
}

/// Takes a tab offered by another window. Only one window can.
pub fn take_offer(dir: &Path, own: u32) -> Option<PathBuf> {
    let own = format!("tab-{own}.offer");
    for item in fs::read_dir(dir).ok()?.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if name == own || !name.starts_with("tab-") || !name.ends_with(".offer") {
            continue;
        }
        let path = item.path();
        let age = item.metadata().and_then(|m| m.modified()).ok();
        let fresh = age.is_some_and(|t| SystemTime::now().duration_since(t).is_ok_and(|a| a < OFFER * 2));
        let folder = fs::read_to_string(&path).ok();
        // Whoever removes the file has the tab.
        if fs::remove_file(&path).is_ok() && fresh {
            return folder.map(PathBuf::from).filter(|p| p.is_dir());
        }
    }
    None
}

impl App {
    fn offers_dir(&self) -> Option<PathBuf> {
        Some(self.config_dir.as_ref()?.join("dnd"))
    }

    /// A tab was let go outside the window.
    pub(crate) fn offer_tab(&mut self, i: usize) {
        let folder = self.tabs.get(i).and_then(|t| t.location.dir()).map(Path::to_path_buf);
        let Some(folder) = folder.filter(|_| self.tabs.len() > 1) else {
            self.toasts.info(tr("Only a folder tab can move to a new window"));
            return;
        };
        let now = self.ctx.input(|i| i.time);
        match self.offers_dir().map(|d| offer(&d, &folder)) {
            Some(Ok(file)) => {
                self.leaving = Some(Leaving {
                    file,
                    folder,
                    until: now + OFFER.as_secs_f64(),
                });
            }
            _ => self.open_in_new_window(folder),
        }
        self.drop_tab(i);
    }

    fn drop_tab(&mut self, i: usize) {
        self.tabs.remove(i);
        if self.active >= self.tabs.len() || self.active > i {
            self.active = self.active.saturating_sub(1);
        }
        self.sync_session_state();
        self.save_settings();
    }

    pub(crate) fn poll_windows(&mut self, ctx: &egui::Context) {
        if let Some(leaving) = &self.leaving {
            let taken = !leaving.file.exists();
            if taken || ctx.input(|i| i.time) >= leaving.until {
                // Nobody wanted it: whoever removes the file has the tab, here too.
                let ours = fs::remove_file(&leaving.file).is_ok();
                let folder = leaving.folder.clone();
                self.leaving = None;
                if ours {
                    self.open_in_new_window(folder);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        let arrived = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_))));
        let was_in = std::mem::replace(&mut self.pointer_in, ctx.input(|i| i.pointer.has_pointer()));
        if arrived
            && !was_in
            && let Some(folder) = self.offers_dir().and_then(|d| take_offer(&d, std::process::id()))
        {
            self.open_tab(Location::Dir(folder));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_window_takes_the_tab() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("ñandú");
        fs::create_dir(&folder).unwrap();
        let bus = tmp.path().join("bus");
        let file = offer(&bus, &folder).unwrap();
        assert_eq!(take_offer(&bus, std::process::id()), None, "not its own");
        assert!(file.exists());
        assert_eq!(take_offer(&bus, 0), Some(folder));
        assert_eq!(take_offer(&bus, 0), None);
        assert!(!file.exists());
    }
}
