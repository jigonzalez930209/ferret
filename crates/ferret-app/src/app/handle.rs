//! Central `App::handle` command dispatcher.
use std::path::{Path, PathBuf};

use crisol::components::prelude::*;
use crisol::egui;
use crisol::{WindowAction, apply_window_action};
use ferret_core::entry::SortDir;
use ferret_core::i18n::tr;
use ferret_core::settings::{self, ViewMode};
use ferret_core::undo::Step;
use ferret_core::{format, trf};

use crate::commands::Command;
use crate::details::Details;
use crate::plugins;
use crate::tab::{Location, Rename, Tab};

use super::appearance::step_scale;
use super::{App, Clip, OpDone, Prompt, PromptKind, SettingsPage};

impl App {
    pub fn handle(&mut self, ctx: &egui::Context, command: Command) {
        if self.server_command(&command) {
            return;
        }
        // Inside an archive everything is read-only: say how to get the files out.
        if self.tab().location.archive().is_some()
            && matches!(
                command,
                Command::NewFolder
                    | Command::NewFile
                    | Command::Rename
                    | Command::BatchRename
                    | Command::Cut
                    | Command::Copy
                    | Command::Paste
                    | Command::CopyTo
                    | Command::MoveTo
                    | Command::Trash
                    | Command::DeletePermanently
                    | Command::CompressTo
                    | Command::SetLabel(_)
            )
        {
            self.toasts.info(tr(
                "Archives are read-only here: use Extract Here or Extract To… to get files out",
            ));
            return;
        }
        match command {
            Command::Go(Location::Dir(path)) if self.volumes.iter().any(|v| v.unmounted && v.mount == path) => {
                self.mount_and_open(path);
            }
            Command::Go(location) => self.navigate(location),
            Command::Open(path) if self.is_broken(&path) => {}
            Command::Open(path) => self.open(path),
            Command::OpenSelection => {
                let selected = self.tab().selected_paths();
                if let [one] = selected.as_slice() {
                    if self.is_broken(one) {
                        return;
                    }
                    self.open(one.clone());
                } else if self.chooser.is_some() {
                    self.accept_choice(ctx);
                } else {
                    for p in selected {
                        self.open_default(&p);
                    }
                }
            }
            Command::OpenWithDefault => {
                for p in self.tab().selected_paths() {
                    self.open_default(&p);
                }
            }
            Command::Back => {
                let tab = self.tab_mut();
                if let Some(prev) = tab.back.pop() {
                    let here = tab.location.clone();
                    tab.forward.push(here);
                    tab.go(prev, false);
                    self.restore_view();
                    self.reload_current();
                }
            }
            Command::Forward => {
                let tab = self.tab_mut();
                if let Some(next) = tab.forward.pop() {
                    let here = tab.location.clone();
                    tab.back.push(here);
                    tab.go(next, false);
                    self.restore_view();
                    self.reload_current();
                }
            }
            Command::Up if self.tab().location.archive().is_some() => {
                if let Some((archive, inner)) = self.tab().location.archive() {
                    let archive = archive.to_path_buf();
                    let up = match inner.rsplit_once('/') {
                        Some((parent, _)) => Location::Archive(archive, parent.to_owned()),
                        None if !inner.is_empty() => Location::Archive(archive, String::new()),
                        None => {
                            let parent = archive.parent().map(Path::to_path_buf).unwrap_or_default();
                            self.tab_mut().select_after_load = Some(archive);
                            Location::Dir(parent)
                        }
                    };
                    self.navigate(up);
                }
            }
            Command::Up if self.tab().location.server().is_some() => {
                if let Some((base, inner)) = self.tab().location.server()
                    && !inner.is_empty()
                {
                    let up = inner.rsplit_once('/').map_or("", |(parent, _)| parent);
                    let (from, up) = (
                        ferret_core::net_client::address(base, inner),
                        Location::Server(base.to_owned(), up.to_owned()),
                    );
                    self.tab_mut().select_after_load = Some(from);
                    self.navigate(up);
                }
            }
            Command::Up => {
                if let Some(parent) = self.current_dir().and_then(|d| d.parent().map(Path::to_path_buf)) {
                    self.navigate(Location::Dir(parent));
                }
            }
            Command::Home => {
                if let Some(home) = dirs::home_dir() {
                    self.navigate(Location::Dir(home));
                }
            }
            Command::Refresh => {
                self.sizes.forget();
                self.reload_current();
                self.refresh_volumes();
                if self.tab().location == Location::MyPc
                    && let Some(mount) = self.selected_device.clone()
                {
                    self.sizes.measure(&mount, 1, true);
                }
            }
            Command::EditPath => {
                self.path_edit = Some(
                    self.current_dir()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
                self.focus_path_edit = true;
            }
            Command::Find if self.preview_tools.hovered && self.preview.loaded.is_some() => {
                self.preview_tools.search.get_or_insert_with(String::new);
            }
            Command::Find => self.focus_filter = true,
            Command::CompareFiles => self.open_diff(),
            Command::NewTab => {
                use ferret_core::settings::NewTab;
                let same = self.tab().location.clone();
                let location = match self.settings.new_tab {
                    NewTab::Same => same,
                    NewTab::Home => dirs::home_dir().map_or(same, Location::Dir),
                    NewTab::MyPc => Location::MyPc,
                };
                self.open_tab(location);
            }
            Command::TogglePinTab => self.handle(ctx, Command::TogglePinTabAt(self.active)),
            Command::CloseOtherTabs | Command::CloseTabsToRight => {
                let keep = self.active;
                let right_only = command == Command::CloseTabsToRight;
                let mut i = self.tabs.len();
                while i > 0 {
                    i -= 1;
                    let skip = i == keep || self.tabs[i].pinned || (right_only && i < keep);
                    if skip {
                        continue;
                    }
                    let removed = self.tabs.remove(i);
                    self.closed_tabs.push((removed.location, removed.view));
                    if i < self.active {
                        self.active -= 1;
                    }
                }
                self.closed_tabs.truncate(16);
                self.sync_session_state();
                self.save_settings();
            }
            Command::MoveTabLeft | Command::MoveTabRight => {
                let to = if command == Command::MoveTabLeft {
                    self.active.checked_sub(1)
                } else {
                    Some(self.active + 1).filter(|n| *n < self.tabs.len())
                };
                if let Some(to) = to {
                    self.tabs.swap(self.active, to);
                    self.active = to;
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::TogglePinTabAt(i) => {
                if i < self.tabs.len() {
                    let pinned = !self.tabs[i].pinned;
                    self.tabs[i].pinned = pinned;
                    // Pinned tabs live together at the left; keep the active tab selected.
                    let active_id = self.active;
                    let count = self.tabs.iter().filter(|t| t.pinned).count();
                    let target = if pinned { count - 1 } else { count };
                    if target != i {
                        let tab = self.tabs.remove(i);
                        self.tabs.insert(target, tab);
                        self.active = if active_id == i {
                            target
                        } else if i < active_id && target >= active_id {
                            active_id - 1
                        } else if i > active_id && target <= active_id {
                            active_id + 1
                        } else {
                            active_id
                        };
                    }
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::OfferTab(i) if !self.suppress_window_spawn => self.offer_tab(i),
            Command::OfferTab(i) => self.handle(ctx, Command::TearOffTab(i)),
            Command::TearOffTab(i) => {
                if self.tabs.len() > 1
                    && let Some(dir) = self.tabs.get(i).and_then(|t| t.location.dir()).map(Path::to_path_buf)
                {
                    self.open_in_new_window(dir);
                    if !self.suppress_window_spawn {
                        self.tabs.remove(i);
                        if self.active >= self.tabs.len() || self.active > i {
                            self.active = self.active.saturating_sub(1);
                        }
                        self.sync_session_state();
                        self.save_settings();
                    }
                } else {
                    self.toasts.info(tr("Only a folder tab can move to a new window"));
                }
            }
            Command::MoveTab(from, to) => {
                let pinned_count = self.tabs.iter().filter(|t| t.pinned).count();
                // Pinned tabs stay in the pinned group, the rest stay after it.
                let to = match self.tabs.get(from).map(|t| t.pinned) {
                    Some(true) => to.min(pinned_count.saturating_sub(1)),
                    _ => to.max(pinned_count),
                };
                if from < self.tabs.len() && to < self.tabs.len() && from != to {
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    self.active = if self.active == from {
                        to
                    } else if from < self.active && to >= self.active {
                        self.active - 1
                    } else if from > self.active && to <= self.active {
                        self.active + 1
                    } else {
                        self.active
                    };
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::CompareWithNextTab if self.other.is_some() => self.compare_panes(),
            Command::CompareWithNextTab => self.compare_with_next_tab(),
            Command::SyncToOther => self.open_sync(),
            Command::SyncPairs => self.open_pairs(),
            Command::SwapPanes => {
                if let Some(side) = &mut self.other {
                    // The folders change sides; the keyboard stays with its folder.
                    std::mem::swap(&mut self.slot, &mut side.slot);
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::OpenInOtherPane(dir) => self.open_in_other(dir),
            Command::MoveTabToOtherPane(i) => self.move_tab_to_other(i),
            Command::MoveTabToPane(i, slot) => self.move_tab_to_pane(i, slot),
            Command::TabToNewPane(i) => self.add_pane(Some(i)),
            Command::ToggleSyncPanes => {
                self.settings.sync_panes = !self.settings.sync_panes;
                self.save_settings();
                self.toasts.info(if self.settings.sync_panes {
                    tr("Both folders move and scroll together")
                } else {
                    tr("Each folder moves on its own")
                });
            }
            Command::SetTabColor(i, color) => {
                if let Some(tab) = self.tabs.get_mut(i) {
                    tab.color = color;
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::ToggleFolderSort => {
                if let Some(dir) = self.current_dir() {
                    let key = dir.to_string_lossy().into_owned();
                    let now = self.sort();
                    if self.settings.folder_sorts.remove(&key).is_some() {
                        self.settings.folder_columns.remove(&key);
                    } else {
                        self.settings
                            .folder_columns
                            .insert(key.clone(), self.settings.list_columns);
                        let own = settings::FolderSort {
                            key: now.key,
                            dir: now.dir,
                        };
                        self.settings.folder_sorts.insert(key, own);
                    }
                    self.resort_all();
                    self.save_settings();
                }
            }
            Command::ForgetFolder => {
                if let Some(dir) = self.current_dir() {
                    self.settings.forget_folder(&dir);
                    self.restore_view();
                    self.resort_all();
                    self.save_settings();
                    self.toasts.info(tr("This folder uses the general settings again"));
                }
            }
            Command::Reveal(path) => self.go_to_item(path),
            Command::RevealInNewTab(path) => {
                if let Some(parent) = path.parent().map(Path::to_path_buf) {
                    self.open_tab(Location::Dir(parent));
                    self.tab_mut().select_after_load = Some(path);
                }
            }
            Command::UpdatePlugins => self.update_all_plugins(),
            Command::Attributes => self.open_attributes(),
            Command::UndoHistory => self.undo_history_open = true,
            Command::ClearHistory => self.clear_history(),
            Command::DuplicateTab => {
                let location = self.tab().location.clone();
                let view = self.tab().view;
                self.tabs.push(Tab::new(location, view));
                self.active = self.tabs.len() - 1;
                self.reload_current();
                self.sync_session_state();
                self.save_settings();
            }
            Command::ReopenClosedTab => {
                if let Some((location, view)) = self.closed_tabs.pop() {
                    self.tabs.push(Tab::new(location, view));
                    self.active = self.tabs.len() - 1;
                    self.reload_current();
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::NextTab => {
                if self.tabs.len() > 1 {
                    let next = (self.active + 1) % self.tabs.len();
                    self.handle(ctx, Command::SelectTab(next));
                }
            }
            Command::PrevTab => {
                if self.tabs.len() > 1 {
                    let prev = if self.active == 0 {
                        self.tabs.len() - 1
                    } else {
                        self.active - 1
                    };
                    self.handle(ctx, Command::SelectTab(prev));
                }
            }
            Command::OpenInNewTab(path) => self.open_tab(Location::Dir(path)),
            Command::OpenInNewWindow(path) => self.open_in_new_window(path),
            Command::OpenInTerminal(path) => self.open_in_terminal(path),
            Command::Eject(mount) => {
                let name = mount.display().to_string();
                self.last_eject = Some(mount.clone());
                self.leave_mount(&mount);
                if self.suppress_window_spawn {
                    return;
                }
                self.toasts.info(trf!("Ejecting {name}…", name = name));
                self.run_op(move || OpDone {
                    result: ferret_core::platform::eject(&mount)
                        .map(|()| trf!("{name} can be removed safely", name = name))
                        .map_err(|e| {
                            // Say who keeps it busy, so they can be closed.
                            let who = ferret_core::devices::describe_holders(&ferret_core::devices::holders(&mount));
                            if who.is_empty() {
                                trf!("Cannot eject {name}: {e}", name = name, e = e)
                            } else {
                                trf!(
                                    "Cannot eject {name}: {who}. Close them and try again.",
                                    name = name,
                                    who = who
                                )
                            }
                        }),
                    select: None,
                    rename: false,
                    undo: None,
                });
            }
            Command::DriveTool(task, mount) => self.open_drive_tool(task, &mount),
            Command::ExtractHere => self.extract_here(),
            Command::ExtractTo => self.extract_to_prompt(),
            Command::CompressTo => self.open_compress(),
            Command::TestArchive => self.test_archives(),
            Command::ImageOp(op) => self.run_image_op(op),
            Command::ResizeImages => self.resize_images_prompt(),
            Command::ConvertTo => self.open_convert_menu(ctx),
            Command::ConvertInto(format) => self.convert_into(&format),
            Command::ForgetConvert => self.convert_menu = None,
            Command::ToggleColumn(id) => self.toggle_column(id),
            Command::Cleanup(tab) => self.open_cleanup(tab),
            Command::AutomationRules => self.open_rules(),
            Command::RuleProposals => {
                self.open_rules();
                self.automation.tab = crate::automation_ui::AutoTab::Inbox;
            }
            Command::ConnectServer(profile) => self.open_connect(profile),
            Command::ConnectProfile(i) => {
                self.open_saved_server(i);
            }
            Command::ConnectDiscovered(uri) => {
                self.open_connect(None);
                if let Some(d) = &mut self.remote.dialog {
                    d.profile = ferret_core::remote::Profile::parse(&uri).unwrap_or_default();
                    d.address = uri;
                }
            }
            Command::OpenDevice(uri, name) => self.connect_uri(uri, name, None),
            Command::DisconnectServer(uri) => self.disconnect(uri),
            Command::RemoveProfile(i) => self.remove_profile(i),
            Command::UsageReport => {
                if self.current_dir().is_some() {
                    self.usage.open = true;
                    if self.tab().view != ViewMode::Map {
                        self.handle(ctx, Command::SetView(ViewMode::Map));
                    }
                }
            }
            Command::ToggleGallery => {
                self.settings.gallery = !self.settings.gallery;
                if self.settings.gallery && self.tab().view != ViewMode::Grid {
                    self.handle(ctx, Command::SetView(ViewMode::Grid));
                }
                self.save_settings();
            }
            Command::CopyText(text) => {
                ctx.copy_text(text.clone());
                self.toasts.info(trf!("Copied {text}", text = text));
            }
            Command::CloseTab(i) => self.close_tab(ctx, i),
            Command::CloseCurrentTab => self.close_tab(ctx, self.active),
            Command::SelectTab(i) => {
                if i < self.tabs.len() {
                    self.active = i;
                    if self.tab().entries.is_empty() && self.tab().loading.is_none() {
                        self.reload_current();
                    }
                    self.sync_session_state();
                    self.save_settings();
                }
            }
            Command::SelectAll => self.tab_mut().select_all(),
            Command::NewFromTemplate(template) => self.new_from_template(template),
            Command::UseAsTemplate => self.use_as_template(),
            Command::OpenTemplates => self.open_templates(),
            Command::MakeLink(kind) => self.link_selection(kind),
            Command::PasteLink => self.paste_link(),
            Command::FollowLink(link) => self.follow_link(link),
            Command::MenuMore => {}
            Command::ArrangeMenu => self.arrange_menu(ctx),
            Command::AsAdmin(task) => self.as_admin(task),
            Command::DropAs(what) => self.drop_as(what),
            Command::ForgetDrop => self.dropped = None,
            Command::NewFolder | Command::NewFile => {
                if self.current_dir().or_else(|| self.server_folder()).is_some() {
                    let folder = command == Command::NewFolder;
                    self.prompt = Some(Prompt {
                        kind: if folder {
                            PromptKind::NewFolder
                        } else {
                            PromptKind::NewFile
                        },
                        text: if folder {
                            tr("New Folder").into()
                        } else {
                            "New File.txt".into()
                        },
                        error: None,
                    });
                }
            }
            Command::SetLabel(label) => {
                let paths = self.tab().selected_paths();
                if !paths.is_empty() {
                    let before = paths
                        .iter()
                        .map(|p| (p.clone(), self.settings.file_labels.get(&*p.to_string_lossy()).cloned()))
                        .collect();
                    self.record_step(
                        Step::Label {
                            before,
                            after: label.clone(),
                        },
                        None,
                    );
                    ferret_core::labels::set(&mut self.settings.file_labels, &paths, label.as_deref());
                    self.save_settings();
                }
            }
            Command::SaveFilterAsCollection => {
                let query = self.tab().filter.trim().to_owned();
                if query.is_empty() {
                    self.toasts.info(tr(
                        "Type a filter first (for example: ext:pdf size:>1MB), then save it.",
                    ));
                } else {
                    let root = self.current_dir();
                    let name: String = query.chars().take(28).collect();
                    self.settings.collections.push(settings::Collection {
                        name: name.clone(),
                        query,
                        root,
                    });
                    self.save_settings();
                    self.toasts
                        .success(trf!("Saved smart collection \"{name}\"", name = name));
                }
            }
            Command::RunCollection(i) => {
                if let Some(c) = self.settings.collections.get(i).cloned() {
                    let root = c
                        .root
                        .clone()
                        .or_else(dirs::home_dir)
                        .unwrap_or_else(|| PathBuf::from("/"));
                    self.navigate(Location::Dir(root));
                    let hidden = self.settings.show_hidden;
                    let gitignore = self.settings.search_gitignore;
                    let waker = self.waker.clone();
                    let index = self.index_for(self.tab().location.dir());
                    let tab = self.tab_mut();
                    tab.filter = c.query.clone();
                    tab.start_search(c.query, hidden, gitignore, index, &waker);
                }
            }
            Command::RemoveCollection(i) => {
                if i < self.settings.collections.len() {
                    self.settings.collections.remove(i);
                    self.save_settings();
                }
            }
            Command::Undo => self.undo_last(),
            Command::UndoStep(step) => {
                if self.journal.undo.last() == Some(&*step) {
                    self.undo_last();
                } else {
                    self.toasts
                        .info(tr("Something else was done after it: use Edit › Undo History"));
                }
            }
            Command::Redo => self.redo_last(),
            Command::BatchRename => self.open_batch_rename(),
            Command::Rename if self.tab().selected.len() > 1 => self.open_batch_rename(),
            Command::Rename => {
                if let [entry] = self.tab().selected_entries().as_slice() {
                    let rename = Rename {
                        path: entry.path.clone(),
                        text: entry.name.clone(),
                        focus: true,
                    };
                    self.tab_mut().rename = Some(rename);
                }
            }
            Command::Copy | Command::Cut => {
                let paths = self.tab().selected_paths();
                if !paths.is_empty() {
                    let n = paths.len();
                    let cut = command == Command::Cut;
                    // Those of a server or an archive are only names for others.
                    let real = self.system_clipboard && paths.iter().all(|p| p.symlink_metadata().is_ok());
                    self.clip_in_system = real && crate::file_clipboard::write(&paths, cut);
                    if !self.clip_in_system {
                        ctx.copy_text(paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n"));
                    }
                    self.clipboard = Some(Clip { paths, cut });
                    self.toasts.info(format!(
                        "{} {}",
                        if cut { tr("Cut") } else { tr("Copied") },
                        format::items(n as u64)
                    ));
                }
            }
            Command::Paste | Command::PasteInto(_) => {
                self.look_at_clipboard();
                let target = match command {
                    Command::PasteInto(dir) => Some(dir),
                    _ => self.current_dir().or_else(|| self.server_folder()),
                };
                if let (Some(clip), Some(dest)) = (self.clipboard.clone(), target) {
                    let op = if clip.cut {
                        ferret_copy::Op::Move
                    } else {
                        ferret_copy::Op::Copy
                    };
                    if clip.cut {
                        self.clipboard = None;
                        // They will not be there to paste them again.
                        if self.system_clipboard {
                            ctx.copy_text(String::new());
                        }
                    }
                    self.start_copy(op, clip.paths, dest);
                }
            }
            Command::CopyTo | Command::MoveTo => {
                if !self.tab().selected.is_empty() {
                    let target = self.copy_target().unwrap_or_default();
                    self.prompt = Some(Prompt {
                        kind: if command == Command::CopyTo {
                            PromptKind::CopyTo
                        } else {
                            PromptKind::MoveTo
                        },
                        text: target.to_string_lossy().into_owned(),
                        error: None,
                    });
                }
            }
            Command::Trash => {
                let paths = self.tab().selected_paths();
                if !paths.is_empty() {
                    self.move_to_trash(paths);
                }
            }
            Command::TrashThese(paths) => self.move_to_trash(paths),
            Command::DeleteThese(paths) => self.confirm_delete = Some(paths),
            Command::DeletePermanently => {
                let paths = self.tab().selected_paths();
                if !paths.is_empty() {
                    self.confirm_delete = Some(paths);
                }
            }
            Command::CopyPath => {
                let text = self
                    .tab()
                    .selected_paths()
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect::<Vec<_>>();
                if !text.is_empty() {
                    ctx.copy_text(text.join("\n"));
                    self.toasts.add(Toast::new(ToastKind::Success, tr("Path copied")));
                }
            }
            Command::ToggleDrawer => {
                self.settings.drawer_open = !self.settings.drawer_open;
                self.save_settings();
            }
            Command::AddToDrawer => {
                let paths = self.tab().selected_paths();
                self.gather(&paths);
            }
            Command::ClearDrawer => {
                self.settings.drawer.clear();
                self.save_settings();
            }
            Command::DrawerCopyHere => self.empty_drawer_here(ferret_copy::Op::Copy),
            Command::DrawerMoveHere => self.empty_drawer_here(ferret_copy::Op::Move),
            Command::PinMenuEntry(id) => {
                let pins = &mut self.settings.menu_pins;
                match pins.iter().position(|p| *p == id) {
                    Some(i) => {
                        pins.remove(i);
                    }
                    None => pins.push(id),
                }
                self.save_settings();
            }
            Command::ToggleFavorite(path) => {
                self.settings.toggle_favorite(&path);
                self.save_settings();
                if self.tab().location == Location::Starred {
                    self.reload_current();
                }
            }
            Command::TogglePinnedPlace(path) => {
                self.settings.toggle_pinned_place(&path);
                self.save_settings();
            }
            Command::MovePinnedPlace { path, delta } => {
                let defaults = self.default_place_paths();
                if self.settings.shift_place(&defaults, &path, delta) {
                    self.save_settings();
                }
            }
            Command::MoveFavorite { path, delta } => {
                if self.settings.shift_favorite(&path, delta) {
                    self.save_settings();
                    if self.tab().location == Location::Starred {
                        self.reload_current();
                    }
                }
            }
            Command::Details => {
                let target = self
                    .tab()
                    .selected_paths()
                    .first()
                    .cloned()
                    .or_else(|| self.current_dir());
                if let Some(path) = target {
                    self.details = Some(Details::open(path, self.waker.clone()));
                }
            }
            Command::SetView(mode) => {
                if self.tab().view == ViewMode::Photos {
                    // The other files come back.
                    self.tab_mut().refilter();
                }
                self.tab_mut().view = mode;
                // The map needs one level deeper of sizes.
                self.tab_mut().sized = false;
                if mode == ViewMode::Map {
                    self.anim.trigger_map_enter(ctx.input(|i| i.time));
                    return;
                }
                if let Some(dir) = self.current_dir() {
                    self.settings
                        .folder_views
                        .insert(dir.to_string_lossy().into_owned(), mode);
                }
                self.settings.view = mode;
                self.save_settings();
            }
            Command::ApplyViewToSubfolders => {
                if let Some(dir) = self.current_dir() {
                    let view = self.tab().view;
                    if view != ViewMode::Map {
                        self.settings.apply_view_to_subfolders(&dir, view);
                        self.save_settings();
                        self.toasts.info(trf!(
                            "This view applies to all subfolders of {path}",
                            path = dir.display()
                        ));
                    }
                }
            }
            Command::SortBy(key) => {
                let now = self.sort();
                let dir = if now.key == key && now.dir == SortDir::Asc {
                    SortDir::Desc
                } else {
                    SortDir::Asc
                };
                // A folder with its own order keeps the change to itself.
                let own = self
                    .current_dir()
                    .and_then(|d| self.settings.folder_sorts.get_mut(&*d.to_string_lossy()));
                match own {
                    Some(own) => *own = settings::FolderSort { key, dir },
                    None => {
                        self.settings.sort_key = key;
                        self.settings.sort_dir = dir;
                    }
                }
                self.resort_all();
                self.save_settings();
            }
            Command::MakeDefaultManager => self.run_op(|| {
                let done = ferret_core::default_manager::make_default();
                OpDone {
                    result: done.map(|()| tr("Folders open with Ferret from now on").to_owned()),
                    select: None,
                    rename: false,
                    undo: None,
                }
            }),
            Command::GiveBackFolders => self.run_op(|| {
                let done = ferret_core::default_manager::give_back();
                OpDone {
                    result: done.map(|()| tr("Folders open as before Ferret").to_owned()),
                    select: None,
                    rename: false,
                    undo: None,
                }
            }),
            Command::KeepFromCloud(keep) => {
                let paths = self.tab().selected_paths();
                self.run_op(move || OpDone {
                    result: ferret_core::cloud::ask(&paths, keep).map(|()| {
                        if keep {
                            tr("The service is asked to keep them here").to_owned()
                        } else {
                            tr("The service is asked to free their space").to_owned()
                        }
                    }),
                    select: None,
                    rename: false,
                    undo: None,
                });
            }
            Command::TakeFileWindow(take) => self.run_op(move || {
                let (done, said) = if take {
                    (
                        ferret_core::default_manager::take_file_window(),
                        tr("Programs open and save with Ferret from now on"),
                    )
                } else {
                    (
                        ferret_core::default_manager::give_back_file_window(),
                        tr("Programs open and save as before Ferret"),
                    )
                };
                OpDone {
                    result: done.map(|()| said.to_owned()),
                    select: None,
                    rename: false,
                    undo: None,
                }
            }),
            Command::UseIcons(set) => {
                self.settings.icon_set = set;
                self.settings.plain_icons = false;
                self.settings.filled_icons = false;
                self.apply_appearance(ctx);
                self.save_settings();
            }
            Command::OpenPhone(id) => self.open_phone(&id),
            Command::SendToPhone(id) => self.send_to_phone(&id),
            Command::PhotosBy(period) => {
                self.settings.photo_period = period;
                self.save_settings();
            }
            Command::GroupBy(by) => {
                self.settings.group_by = by;
                self.save_settings();
            }
            Command::ToggleHidden => {
                self.settings.show_hidden = !self.settings.show_hidden;
                self.save_settings();
                self.reload_all();
            }
            Command::HideSelection => {
                let paths = self.tab().selected_paths();
                self.handle(ctx, Command::SetHidden(paths, true));
            }
            Command::SetHidden(paths, hide) => self.set_hidden(paths, hide),
            Command::TogglePreview => {
                self.settings.show_preview = !self.settings.show_preview;
                // While split, this flag belongs to whichever pane is in front for this
                // call. Persisting it mid-swap would store the other pane's choice.
                if self.other.is_none() {
                    self.save_settings();
                }
            }
            Command::TogglePreviewLightbox => {
                if self.preview.lightbox_open {
                    self.close_lightbox();
                } else if self.preview.loaded.is_some() {
                    self.preview.lightbox_open = true;
                }
            }
            Command::ToggleSidebar => {
                self.sidebar = !self.sidebar;
                self.sync_session_state();
                self.save_settings();
            }
            Command::ToggleSplit => self.toggle_split(),
            Command::FocusOtherPane => self.focus_next_pane(),
            Command::FocusPane(slot) => self.focus_pane(slot),
            Command::AddPane => self.add_pane(None),
            Command::ClosePane(slot) => self.close_pane(slot),
            Command::SetPaneLayout(layout) => {
                self.settings.pane_layout = layout;
                self.save_settings();
            }
            Command::AnalyzeUsage(path) => {
                let selected_dir = self
                    .tab()
                    .selected_entries()
                    .first()
                    .filter(|e| e.is_dir())
                    .map(|e| e.path.clone());
                if let Some(dir) = path.or(selected_dir).or_else(|| self.current_dir()) {
                    self.open_tab(Location::Dir(dir));
                    self.tab_mut().view = ViewMode::Map;
                    self.sync_session_state();
                    self.save_settings();
                    self.anim.trigger_map_enter(ctx.input(|i| i.time));
                }
            }
            Command::Rescan => {
                if let Some(dir) = self.current_dir() {
                    let depth = if self.tab().view == ViewMode::Map { 4 } else { 1 };
                    self.sizes.measure(&dir, depth, true);
                }
            }
            Command::ZoomIn => self.set_ui_scale(ctx, step_scale(self.settings.ui_scale, 1)),
            Command::ZoomOut => self.set_ui_scale(ctx, step_scale(self.settings.ui_scale, -1)),
            Command::ZoomReset => self.set_ui_scale(ctx, 100),
            Command::CommandPalette => {
                self.palette_open = !self.palette_open;
                if self.palette_open {
                    self.palette_query.clear();
                    self.palette_selected = 0;
                }
            }
            Command::ToggleVerticalTabs => {
                self.settings.vertical_tabs = !self.settings.vertical_tabs;
                self.sidebar |= self.settings.vertical_tabs;
                self.save_settings();
            }
            Command::Unfold(dir) => {
                let (hidden, waker) = (self.settings.show_hidden, self.waker.clone());
                let tab = self.tab_mut();
                if tab.unfolded.is_open(&dir) {
                    tab.fold(&dir);
                } else {
                    tab.unfold(&dir, hidden, &waker);
                }
            }
            Command::GoAnywhere if self.goto.open => self.goto = Default::default(),
            Command::GoAnywhere => self.open_goto(),
            Command::OpenMarketplace => {
                self.settings_open = true;
                self.settings_page = SettingsPage::Plugins;
                self.plugin_catalog.tab = plugins::PluginTab::Marketplace;
                if !self.plugin_catalog.fetched_once && !self.plugin_catalog.loading && !self.suppress_window_spawn {
                    self.refresh_plugin_catalog();
                }
            }
            Command::Settings => self.settings_open = true,
            Command::CheckUpdates => self.check_for_updates(),
            Command::CustomizeToolbar => {
                self.settings_open = true;
                self.settings.advanced_settings = true;
                self.find_setting(&ctx.clone(), SettingsPage::General, "Toolbar");
            }
            Command::ToggleFoldersFirst => {
                self.settings.folders_first = !self.settings.folders_first;
                self.resort_all();
                self.save_settings();
            }
            Command::ResetColumns => {
                if let Some(dir) = self.current_dir() {
                    self.settings.folder_columns.remove(&*dir.to_string_lossy());
                }
                self.settings.list_columns = settings::DEFAULT_LIST_COLUMNS;
                for column in &mut self.settings.extra_columns {
                    column.width = settings::ExtraColumn::WIDTH;
                }
                self.save_settings();
            }
            Command::ToggleSection(id) => {
                if !self.settings.collapsed_sections.remove(id) {
                    self.settings.collapsed_sections.insert(id.to_owned());
                }
                self.save_settings();
            }
            Command::MoveSection { id, delta } => {
                self.settings.move_section(id, delta);
                self.save_settings();
            }
            Command::ToggleSidebarSection(id) => {
                let sec = &mut self.settings.sidebar_sections;
                match id {
                    "starred" => sec.starred = !sec.starred,
                    "frequent" => sec.frequent = !sec.frequent,
                    "tree" => {
                        sec.tree = !sec.tree;
                        // Nothing told it what changed while it was away.
                        self.tree = Default::default();
                    }
                    "servers" => sec.servers = !sec.servers,
                    _ => sec.devices = !sec.devices,
                }
                self.save_settings();
            }
            Command::ToggleStatusItem(id) => {
                let sb = &mut self.settings.status_bar;
                let item = match id {
                    "items" => &mut sb.item_count,
                    "selection" => &mut sb.selection,
                    "free" => &mut sb.free_space,
                    "clipboard" => &mut sb.clipboard,
                    "transfers" => &mut sb.transfers,
                    _ => &mut sb.hints,
                };
                *item = !*item;
                self.save_settings();
            }
            Command::PlaceIcon(path) => self.icon_picker = Some((path, String::new())),
            Command::ApplyWorkspace(w) => self.apply_workspace(ctx, &w),
            Command::SaveWorkspace => self.ask(PromptKind::SaveWorkspace, tr("My layout").into()),
            Command::SaveTabGroup => self.ask(PromptKind::SaveTabGroup, String::new()),
            Command::OpenTabGroup(group) => self.open_tab_group(&group),
            Command::Welcome => self.welcome_step = Some(0),
            Command::Guide => self.guide_open = Some(crate::help::Guide::default()),
            Command::WhatsNew => {
                self.guide_open = Some(crate::help::Guide::at(Some(crate::help::WHATS_NEW)));
            }
            Command::Feedback => self.feedback = Some(String::new()),
            Command::Diagnostics => self.diagnostics = Some(self.diagnostics_report()),
            Command::ExportSettings => self.ask_file(PromptKind::ExportSettings, "ferret-settings.toml"),
            Command::ImportSettings => self.ask_file(PromptKind::ImportSettings, "ferret-settings.toml"),
            Command::ExportKeys => self.ask_file(PromptKind::ExportKeys, "keybindings.toml"),
            Command::ImportKeys => self.ask_file(PromptKind::ImportKeys, "keybindings.toml"),
            Command::CheatSheet => self.cheat_sheet_open = true,
            Command::About => self.about_open = true,
            Command::RunPluginAction { plugin, action } => self.run_plugin_action(&plugin, &action),
            Command::StartListener { plugin, listener } => self.start_listener(&plugin, &listener),
            Command::StopListener { plugin, listener } => self.stop_listener(&plugin, &listener),
            Command::RunPluginOn(pending) => self.start_plugin(*pending),
            Command::Quit => {
                self.sync_session_state();
                self.save_settings();
                apply_window_action(ctx, WindowAction::Close);
            }
        }
    }
}
