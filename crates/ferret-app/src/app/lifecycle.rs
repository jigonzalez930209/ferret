//! Frame lifecycle (`eframe::App`, `WorkbenchApp`), worker polling and keyboard routing.
use std::path::{Path, PathBuf};

use crisol::app::WorkbenchApp;
use crisol::eframe;
use crisol::egui;
use ferret_core::entry::SortKey;
use ferret_core::settings::{Settings, ViewMode};
use ferret_core::trf;
use ferret_core::undo::Step;

use crate::commands::Command;
use crate::tab::{Location, Rename, Tab};
use crate::themes;

use super::App;

impl App {
    /// Folder sizes leave out what the settings say. Not while it is being typed: every
    /// letter would measure again.
    fn sync_exclusions(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let patterns: &[String] = if self.settings.scan_exclude_sizes {
            &self.settings.scan_exclude
        } else {
            &[]
        };
        if !self.sizes.set_exclusions(patterns) {
            return;
        }
        let other = self
            .other
            .iter_mut()
            .chain(&mut self.more)
            .flat_map(|side| side.tabs.iter_mut());
        for tab in self.tabs.iter_mut().chain(other) {
            tab.sized = false;
            for entry in tab.entries.iter_mut().chain(tab.unfolded.entries_mut()) {
                entry.total = None;
            }
        }
        if self.tab().location == Location::MyPc
            && let Some(mount) = self.selected_device.clone()
        {
            self.sizes.measure(&mount, 1, false);
        }
    }

    /// Drains every worker. Called once per frame from `logic`.
    fn poll_workers(&mut self, ctx: &egui::Context) {
        self.sync_exclusions(ctx);
        let (sizes_changed, measured) = self.sizes.poll();
        poll_listings(&mut self.tabs, &self.settings, &self.sizes, sizes_changed, &measured);
        for side in self.other.iter_mut().chain(&mut self.more) {
            poll_listings(&mut side.tabs, &self.settings, &self.sizes, sizes_changed, &measured);
        }
        // Measure the folders of the tab in front once its listing is in.
        let map = self.tab().view == ViewMode::Map;
        let tab = &self.tabs[self.active];
        if !tab.sized
            && tab.loading.is_none()
            && let Some(dir) = tab.location.dir().map(Path::to_path_buf)
        {
            self.sizes.measure(&dir, if map { 4 } else { 1 }, false);
            self.tabs[self.active].sized = true;
        }
        if self.sizes.busy() {
            // The loading dots move.
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        if let Some(job) = &self.volumes_job
            && let Some(v) = job.drain().pop()
        {
            self.volumes = v;
            self.volumes_job = None;
        }
        while let Ok(v) = self.volume_changes.try_recv() {
            let old = std::mem::replace(&mut self.volumes, v);
            let new = self.volumes.clone();
            self.announce_plugged(&old, &new);
        }
        self.poll_archives();
        self.poll_image_jobs();
        self.poll_usage();
        self.poll_cleanup();
        self.poll_remote();
        self.poll_batch();
        self.poll_undo();
        self.poll_sync();
        self.poll_pairs();
        self.poll_look(ctx);
        self.poll_index();
        self.poll_player();
        self.poll_windows(ctx);
        self.poll_attributes();
        self.poll_drive_tool();
        self.poll_widgets();
        self.poll_automation();
        self.poll_drawer(ctx);
        self.poll_photos();
        self.poll_phones();
        if let Some(job) = &self.device_info_job
            && let Some(info) = job.drain().pop()
        {
            self.device_info = Some(info);
            self.device_info_job = None;
        }
        if !std::mem::replace(&mut self.reminded, true) {
            self.cleanup_reminder();
        }
        self.watch_folders();
        if let Some(job) = &self.mount_job
            && let Some(result) = job.drain().pop()
        {
            self.mount_job = None;
            match result {
                Ok(at) => {
                    self.navigate(Location::Dir(at));
                    self.refresh_volumes();
                }
                Err(e) => {
                    self.toasts.error(e);
                }
            }
        }
        let mut finished = Vec::new();
        let working = &mut self.plugin_working;
        self.op_jobs.retain(|job| {
            let msgs = job.drain();
            let done = !msgs.is_empty();
            if done {
                working.retain(|w| !w.is_for(&job.cancel));
            }
            finished.extend(msgs);
            !done
        });
        let any_op = !finished.is_empty() | self.poll_trash();
        for done in finished {
            if let Some(path) = done.select {
                self.anim.pulse_row(path.clone(), ctx.input(|i| i.time));
                let tab = self.tab_mut();
                tab.select_after_load = Some(path.clone());
                if done.rename {
                    let text = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    tab.rename = Some(Rename {
                        path,
                        text,
                        focus: true,
                    });
                }
            }
            match (done.undo, done.result) {
                (Some(step), Ok(message)) => {
                    // A new item is in sight, selected: no message needed.
                    self.record_step(step, (!message.is_empty()).then_some(message));
                }
                (_, Err(error)) if self.offer_admin(&error) => {}
                (_, result) => self.toast_result(result),
            }
        }
        if any_op {
            self.sizes.forget();
            self.reload_all();
        }
        // Copy jobs: reload the folders when one finishes.
        let mut copy_finished = false;
        let mut steps = Vec::new();
        for copy in &mut self.copies {
            if copy.poll() {
                copy_finished = true;
                steps.extend(copy.undo_step());
            }
        }
        for step in steps {
            if let Step::Move { pairs } = &step {
                for (from, to) in pairs {
                    self.follow_move(from, to);
                }
            }
            let message = step.describe();
            self.record_step(step, Some(message));
        }
        self.give_turns();
        if copy_finished {
            self.sizes.forget();
            self.reload_all();
            self.refresh_volumes();
        }
        self.preview_poll(ctx);
        if let Some(details) = &mut self.details {
            details.poll();
        }
        self.thumbs.poll(ctx);
        self.forget_other_programs(ctx);
        self.poll_plugins();
        self.poll_grid_exports();
        self.poll_listeners(ctx);
        self.poll_marks(ctx);
        self.poll_extras(ctx);
        self.poll_plugin_catalog();
        self.poll_updates(ctx);
        self.poll_terminal(ctx);
        if self.theme_changes.try_recv().is_ok() {
            let dir = self.themes_dir();
            let (themes, errors) = themes::load_all(dir.as_deref());
            self.custom_themes = themes;
            for e in &errors {
                self.toasts.warning(trf!("Theme: {e}", e = e));
            }
            self.theme_errors = errors;
            self.apply_appearance(ctx);
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if log::log_enabled!(log::Level::Debug) {
            // Only shortcuts: what is written is nobody's business.
            ctx.input(|i| {
                for event in &i.events {
                    if let egui::Event::Key {
                        key,
                        pressed,
                        modifiers,
                        ..
                    } = event
                        && (modifiers.command || modifiers.alt)
                    {
                        log::debug!("{:.2}: {key:?} pressed {pressed} with {modifiers:?}", i.time);
                    }
                }
            });
        }
        // While Settings › Shortcuts waits for a new key, the key belongs to it alone:
        // take it out of the input so neither the dialog (Esc) nor anything else sees it.
        let capture_id = egui::Id::unique("shortcut-capture");
        if self.settings_open && ctx.data(|d| d.get_temp::<String>(capture_id)).is_some() {
            let pressed = ctx.input_mut(|i| {
                let key = i.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                });
                i.events
                    .retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
                if let Some((key, _)) = key {
                    i.keys_down.remove(&key);
                }
                key
            });
            if let Some(pressed) = pressed {
                ctx.data_mut(|d| d.insert_temp(capture_id.with("key"), pressed));
            }
            return;
        }
        if self.lightbox_keys(ctx) {
            return;
        }
        let modal =
            self.prompt.is_some() || self.confirm_delete.is_some() || self.settings_open || self.details.is_some();
        let modal = modal || self.plugin_form.is_some();
        if modal {
            return;
        }
        // In a shell every key is the shell's, but the one that leaves it.
        if crate::terminal::has_keys(ctx) {
            if ctx.input_mut(|i| !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, egui::Key::F4)) {
                self.toggle_terminal();
            }
            return;
        }
        if self.menu_search.take_keys(ctx) {
            return;
        }
        if let Some(command) = self.global_keys.command_cloned(ctx) {
            self.handle(ctx, command);
            return;
        }
        // Escape pauses what is playing in the previewer. Menus and text fields go first.
        if self.playback.is_playing()
            && !ctx.egui_wants_keyboard_input()
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.pause_player();
            return;
        }
        // Mouse side buttons: back / forward, like every file manager.
        let (back, forward) = ctx.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Extra1),
                i.pointer.button_pressed(egui::PointerButton::Extra2),
            )
        });
        if back {
            self.handle(ctx, Command::Back);
        }
        if forward {
            self.handle(ctx, Command::Forward);
        }
        let paste_untold = self.paste_untold(ctx);
        if ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            self.look_at_clipboard();
        }
        if ctx.egui_wants_keyboard_input() || self.tab().rename.is_some() {
            return;
        }
        if self.chooser_keys(ctx) {
            return;
        }
        // egui-winit turns Ctrl+C / Ctrl+X / Ctrl+V into clipboard events, not key presses.
        let clip_events: Vec<egui::Event> = ctx.input(|i| {
            i.events
                .iter()
                .filter(|e| matches!(e, egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)))
                .cloned()
                .collect()
        });
        for event in clip_events {
            match event {
                egui::Event::Copy | egui::Event::Cut if crate::copy_key::is_for_text(ctx) => {}
                egui::Event::Copy => self.handle(ctx, Command::Copy),
                egui::Event::Cut => self.handle(ctx, Command::Cut),
                egui::Event::Paste(text) => self.paste_text(ctx, &text),
                _ => {}
            }
        }
        if paste_untold {
            self.look_at_clipboard();
            if self.clip_in_system {
                self.handle(ctx, Command::Paste);
            }
        }
        if self.typing(ctx) {
            return;
        }
        if let Some(command) = self.list_keys.command_cloned(ctx) {
            // Backspace goes where the user expects it: up, or back.
            let backspace = command == Command::Up && ctx.input(|i| i.keys_down.contains(&egui::Key::Backspace));
            let command = if backspace && self.settings.backspace_back {
                Command::Back
            } else {
                command
            };
            self.handle(ctx, command);
            return;
        }
        let open_menu =
            ctx.input(|i| i.key_pressed(egui::Key::Menu) || (i.key_pressed(egui::Key::F10) && i.modifiers.shift));
        if open_menu {
            self.context_target = self.tab().selected_paths().into_iter().next();
        }
        let (up, down, home, end, pgup, pgdn, shift) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::Home),
                i.key_pressed(egui::Key::End),
                i.key_pressed(egui::Key::PageUp),
                i.key_pressed(egui::Key::PageDown),
                i.modifiers.shift,
            )
        });
        let photos = self.tab().view == ViewMode::Photos;
        let grid = photos || self.tab().view == ViewMode::Grid;
        let (left, right) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
            )
        });
        let step = |tab: &Tab, down: bool| match (grid, down) {
            (true, _) => tab.grid_step(crate::views::grid_columns(ctx).max(1), down),
            (false, true) => 1,
            (false, false) => -1,
        };
        let beside = self.tab().cursor.filter(|_| photos && (up || down));
        let beside = beside.map(|c| (c, self.photos.step(c, down).unwrap_or(c)));
        let unfolds = self.settings.unfold_folders && (left || right) && !shift;
        let (hidden, waker) = (self.settings.show_hidden, self.waker.clone());
        let tab = self.tab_mut();
        if unfolds && !grid && ctx.input(|i| i.modifiers.is_none()) {
            tab.unfold_key(right, hidden, &waker);
        } else if let Some((from, to)) = beside {
            tab.move_cursor(to as isize - from as isize, shift);
        } else if up || down {
            tab.move_cursor(step(tab, down), shift);
        } else if grid && left {
            tab.move_cursor(-1, shift);
        } else if grid && right {
            tab.move_cursor(1, shift);
        } else if home {
            tab.move_cursor(-isize::MAX / 2, shift);
        } else if end {
            tab.move_cursor(isize::MAX / 2, shift);
        } else if pgup {
            tab.move_cursor(-20, shift);
        } else if pgdn {
            tab.move_cursor(20, shift);
        }
    }
}

fn suppressed_hand_key() -> egui::Id {
    egui::Id::unique("ferret-suppress-pointing-hand")
}

/// Keeps the default arrow cursor over a clickable background region.
pub fn suppress_pointing_hand(ctx: &egui::Context, id: egui::Id) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<egui::Id>>(suppressed_hand_key())
            .push(id);
    });
}

/// Buttons and links show a hand cursor. Rows that can also be dragged (files, tabs)
/// keep the arrow unless they opt in, and text fields keep their own cursor.
fn pointing_hand_on_clickables(ctx: &egui::Context) {
    let suppressed: Vec<egui::Id> = ctx.data_mut(|d| {
        let list = d.get_temp_mut_or_default::<Vec<egui::Id>>(suppressed_hand_key());
        std::mem::take(list)
    });
    if ctx.output(|o| o.cursor_icon) != egui::CursorIcon::Default {
        return;
    }
    let hovered: Vec<egui::Id> = ctx.interaction_snapshot(|s| s.hovered.iter().copied().collect());
    let clickable = hovered.into_iter().any(|id| {
        !suppressed.contains(&id)
            && ctx
                .read_response(id)
                .is_some_and(|r| r.sense.senses_click() && !r.sense.senses_drag() && r.enabled())
    });
    if clickable {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::preview::forget_server_copy();
        ferret_plugins::sessions::close_all();
        self.listeners.end();
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        self.dnd.tell_let_go(input);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.theme.sync_system(ctx) {
            crate::fonts::snap_text_styles(ctx);
        } else {
            crate::fonts::snap_if_scale_changed(ctx);
        }
        self.poll_workers(ctx);
        self.sync_chooser();
        self.dnd.poll_remote();
        self.keyboard(ctx);
        self.open_listed();
        self.preview_follow_selection();
        let file = match self.tab().selected_paths().as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        };
        crate::copy_key::shown(ctx, file);
        self.sync_window_geometry(ctx);
        self.sync_labels();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.dnd.begin_frame(&ctx);
        self.paint_see_through(ui);
        for command in crate::shell::show(ui, self) {
            self.handle(&ctx, command);
        }
        pointing_hand_on_clickables(&ctx);
        // A theme dropped while looking at the settings is installed, not moved.
        let theme =
            |e: &mut crate::dnd::PendingExternal| e.paths.iter().any(|p| p.extension().is_some_and(|x| x == "toml"));
        if self.settings_open
            && let Some(ext) = self.dnd.pending_external.take_if(theme)
        {
            self.install_theme_files(&ctx, &ext.paths);
        }
        let (light, wait) = (!self.is_dark(), self.settings.spring_ms);
        self.dnd.cascade(&ctx, &mut self.icons, light, wait, &self.waker);
        if let Some(command) = self.swipe(&ctx) {
            self.handle(&ctx, command);
        }
        if let Some(completed) = self.dnd.finish_frame(&ctx, Some(frame), self.current_dir()) {
            match completed.action {
                crate::dnd::DropAction::MoveInto(dest) if self.dnd.asks => self.ask_drop(&ctx, completed.paths, dest),
                _ => self.execute_drop(completed),
            }
        }
        if !crisol::is_maximized(&ctx) {
            let t = crisol::theme::current(&ctx);
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                ui.scope_id().with("window-border"),
            ));
            painter.rect_stroke(
                ctx.content_rect(),
                egui::CornerRadius::ZERO,
                egui::Stroke::new(1.0, t.border),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.window_clear()
    }
}

impl WorkbenchApp for App {
    type Command = Command;

    fn sidebar_visible(&self) -> bool {
        self.sidebar
    }
    fn sidebar_width(&self) -> f32 {
        self.settings.sidebar_width_f32()
    }
    fn tab_strip_visible(&self) -> bool {
        !self.tabs_are_vertical()
    }
    fn status_bar_visible(&self) -> bool {
        true
    }
    fn right_panel_visible(&self) -> bool {
        // A split puts each preview inside its own column. The shared right panel
        // would be driven by both toolbars at once.
        if self.other.is_some() {
            return false;
        }
        self.settings.show_preview || (self.tab().location == Location::MyPc && self.selected_device.is_some())
    }
    fn right_panel_width(&self) -> f32 {
        self.settings.preview_width_f32()
    }
    fn title_bar(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        self.ui_title_bar(ui)
    }
    fn sidebar(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        crate::fonts::area(ui, self.settings.sidebar_text, |ui| self.ui_sidebar(ui))
    }
    fn tab_strip(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        self.ui_tab_strip(ui)
    }
    fn central(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        crate::fonts::area(ui, self.settings.list_text, |ui| {
            self.ui_chooser(ui);
            let height = self.drawer_height(ui.ctx());
            let whole = ui.available_rect_before_wrap();
            let cut = (whole.bottom() - height).max(whole.top());
            let mut commands = Vec::new();
            let above = egui::Rect::from_min_max(whole.min, egui::pos2(whole.right(), cut));
            // The files keep who they are when the drawer comes and goes: it does in the middle
            // of a drag, and those who read the window lose them otherwise.
            let files = egui::UiBuilder::new()
                .max_rect(above)
                .scope_id(egui::Id::unique("ferret-files"));
            ui.scope_builder(files, |ui| {
                commands.extend(self.ui_central(ui));
            });
            if height == 0.0 {
                return commands;
            }
            let below = egui::Rect::from_min_max(egui::pos2(whole.left(), cut), whole.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(below), |ui| {
                commands.extend(self.ui_drawer(ui));
            });
            commands
        })
    }
    fn right_panel(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        crate::fonts::area(ui, self.settings.preview_text, |ui| self.ui_preview(ui))
    }
    fn status_bar(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        self.ui_status_bar(ui)
    }
    fn overlays(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        self.ui_overlays(ui)
    }
}

/// Applies finished listings to every tab of one pane, including the one that is not focused.
fn poll_listings(
    tabs: &mut [Tab],
    settings: &Settings,
    sizes: &crate::sizes::Sizes,
    sizes_changed: bool,
    measured: &[PathBuf],
) {
    for tab in tabs {
        let sort = settings.sort_for(tab.location.place().as_deref());
        let loaded = tab.poll(sort);
        if loaded || sizes_changed {
            fill_totals(tab, sizes);
        }
        let finished = tab.location.dir().is_some_and(|d| measured.iter().any(|m| m == d));
        if sort.key == SortKey::Size && (finished || (loaded && !sizes.is_measuring_dir(tab))) {
            tab.resort(sort);
        }
    }
}

/// Puts the known folder sizes into a tab's entries (for the size column and sorting).
fn fill_totals(tab: &mut Tab, sizes: &crate::sizes::Sizes) {
    for entry in tab.entries.iter_mut().chain(tab.unfolded.entries_mut()) {
        if entry.is_dir() {
            entry.total = sizes.totals(&entry.path).map(|t| t.bytes);
        }
    }
}
