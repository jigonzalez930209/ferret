//! File operations, drag-and-drop execution, clipboard, prompts and copier jobs.
use std::path::{Path, PathBuf};

use crisol::components::prelude::*;
use crisol::egui;
use ferret_core::admin::{self, Task};
use ferret_core::i18n::tr;
use ferret_core::undo::Step;
use ferret_core::watch::Change;
use ferret_core::{format, ops, settings, trf, worker};

use crate::commands::Command;
use crate::tab::Location;

use super::{App, Clip, OpDone, Prompt, PromptKind, ToTrash};

impl App {
    pub fn toast_result(&mut self, result: Result<String, String>) {
        match result {
            Ok(message) if !message.is_empty() => {
                self.toasts.success(message);
            }
            Ok(_) => {}
            Err(error) => {
                self.toasts.add(
                    Toast::new(ToastKind::Error, tr("Operation failed"))
                        .description(error)
                        .duration(8.0),
                );
            }
        }
    }

    /// Runs a blocking file operation on a worker.
    pub(crate) fn run_op(&mut self, f: impl FnOnce() -> OpDone + Send + 'static) {
        self.op_jobs
            .push(worker::spawn("op", self.waker.clone(), move |out, _| {
                out.send(f());
            }));
    }

    /// [`Self::run_op`], that can be done again as administrator when it is refused.
    pub(crate) fn run_op_or_admin(&mut self, task: Task, f: impl FnOnce() -> OpDone + Send + 'static) {
        let refused = self.refused.clone();
        self.run_op(move || {
            let done = f();
            if admin::CAN
                && done.result.as_ref().is_err_and(|e| admin::denied(e))
                && let Ok(mut refused) = refused.lock()
            {
                refused.push(task);
            }
            done
        });
    }

    /// Whether what failed can be done as administrator: then the message has the button.
    pub(super) fn offer_admin(&mut self, error: &str) -> bool {
        let task = admin::denied(error).then(|| self.refused.lock().ok()?.pop()).flatten();
        let Some(task) = task else { return false };
        let toast = Toast::new(ToastKind::Error, tr("Operation failed"))
            .description(error)
            .action(tr("As Administrator"))
            .duration(20.0);
        let id = self.toasts.add(toast);
        self.toast_actions.push((id, Command::AsAdmin(task)));
        true
    }

    pub(crate) fn as_admin(&mut self, task: Task) {
        self.run_op(move || OpDone {
            result: task.run().map(|()| tr("Done as administrator.").to_owned()),
            select: None,
            rename: false,
            // What is of the administrator, Ferret cannot take back.
            undo: None,
        });
    }

    /// Has the system tell what changes in the folders in sight, and shows it.
    pub(super) fn watch_folders(&mut self) {
        let tabs = |app: &Self| -> Vec<PathBuf> {
            let sides = app.other.iter().chain(&app.more).filter_map(super::SidePane::dir);
            app.current_dir().into_iter().chain(sides).collect()
        };
        let shown = [&self.preview, &self.other_preview]
            .into_iter()
            .filter_map(|p| p.loaded.as_ref().map(|l| (l.props.path.clone(), l.props.is_dir)));
        let mut now = tabs(self);
        for (path, folder) in shown {
            // A file is told of by its folder. One that has to be asked, is asked for itself.
            if !folder {
                now.extend(path.parent().map(Path::to_path_buf));
            }
            if folder || self.has_to_be_asked(&path) {
                now.push(path);
            }
        }
        let sides = self.other.iter().chain(&self.more).flat_map(|s| s.tabs.get(s.active));
        let open = std::iter::once(self.tab()).chain(sides).flat_map(|t| t.unfolded.dirs());
        now.extend(open.cloned());
        if self.settings.sidebar_sections.tree {
            now.extend(self.tree.watched().cloned());
        }
        now.sort();
        now.dedup();
        if now != self.in_sight {
            // A tab that was behind may have changed meanwhile.
            let new: Vec<PathBuf> = tabs(self).into_iter().filter(|d| !self.in_sight.contains(d)).collect();
            for dir in new {
                self.changes.push(Change {
                    folder: dir,
                    paths: None,
                });
            }
            let follow = now.iter().map(|d| (d.clone(), self.has_to_be_asked(d))).collect();
            self.watch.follow(follow);
            self.in_sight = now;
        }
        for change in self.watch.poll() {
            self.peek.forget(&change);
            self.tree.changed(&change);
            for preview in [&mut self.preview, &mut self.other_preview] {
                if preview.path.as_ref().is_some_and(|p| change.touches(p)) {
                    preview.look_now();
                }
            }
            match self.changes.iter_mut().find(|c| c.folder == change.folder) {
                Some(waiting) => waiting.join(change),
                None => self.changes.push(change),
            }
        }
        // One whose list is being read, or where a name is being written, waits.
        for change in std::mem::take(&mut self.changes) {
            let sides = self.other.iter_mut().chain(&mut self.more);
            let inside = self.tabs.iter_mut().chain(sides.flat_map(|s| s.tabs.iter_mut()));
            for tab in inside {
                tab.read_inside(&change.folder, self.settings.show_hidden, &self.waker);
            }
            let sides = self.other.iter_mut().chain(&mut self.more);
            let mut tabs: Vec<&mut crate::tab::Tab> = self
                .tabs
                .iter_mut()
                .chain(sides.flat_map(|s| s.tabs.iter_mut()))
                .filter(|t| t.location.dir() == Some(&change.folder))
                .collect();
            if tabs.iter().any(|t| t.is_busy()) {
                self.changes.push(change);
                continue;
            }
            self.sizes.forget();
            for tab in &mut tabs {
                match &change.paths {
                    Some(paths) => tab.look_at(paths.clone(), self.settings.show_hidden, &self.waker),
                    None => super::reload_tab(tab, &self.settings, &self.history, &self.waker),
                }
            }
        }
    }

    /// Whether the system does not tell what changes there, or watching it is a nuisance.
    fn has_to_be_asked(&self, path: &Path) -> bool {
        use ferret_core::places::DriveKind;
        let volume = self.drive_of(path);
        ferret_core::remote::is_remote(path)
            // Windows does not let a drive out while one of its folders is watched.
            || volume.is_some_and(|v| v.kind == DriveKind::Network || (ferret_core::watch::HOLDS_DRIVES && v.is_removable))
    }

    pub fn start_copy(&mut self, op: ferret_copy::Op, sources: Vec<PathBuf>, dest: PathBuf) {
        if sources.is_empty() {
            return;
        }
        let conflict = self.settings.copy.conflict;
        self.start_copy_with(op, sources, dest, conflict);
    }

    pub(crate) fn start_copy_with(
        &mut self,
        op: ferret_copy::Op,
        sources: Vec<PathBuf>,
        dest: PathBuf,
        conflict: settings::ConflictPolicy,
    ) {
        if self.server_transfer(&sources, &dest) {
            return;
        }
        // Said before, and not in a window that ends with nothing done.
        let to = dest.clone();
        let split = worker::soon(move || {
            let whole = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            let to = whole(&to);
            sources
                .into_iter()
                .partition(|p| p.is_dir() && !p.is_symlink() && to.starts_with(whole(p)))
        });
        let Some((inside, sources)): Option<(Vec<_>, Vec<_>)> = split else {
            self.toasts.error(tr("This place does not answer yet."));
            return;
        };
        if !inside.is_empty() {
            self.toasts.warning(tr("A folder cannot be put inside itself"));
        }
        if sources.is_empty() {
            return;
        }
        self.copy_as_set(ferret_copy::JobSpec::new(op, sources, dest), conflict);
    }

    /// Each one exactly to its place.
    pub(crate) fn start_exact_copy(
        &mut self,
        exact: Vec<(PathBuf, PathBuf)>,
        dest: PathBuf,
        conflict: settings::ConflictPolicy,
    ) {
        let sources = exact.iter().map(|(from, _)| from.clone()).collect();
        let mut spec = ferret_copy::JobSpec::new(ferret_copy::Op::Copy, sources, dest);
        spec.exact = exact;
        self.copy_as_set(spec, conflict);
    }

    fn copy_as_set(&mut self, mut spec: ferret_copy::JobSpec, conflict: settings::ConflictPolicy) {
        let c = &self.settings.copy;
        spec.verify = c.verify.then_some(c.hash);
        spec.conflict = conflict;
        spec.buffer_size = (c.buffer_kib.clamp(64, 64 * 1024) as usize) * 1024;
        spec.resume = c.resume;
        spec.retries = c.retries.min(10);
        spec.limit = (c.limit_mb > 0).then(|| u64::from(c.limit_mb) * 1_000_000);
        self.begin_copy(spec);
    }

    pub(crate) fn start_item_drag(&mut self, ctx: &egui::Context, entry_path: &Path, asking: bool) {
        if self.tab().rename.is_some() {
            return;
        }
        let paths = if self.tab().selected.contains(entry_path) {
            self.tab().selected_paths()
        } else {
            let tab = self.tab_mut();
            tab.selected.clear();
            tab.selected.insert(entry_path.to_path_buf());
            vec![entry_path.to_path_buf()]
        };
        if asking {
            self.dnd.start_asking(ctx, paths);
        } else {
            self.dnd.start_local(ctx, paths);
        }
    }

    pub fn execute_drop(&mut self, drop: crate::dnd::CompletedDrop) {
        use crate::dnd::DropAction;
        match drop.action {
            DropAction::AddToArchive(archive, inner) => {
                let sources = drop.paths.into_iter().filter(|p| *p != archive && p.exists()).collect();
                self.run_archive(crate::archive_ui::ArchiveAction::Add {
                    archive,
                    inner,
                    sources,
                });
            }
            DropAction::Gather => self.gather(&drop.paths),
            DropAction::MoveInto(dest) if self.server_transfer(&drop.paths, &dest) => {}
            DropAction::MoveInto(dest) if self.take_from_archive(&drop.paths, &dest) => {}
            DropAction::MoveInto(dest) => {
                let plan = crate::dnd::plan_move(&drop.paths, &dest);
                if plan.accepted.is_empty() {
                    if plan.into_self {
                        self.toasts.warning(tr("Cannot move a folder into itself"));
                    }
                    return;
                }
                let op = if drop.copy {
                    ferret_copy::Op::Copy
                } else {
                    if self.drawer.dragged {
                        self.drawer.leaving.extend(plan.accepted.iter().cloned());
                    }
                    ferret_copy::Op::Move
                };
                self.start_copy(op, plan.accepted, dest);
            }
            DropAction::Favorite => {
                let valid: Vec<PathBuf> = drop
                    .paths
                    .into_iter()
                    .filter(|p| std::fs::symlink_metadata(p).is_ok())
                    .collect();
                if valid.is_empty() {
                    return;
                }
                let mut added = Vec::new();
                for path in &valid {
                    if !self.settings.is_favorite(path) {
                        self.settings.favorites.push(path.clone());
                        added.push(path.clone());
                    }
                }
                if !added.is_empty() {
                    self.save_settings();
                    if self.tab().location == Location::Starred {
                        self.reload_current();
                    }
                    let msg = if let [one] = added.as_slice() {
                        let name = one
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| one.display().to_string());
                        trf!("Added {name} to Starred", name = name)
                    } else {
                        trf!("Added {x} to Starred", x = format::items(added.len() as u64))
                    };
                    self.toasts.info(msg);
                } else {
                    self.toasts.info(tr("Already in Starred"));
                }
            }
            DropAction::PinPlace => {
                let dirs: Vec<PathBuf> = drop.paths.into_iter().filter(|p| crate::dnd::is_real_dir(p)).collect();
                if dirs.is_empty() {
                    self.toasts.warning(tr("Only folders can be pinned to the sidebar"));
                    return;
                }
                let mut added = Vec::new();
                for dir in dirs {
                    let already_user = self.user_places.iter().any(|pl| pl.path == dir);
                    if !already_user && !self.settings.is_pinned_place(&dir) {
                        self.settings.pinned_places.push(dir.clone());
                        if !self.settings.places_order.is_empty()
                            && !self.settings.places_order.iter().any(|p| p == &dir)
                        {
                            self.settings.places_order.push(dir.clone());
                        }
                        added.push(dir);
                    }
                }
                if !added.is_empty() {
                    self.save_settings();
                    let msg = if let [one] = added.as_slice() {
                        let name = one
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| one.display().to_string());
                        trf!("Pinned {name} to Sidebar", name = name)
                    } else {
                        trf!("Pinned {x} to Sidebar", x = format::items(added.len() as u64))
                    };
                    self.toasts.info(msg);
                } else {
                    self.toasts.info(tr("Already pinned in Sidebar"));
                }
            }
            DropAction::Trash => {
                let valid: Vec<PathBuf> = drop
                    .paths
                    .into_iter()
                    .filter(|p| std::fs::symlink_metadata(p).is_ok())
                    .collect();
                if !valid.is_empty() {
                    self.move_to_trash(valid);
                }
            }
            DropAction::ReorderPinned { target, after } => {
                let defaults = self.default_place_paths();
                if let Some(src) = drop.paths.first()
                    && self.settings.reorder_place(&defaults, src, &target, after)
                {
                    self.save_settings();
                }
            }
            DropAction::ReorderFavorite { target, after } => {
                if let Some(src) = drop.paths.first()
                    && self.settings.reorder_favorite(src, &target, after)
                {
                    self.save_settings();
                    if self.tab().location == Location::Starred {
                        self.reload_current();
                    }
                }
            }
        }
    }

    pub fn submit_prompt(&mut self) {
        let Some(prompt) = self.prompt.take() else { return };
        match prompt.kind {
            PromptKind::ExtractTo => return self.submit_extract_to(&prompt.text),
            PromptKind::ArchivePassword => return self.submit_archive_password(prompt.text),
            PromptKind::ResizeImages => return self.submit_resize(&prompt.text),
            PromptKind::SaveWorkspace
            | PromptKind::SaveTabGroup
            | PromptKind::ExportSettings
            | PromptKind::ImportSettings
            | PromptKind::ExportKeys
            | PromptKind::ImportKeys => return self.submit_preferences(prompt),
            _ => {}
        }
        let text = prompt.text.trim().to_owned();
        let Some(dir) = self.current_dir().or_else(|| self.server_folder()) else {
            return;
        };
        match prompt.kind {
            PromptKind::NewFolder | PromptKind::NewFile if self.tab().location.server().is_some() => {
                self.make_on_server(text, prompt.kind == PromptKind::NewFolder);
            }
            PromptKind::NewFromTemplate => self.make_from_template(dir, text),
            PromptKind::NewFolder | PromptKind::NewFile => {
                let folder = prompt.kind == PromptKind::NewFolder;
                let path = dir.join(text.trim());
                let task = if folder { Task::Folder(path) } else { Task::File(path) };
                self.run_op_or_admin(task, move || {
                    let made = if folder {
                        ops::create_dir(&dir, &text)
                    } else {
                        ops::create_file(&dir, &text)
                    };
                    match made {
                        Ok(path) => OpDone {
                            result: Ok(String::new()),
                            undo: Some(Step::Create {
                                paths: vec![path.clone()],
                            }),
                            select: Some(path),
                            rename: false,
                        },
                        Err(e) => OpDone {
                            result: Err(e.to_string()),
                            select: None,
                            rename: false,
                            undo: None,
                        },
                    }
                });
            }
            _ => {
                let dest = PathBuf::from(&text);
                let server = ferret_core::net_client::split(&dest)
                    .is_some_and(|(base, _)| ferret_core::net_client::connected().contains(&base));
                if !ferret_core::reach::is_dir(&dest) && !server {
                    self.prompt = Some(Prompt {
                        error: Some(tr("Not a folder").into()),
                        ..prompt
                    });
                    return;
                }
                let op = if prompt.kind == PromptKind::CopyTo {
                    ferret_copy::Op::Copy
                } else {
                    ferret_copy::Op::Move
                };
                let sources = self.tab().selected_paths();
                self.start_copy(op, sources, dest);
            }
        }
    }

    pub fn commit_rename(&mut self) {
        let Some(rename) = self.tab_mut().rename.take() else {
            return;
        };
        let current = rename
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if rename.text.trim() == current || rename.text.trim().is_empty() {
            return;
        }
        if self.rename_on_server(&rename.path, &rename.text) {
            return;
        }
        // A rename is one metadata call: done here so it can be recorded for undo.
        match ops::rename(&rename.path, &rename.text) {
            Ok(path) => {
                self.follow_move(&rename.path, &path);
                self.record_step(
                    Step::Rename {
                        pairs: vec![(rename.path.clone(), path.clone())],
                    },
                    None,
                );
                self.tab_mut().select_after_load = Some(path);
                self.reload_current();
            }
            Err(e) => {
                let (error, to) = (e.to_string(), rename.path.with_file_name(rename.text.trim()));
                if admin::CAN
                    && admin::denied(&error)
                    && let Ok(mut refused) = self.refused.lock()
                {
                    refused.push(Task::Move(vec![(rename.path, to)]));
                }
                if !self.offer_admin(&error) {
                    self.toasts.error(error);
                }
            }
        }
    }

    pub(crate) fn move_to_trash(&mut self, paths: Vec<PathBuf>) {
        self.trash_jobs
            .push(worker::spawn("trash", self.waker.clone(), move |out, _| {
                // Measured first: the summary says how much space it was.
                let size = |p: &[PathBuf]| ferret_core::cleanup::bytes_of(p, &worker::Cancel::new());
                let (before, at) = (size(&paths), crate::undo_ui::unix_now() as i64);
                let done = ferret_core::trash::put_each(&paths);
                let bytes = before.saturating_sub(size(&done.left));
                out.send(ToTrash { done, bytes, at });
            }));
    }

    /// Whether something was sent to the trash since the last time.
    pub(super) fn poll_trash(&mut self) -> bool {
        let mut finished = Vec::new();
        self.trash_jobs.retain(|job| {
            let got = job.drain();
            let done = !got.is_empty();
            finished.extend(got);
            !done
        });
        let any = !finished.is_empty();
        for ToTrash { done, bytes, at } in finished {
            if !done.moved.is_empty() {
                let message = trf!(
                    "Moved {x} ({size}) to the trash",
                    x = format::items(done.moved.len() as u64),
                    size = format::size(bytes)
                );
                self.record_step(Step::Trash { paths: done.moved, at }, Some(message));
            }
            let Some(why) = done.why else { continue };
            if done.left.is_empty() {
                self.toast_result(Err(why));
                continue;
            }
            // A button, and not a question: a question could be answered by what is being typed.
            let id = self.toasts.add(
                Toast::new(ToastKind::Error, tr("Not moved to the trash"))
                    .description(match done.left.as_slice() {
                        [one] => format!(
                            "{}: {why}",
                            one.file_name().unwrap_or(one.as_os_str()).to_string_lossy()
                        ),
                        many => format!("{}: {why}", format::items(many.len() as u64)),
                    })
                    .action(if done.in_use {
                        tr("Try Again")
                    } else {
                        tr("Delete Permanently…")
                    })
                    .duration(20.0),
            );
            let next = if done.in_use {
                Command::TrashThese(done.left)
            } else {
                Command::DeleteThese(done.left)
            };
            self.toast_actions.push((id, next));
        }
        any
    }

    pub fn delete_permanently(&mut self, paths: Vec<PathBuf>) {
        if self.delete_on_server(&paths) {
            return;
        }
        self.run_op_or_admin(Task::Delete(paths.clone()), move || OpDone {
            result: ops::delete_permanently(&paths)
                .map(|()| trf!("Deleted {x}", x = format::items(paths.len() as u64)))
                .map_err(|e| e.to_string()),
            select: None,
            rename: false,
            undo: None,
        });
    }

    /// Takes the files that are on the clipboard of the system.
    pub(crate) fn look_at_clipboard(&mut self) {
        if !self.system_clipboard {
            return;
        }
        match crate::file_clipboard::read() {
            Some(clip) => {
                self.clip_in_system = true;
                self.clipboard = Some(clip);
            }
            // Something else has been copied there.
            None if self.clip_in_system => {
                self.clip_in_system = false;
                self.clipboard = None;
            }
            None => {}
        }
    }

    /// Whether Ctrl+V was pressed and egui did not tell it.
    pub(super) fn paste_untold(&mut self, ctx: &egui::Context) -> bool {
        ctx.input(|i| self.paste_key.untold(i))
    }

    /// Ctrl+V: our own clipboard when the system text is what we put there; otherwise
    /// paths copied by another file manager (`x-special/gnome-copied-files`, `file://`
    /// URIs, or plain absolute paths, one per line).
    pub fn paste_text(&mut self, ctx: &egui::Context, text: &str) {
        self.look_at_clipboard();
        if self.clip_in_system {
            self.handle(ctx, Command::Paste);
            return;
        }
        let ours = self.clipboard.as_ref().map(|c| {
            c.paths
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\n")
        });
        if self.clipboard.is_some() && (ours.as_deref() == Some(text.trim()) || text.trim().is_empty()) {
            self.handle(ctx, Command::Paste);
            return;
        }
        if let Some(clip) = parse_clipboard_paths(text) {
            self.clipboard = Some(clip);
            self.handle(ctx, Command::Paste);
        } else if self.clipboard.is_some() {
            self.handle(ctx, Command::Paste);
        }
    }
}

/// Parses file paths from clipboard text. `None` when it holds no absolute path.
pub fn parse_clipboard_paths(text: &str) -> Option<Clip> {
    let mut cut = false;
    let mut paths = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match line {
            "x-special/gnome-copied-files" | "copy" => {}
            "cut" => cut = true,
            _ => {
                let raw = match line.strip_prefix("file://") {
                    Some(rest) => ferret_core::places::percent_decode(rest),
                    None => line.to_owned(),
                };
                let path = PathBuf::from(raw);
                if !path.is_absolute() {
                    return None;
                }
                paths.push(path);
            }
        }
    }
    (!paths.is_empty()).then_some(Clip { paths, cut })
}
