//! Navigation, tabs, split panes, session geometry and volume mounting/watching.
use std::path::{Path, PathBuf};

use crisol::components::prelude::*;
use crisol::egui;
use crisol::{WindowAction, apply_window_action};
use crossbeam_channel::Receiver;
use ferret_core::format;
use ferret_core::i18n::tr;
use ferret_core::places::{self, Volume};
use ferret_core::settings::{self, TabGroup, ViewMode};
use ferret_core::trf;
use ferret_core::worker::{self, Waker};

use crate::commands::Command;
use crate::tab::{Location, Tab};

use super::{App, OpDone, SidePane};

/// The saved tabs whose folder is still there.
pub(crate) fn tabs_of(saved: &[settings::SavedTab]) -> Vec<Tab> {
    let there = saved.iter().filter(|t| !ferret_core::reach::is_no_folder(&t.location));
    let open = |t: &settings::SavedTab| {
        let mut tab = Tab::new(Location::Dir(t.location.clone()), t.view);
        tab.pinned = t.pinned;
        tab.color.clone_from(&t.color);
        tab
    };
    there.map(open).collect()
}

impl App {
    /// Opens a plugged-in device that is not mounted yet: mounts it in the background,
    /// then navigates there (see `poll`).
    pub(super) fn mount_and_open(&mut self, device: PathBuf) {
        let dev = device.to_string_lossy().into_owned();
        self.last_mount = Some(device);
        if self.suppress_window_spawn {
            return;
        }
        self.toasts.info(trf!("Mounting {dev}…", dev = dev));
        self.mount_job = Some(worker::spawn("mount", self.waker.clone(), move |out, _| {
            out.send(
                ferret_core::platform::mount_device(&dev).map_err(|e| trf!("Cannot open {dev}: {e}", dev = dev, e = e)),
            );
        }));
    }

    /// Starts reading the details of the drive at `vol` (lsblk, mount options, SMART).
    pub(crate) fn load_device_info(&mut self, vol: &Volume) {
        if self.device_info_job.is_some() || self.device_info.as_ref().is_some_and(|(m, _, _)| *m == vol.mount) {
            return;
        }
        let vol = vol.clone();
        self.device_info_job = Some(worker::spawn("device-info", self.waker.clone(), move |out, _| {
            let info = ferret_core::devices::info(&vol);
            // SMART reads the whole disk, not the partition.
            let disk = ferret_core::platform::parent_disk(&info.device);
            let health = ferret_core::devices::health(&disk);
            out.send((vol.mount.clone(), info, health));
        }));
    }

    /// Tabs showing a folder on a drive about to go away move to My PC.
    pub fn leave_mount(&mut self, mount: &Path) {
        for tab in &mut self.tabs {
            if let Location::Dir(dir) = &tab.location
                && dir.starts_with(mount)
            {
                tab.location = Location::MyPc;
                tab.selected.clear();
            }
        }
        if self.selected_device.as_deref() == Some(mount) {
            self.selected_device = None;
        }
        // The folder watcher and listings of the active tab follow the new location.
        if self.tab().location == Location::MyPc {
            self.navigate(Location::MyPc);
        }
    }

    /// A removable drive just appeared: say so, with a button to open it.
    pub fn announce_plugged(&mut self, old: &[Volume], new: &[Volume]) {
        if old.is_empty() || !self.settings.notify_devices {
            return;
        }
        for v in ferret_core::devices::plugged_in(old, new) {
            let (title, cmd) = if v.unmounted {
                (
                    trf!("{what} plugged in", what = v.label),
                    Command::Go(Location::Dir(v.mount.clone())),
                )
            } else {
                (
                    trf!("{what} is ready", what = v.label),
                    Command::Go(Location::Dir(v.mount.clone())),
                )
            };
            let id = self.toasts.add(
                Toast::new(ToastKind::Info, title)
                    .description(format!("{} · {}", format::size(v.total), v.fs_type))
                    .action(tr("Open"))
                    .duration(8.0),
            );
            self.toast_actions.push((id, cmd));
        }
    }

    pub(crate) fn refresh_volumes(&mut self) {
        self.volumes_job = Some(worker::spawn("volumes", self.waker.clone(), |out, _| {
            out.send(places::volumes());
        }));
    }

    /// The other pane's folder, or failing that another tab, as the "copy to" target.
    fn other_dir(&self) -> Option<PathBuf> {
        if let Some(dir) = self.other.as_ref().and_then(SidePane::dir) {
            return Some(dir);
        }
        self.tabs
            .iter()
            .enumerate()
            .find(|(i, _)| *i != self.active)
            .and_then(|(_, t)| t.location.dir().map(Path::to_path_buf))
    }

    /// Where "Copy to…" starts: the other folder, which can be one of a server.
    pub(super) fn copy_target(&self) -> Option<PathBuf> {
        let other = self.other.as_ref().and_then(|side| side.tabs.get(side.active));
        if let Some((base, inner)) = other.and_then(|t| t.location.server())
            && self.tab().location.server().is_none()
        {
            return Some(ferret_core::net_client::address(base, inner));
        }
        self.other_dir().or_else(|| self.current_dir()).or_else(dirs::home_dir)
    }

    /// Opens the second pane on the folder in front, or closes it.
    pub(super) fn toggle_split(&mut self) {
        if self.other.is_some() {
            self.other = None;
            self.more.clear();
            self.slot = 0;
        } else {
            let location = self.tab().location.clone();
            let view = self.tab().view;
            let mut side = SidePane::new(location, view);
            side.reload(&self.settings, &self.history, &self.waker);
            self.other = Some(side);
        }
        self.sync_session_state();
        self.save_settings();
    }

    /// Exchanges which pane is in front. Does not write settings.
    pub(crate) fn swap_panes(&mut self) {
        let Some(side) = self.other.as_mut() else {
            return;
        };
        std::mem::swap(&mut self.tabs, &mut side.tabs);
        std::mem::swap(&mut self.active, &mut side.active);
        std::mem::swap(&mut self.closed_tabs, &mut side.closed_tabs);
        std::mem::swap(&mut self.preview, &mut self.other_preview);
        std::mem::swap(&mut self.preview_tools, &mut self.other_preview_tools);
        std::mem::swap(&mut self.settings.show_preview, &mut self.other_show_preview);
        std::mem::swap(&mut self.slot, &mut side.slot);
    }

    /// The pane on the other side becomes the one with the keyboard.
    pub(crate) fn focus_other(&mut self) {
        self.swap_panes();
        self.path_edit = None;
        self.sync_session_state();
        self.save_settings();
    }

    pub(super) fn restore_other_pane(&mut self) {
        if !self.settings.split_open {
            return;
        }
        let fallback = self
            .current_dir()
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")));
        let saved = self.settings.other_tabs.clone();
        let mut tabs = tabs_of(&saved);
        if tabs.is_empty() {
            let view = self.settings.view_for(&fallback);
            tabs.push(Tab::new(Location::Dir(fallback), view));
        }
        let active = self.settings.other_active.min(tabs.len() - 1);
        let mut side = SidePane {
            tabs,
            active,
            closed_tabs: Vec::new(),
            slot: 1,
            show_preview: false,
        };
        side.reload(&self.settings, &self.history, &self.waker);
        self.other = Some(side);
        self.restore_more_panes();
    }

    /// Changes the open tabs for those of `group`. The ones that were open can come back.
    pub(crate) fn open_tab_group(&mut self, group: &TabGroup) {
        let tabs = tabs_of(&group.tabs);
        if tabs.is_empty() {
            self.toast_result(Err(trf!("The folders of {name} are not there now", name = group.name)));
            return;
        }
        self.sync_session_state();
        let before = TabGroup::of(&self.settings, tr("The tabs before"));
        let more = || group.more_panes.iter().flat_map(|p| &p.tabs);
        let all = group.tabs.len() + group.other_tabs.len() + more().count();
        let there = |t: &&settings::SavedTab| !ferret_core::reach::is_no_folder(&t.location);
        let missing = all
            - group
                .tabs
                .iter()
                .chain(&group.other_tabs)
                .chain(more())
                .filter(there)
                .count();
        self.active = group.active.min(tabs.len() - 1);
        self.tabs = tabs;
        self.slot = 0;
        self.path_edit = None;
        self.other = None;
        self.more.clear();
        self.settings.focused_right = false;
        self.settings.pane_slots = group.slots;
        self.settings.more_panes.clone_from(&group.more_panes);
        self.settings.pane_layout = group.pane_layout;
        self.settings.split_open = group.split;
        self.settings.other_tabs.clone_from(&group.other_tabs);
        self.settings.other_active = group.other_active;
        self.restore_other_pane();
        self.reload_current();
        self.sync_session_state();
        self.save_settings();
        let text = if missing == 0 {
            group.name.clone()
        } else {
            trf!(
                "{name}: folders that are not there now: {n}",
                name = group.name,
                n = missing
            )
        };
        if !before.tabs.is_empty() {
            let toast = Toast::new(ToastKind::Info, text).action(tr("Back")).duration(8.0);
            let id = self.toasts.add(toast);
            self.toast_actions.push((id, Command::OpenTabGroup(Box::new(before))));
        }
    }

    /// The remembered view mode of the folder now shown.
    pub(crate) fn restore_view(&mut self) {
        let Some(place) = self.tab().location.place() else {
            return;
        };
        // A map stays a map through folders that have nothing of their own to say.
        if self.tab().view != ViewMode::Map || self.settings.has_own_view(&place) {
            self.tab_mut().view = self.settings.view_for(&place);
        }
    }

    pub fn navigate(&mut self, location: Location) {
        let location = location.resolved(&self.tab().location);
        if location != Location::MyPc {
            self.selected_device = None;
        }
        if let Some(to) = location.place() {
            // A map stays a map going into or out of its folders.
            let along = self.tab().view == ViewMode::Map
                && !self.settings.has_own_view(&to)
                && self
                    .tab()
                    .location
                    .dir()
                    .is_some_and(|from| to.starts_with(from) || from.starts_with(&to));
            if !along {
                self.tab_mut().view = self.settings.view_for(&to);
            }
        }
        self.follow_in_other(&location);
        if let Location::Dir(dir) = &location {
            self.remember_folder(dir);
        }
        self.tab_mut().go(location, true);
        self.path_edit = None;
        self.reload_current();
        self.sync_session_state();
        self.save_settings();
    }

    pub fn sync_session_state(&mut self) {
        if self.chooser.is_some() {
            return;
        }
        self.settings.open_tabs = saved_tabs(&self.tabs);
        self.settings.active_tab = self.active.min(self.settings.open_tabs.len().saturating_sub(1));
        self.settings.split_open = self.other.is_some();
        self.settings.split_ratio = (self.split_ratio * 100.0).round().clamp(22.0, 78.0) as u8;
        self.settings.split_ratio_down = (self.split_ratio_down * 100.0).round().clamp(22.0, 78.0) as u8;
        self.settings.focused_right = self.focused_right();
        self.settings.pane_slots = [self.slot, self.other.as_ref().map_or(1, |side| side.slot)];
        self.settings.more_panes = self
            .more
            .iter()
            .map(|side| settings::PaneTabs {
                slot: side.slot,
                active: side.active,
                tabs: saved_tabs(&side.tabs),
            })
            .collect();
        if let Some(side) = &self.other {
            self.settings.other_tabs = saved_tabs(&side.tabs);
            self.settings.other_active = side.active.min(self.settings.other_tabs.len().saturating_sub(1));
        }
        self.settings.sidebar_open = self.sidebar;
        self.settings.map_mode = self.map_mode.as_str().to_string();
    }

    pub(super) fn sync_window_geometry(&mut self, ctx: &egui::Context) {
        if self.chooser.is_some() {
            return;
        }
        let (outer, inner, maximized, close_requested, now) = ctx.input(|i| {
            (
                i.viewport().outer_rect,
                i.viewport().inner_rect,
                i.viewport().maximized.unwrap_or(false),
                i.viewport().close_requested(),
                i.time,
            )
        });
        if !close_requested && now - self.last_window_sync < 0.5 {
            return;
        }
        self.last_window_sync = now;
        let mut changed = false;
        if self.settings.window_maximized != maximized {
            self.settings.window_maximized = maximized;
            changed = true;
        }
        if !maximized {
            if let Some(rect) = outer {
                let pos = [rect.min.x.round() as i32, rect.min.y.round() as i32];
                if self.settings.window_pos != Some(pos) {
                    self.settings.window_pos = Some(pos);
                    changed = true;
                }
            }
            if let Some(rect) = inner {
                let w = rect.width().round().clamp(720.0, u16::MAX as f32) as u16;
                let h = rect.height().round().clamp(480.0, u16::MAX as f32) as u16;
                if self.settings.window_size != Some([w, h]) {
                    self.settings.window_size = Some([w, h]);
                    changed = true;
                }
            }
        }
        if changed || close_requested {
            self.sync_session_state();
            self.save_settings();
        }
    }

    /// Selects, in this tab, what differs from the next tab's folder: files only here,
    /// newer here, or of a different size. The toast tells what was found.
    pub(super) fn compare_with_next_tab(&mut self) {
        use ferret_core::compare::{Diff, compare};
        if self.tabs.len() < 2 {
            self.toasts.info(tr("Open a second tab to compare folders."));
            return;
        }
        let other = (self.active + 1) % self.tabs.len();
        let diffs = compare(&self.tabs[self.active].entries, &self.tabs[other].entries);
        let count = |d: Diff| diffs.iter().filter(|(_, x)| *x == d).count();
        let (only_here, only_there) = (count(Diff::OnlyLeft), count(Diff::OnlyRight));
        let (newer, older, size) = (
            count(Diff::LeftNewer),
            count(Diff::RightNewer),
            count(Diff::SizeDiffers),
        );
        let here: std::collections::BTreeSet<&str> = diffs
            .iter()
            .filter(|(_, d)| matches!(d, Diff::OnlyLeft | Diff::LeftNewer | Diff::SizeDiffers))
            .map(|(n, _)| n.as_str())
            .collect();
        let selected: std::collections::BTreeSet<PathBuf> = self.tabs[self.active]
            .entries
            .iter()
            .filter(|e| here.contains(e.name.as_str()))
            .map(|e| e.path.clone())
            .collect();
        self.tabs[self.active].selected = selected;
        self.toasts.info(trf!(
            "Compared with tab {x}: {only_here} only here, {only_there} only there, {newer} newer here, {older} newer there, {size} different size",
            x = other + 1,
            only_here = only_here,
            only_there = only_there,
            newer = newer,
            older = older,
            size = size
        ));
    }

    pub(crate) fn resort_all(&mut self) {
        let settings = &self.settings;
        let other = self
            .other
            .iter_mut()
            .chain(&mut self.more)
            .flat_map(|s| s.tabs.iter_mut());
        for tab in self.tabs.iter_mut().chain(other) {
            tab.resort(settings.sort_for(tab.location.place().as_deref()));
        }
    }

    pub(crate) fn open_tab(&mut self, location: Location) {
        let location = location.resolved(&self.tab().location);
        let view = location
            .place()
            .map(|d| self.settings.view_for(&d))
            .unwrap_or(self.settings.view);
        self.tabs.push(Tab::new(location, view));
        self.active = self.tabs.len() - 1;
        self.reload_current();
        self.sync_session_state();
        self.save_settings();
    }

    pub(super) fn close_tab(&mut self, ctx: &egui::Context, i: usize) {
        if self.tabs.len() <= 1 {
            self.sync_session_state();
            self.save_settings();
            apply_window_action(ctx, WindowAction::Close);
            return;
        }
        if self.tabs.get(i).is_some_and(|t| t.pinned) {
            self.toasts.info(tr("This tab is pinned. Unpin it to close it."));
            return;
        }
        if i < self.tabs.len() {
            let removed = self.tabs.remove(i);
            self.closed_tabs.push((removed.location, removed.view));
            if self.closed_tabs.len() > 16 {
                self.closed_tabs.remove(0);
            }
            if self.active >= self.tabs.len() || self.active > i {
                self.active = self.active.saturating_sub(1);
            }
            self.sync_session_state();
            self.save_settings();
        }
    }

    /// Opens a folder in place or a file with its default application. The kind comes
    /// from the listing, so no file-system call happens here.
    pub fn open(&mut self, path: PathBuf) {
        let is_dir = self.tab().shown().iter().find(|e| e.path == path).map(|e| e.is_dir());
        if is_dir != Some(true) && self.choose_file(&path) {
            return;
        }
        if let Some((archive, _)) = self.tab().location.archive() {
            let archive = archive.to_path_buf();
            let inner = crate::tab::archive_inner(&archive, &path).unwrap_or_default();
            if is_dir == Some(true) {
                self.navigate(Location::Archive(archive, inner));
            } else {
                self.open_archive_entry(archive, inner);
            }
            return;
        }
        if self.tab().location.server().is_some() && is_dir != Some(true) {
            self.open_from_server(&path);
        } else if is_dir == Some(true) {
            self.navigate(Location::Dir(path));
        } else if self.open_here(&path) {
            self.remember_file(&path);
        } else if self.settings.browse_archives && ferret_core::archive::browse_as_folder(&path) {
            // Archives open like folders (read-only); "Open with Default App" still works.
            self.navigate(Location::Archive(path, String::new()));
        } else {
            self.open_default(&path);
        }
    }

    pub fn open_default(&mut self, path: &Path) {
        if self.open_from_server(path) {
            return;
        }
        self.remember_file(path);
        let path = path.to_path_buf();
        self.run_op(move || OpDone {
            result: open::that_detached(&path)
                .map(|()| String::new())
                .map_err(|e| format!("{}: {e}", path.display())),
            select: None,
            rename: false,
            undo: None,
        });
    }

    pub(crate) fn open_in_new_window(&mut self, path: PathBuf) {
        self.last_window_launch = Some(path.clone());
        if self.suppress_window_spawn {
            return;
        }
        let result = std::env::current_exe()
            .and_then(|exe| std::process::Command::new(exe).arg(&path).spawn())
            .map(|_| ());
        if let Err(e) = result {
            self.toasts.error(trf!("Cannot open new window: {e}", e = e));
        }
    }

    /// Its folder, with it selected.
    pub(crate) fn go_to_item(&mut self, path: PathBuf) {
        if let Some(parent) = path.parent().map(Path::to_path_buf) {
            self.navigate(Location::Dir(parent));
            self.tab_mut().select_after_load = Some(path);
        }
    }

    pub(super) fn open_in_terminal(&mut self, path: Option<PathBuf>) {
        let Some(dir) = path.or_else(|| self.current_dir()) else {
            return;
        };
        self.last_terminal_launch = Some(dir.clone());
        if self.suppress_window_spawn {
            return;
        }
        let chosen = self.settings.terminal.clone();
        self.run_op(move || OpDone {
            result: ferret_core::terminals::open(&dir, &chosen)
                .map(|()| String::new())
                .map_err(|e| trf!("Cannot open terminal: {e}", e = e)),
            select: None,
            rename: false,
            undo: None,
        });
    }
}

/// Polls mounted volumes in the background and wakes the UI whenever a device is mounted or unmounted.
pub(super) fn watch_volumes(enabled: bool, waker: Waker) -> Receiver<Vec<Volume>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    if !enabled {
        return rx;
    }
    let spawned = std::thread::Builder::new()
        .name("ferret-volumes".into())
        .spawn(move || {
            let key = |volumes: &[Volume]| -> Vec<(PathBuf, String, String, bool)> {
                volumes
                    .iter()
                    .map(|v| (v.mount.clone(), v.label.clone(), v.fs_type.clone(), v.unmounted))
                    .collect()
            };
            let mut last = key(&places::volumes());
            loop {
                // A plugged-in device shows up within a second.
                std::thread::sleep(std::time::Duration::from_secs(1));
                let now = places::volumes();
                let now_key = key(&now);
                if now_key != last {
                    last = now_key;
                    match tx.try_send(now) {
                        Ok(()) => waker(),
                        Err(crossbeam_channel::TrySendError::Full(_)) => {}
                        Err(crossbeam_channel::TrySendError::Disconnected(_)) => break,
                    }
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("volume watcher not started: {e}");
    }
    rx
}

/// The tabs with a folder, as they are kept for the next session.
fn saved_tabs(tabs: &[Tab]) -> Vec<settings::SavedTab> {
    tabs.iter()
        .filter_map(|t| {
            t.location.dir().map(|d| settings::SavedTab {
                location: d.to_path_buf(),
                view: t.view,
                pinned: t.pinned,
                color: t.color.clone(),
            })
        })
        .collect()
}
