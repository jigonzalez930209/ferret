//! Explorer toolbar, filter box, cloud badge and breadcrumb path bar.
use std::path::PathBuf;

use crisol::components::prelude::*;
use crisol::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, pos2, vec2};
use crisol::theme;
use ferret_core::entry::Entry;
use ferret_core::i18n::tr;
use ferret_core::settings::ViewMode;
use ferret_core::trf;

use crate::app::App;
use crate::button::Button;
use crate::commands::Command;
use crate::dnd::{DropAction, PRIORITY_HEADER};
use crate::tab::Location;

use super::{breadcrumbs, crumb_height};

impl App {
    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let (can_back, can_fwd) = (!self.tab().back.is_empty(), !self.tab().forward.is_empty());
        let can_up = self.tab().location.has_parent();
        let items = self.settings.toolbar_items();
        // In a narrow pane the path matters more than the view buttons (Ctrl+1…4 and the
        // View menu still change the view).
        let narrow = ui.available_width() < 600.0;
        let shown: Vec<&'static str> = items
            .iter()
            .filter(|i| i.2 && !(narrow && i.0 == "view_switcher"))
            .map(|i| i.0)
            .collect();
        let at = shown.iter().position(|id| *id == "path").unwrap_or(0);
        let (left, right) = shown.split_at(at);
        let named = |id: &'static str| (id, items.iter().find(|i| i.0 == id).map_or(id, |i| i.1));
        let bar = ui.available_rect_before_wrap();
        // Behind the buttons: what is not one of them opens the toolbar's own menu.
        let height = 28f32.max(ui.spacing().interact_size.y);
        let behind = ui.interact(
            Rect::from_min_size(bar.min, vec2(bar.width(), height)),
            ui.scope_id().with("ferret-toolbar-menu"),
            Sense::CLICK,
        );
        behind.context_menu(|ui| self.toolbar_menu(ui, commands));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = (4.0 * crate::chrome::density_factor(ui.ctx())).round();
            let mut moved = None;
            for &id in left {
                moved = moved.or(drag_area(ui, named(id)));
                let from = ui.cursor().left();
                self.toolbar_item(ui, id, false, (can_back, can_fwd, can_up), commands);
                let span = from..=ui.cursor().left();
                note_area(ui, id, Rect::from_x_y_ranges(span, bar.top()..=bar.top() + height));
            }
            ui.add_space(4.0);
            // Right-hand controls first so the path takes the remaining width.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for &id in right.iter().skip(1).rev() {
                    moved = moved.or(drag_area(ui, named(id)));
                    let from = ui.cursor().right();
                    self.toolbar_item(ui, id, true, (can_back, can_fwd, can_up), commands);
                    let span = ui.cursor().right()..=from;
                    note_area(ui, id, Rect::from_x_y_ranges(span, bar.top()..=bar.top() + height));
                }
                ui.add_space(6.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.path_bar(ui, commands));
            });
            if let Some((what, onto)) = moved {
                let at = |id| items.iter().position(|i| i.0 == id);
                if let (Some(from), Some(to)) = (at(what), at(onto)) {
                    self.settings.move_toolbar_item(from, to);
                    self.save_settings();
                }
            }
        });
    }

    fn toolbar_menu(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let mut set = None;
        for (id, name, shown) in self.settings.toolbar_items() {
            let mut value = shown;
            if id != "path" && ui.checkbox(&mut value, name).changed() {
                set = Some((id, value));
            }
        }
        if let Some((id, value)) = set {
            self.settings.set_toolbar_item(id, value);
            self.save_settings();
        }
        ui.separator();
        if ui.button(tr("Customize Toolbar…")).clicked() {
            commands.push(Command::CustomizeToolbar);
            ui.close();
        }
    }

    /// One toolbar item. `rtl`: it is being laid out from the right.
    fn toolbar_item(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        rtl: bool,
        (can_back, can_fwd, can_up): (bool, bool, bool),
        commands: &mut Vec<Command>,
    ) {
        let in_folder = self.current_dir().is_some();
        let my_pc = self.tab().location == Location::MyPc;
        let mut button =
            |app: &mut Self, ui: &mut egui::Ui, icon: &str, tip: &str, enabled: bool, active: bool, command| {
                if IconButton::new(icon, tip)
                    .enabled(enabled)
                    .active(active)
                    .show(ui, &mut app.icons)
                    .clicked()
                {
                    commands.push(command);
                }
            };
        match id {
            "navigation" => {
                let mut all = [
                    ("chevron-left", tr("Back (Alt+Left)"), can_back, Command::Back),
                    ("chevron-right", tr("Forward (Alt+Right)"), can_fwd, Command::Forward),
                    ("arrow-up", tr("Parent folder (Alt+Up)"), can_up, Command::Up),
                ];
                if rtl {
                    all.reverse();
                }
                for (icon, tip, enabled, command) in all {
                    button(self, ui, icon, tip, enabled, false, command);
                }
            }
            "separator" | "separator_2" => {
                let (rect, _) = ui.allocate_exact_size(vec2(9.0, 18.0), Sense::hover());
                let stroke = egui::Stroke::new(1.0, theme::current(ui.ctx()).border);
                ui.painter().vline(rect.center().x, rect.y_range(), stroke);
            }
            "spacer" => ui.add_space((ui.available_width() * 0.25).clamp(8.0, 240.0)),
            "home" => button(
                self,
                ui,
                "house",
                tr("Home folder (Alt+Home)"),
                true,
                false,
                Command::Home,
            ),
            "refresh" => button(
                self,
                ui,
                "refresh-cw",
                tr("Refresh (Ctrl+R)"),
                true,
                false,
                Command::Refresh,
            ),
            "undo" => {
                let last = self.journal.undo.last().map(ferret_core::undo::Step::describe);
                let tip = last.as_ref().map_or_else(
                    || tr("Nothing to undo").to_owned(),
                    |l| trf!("Undo: {l} (Ctrl+Z)", l = l),
                );
                button(self, ui, "undo-2", &tip, last.is_some(), false, Command::Undo);
            }
            "hidden" => {
                let on = self.settings.show_hidden;
                button(
                    self,
                    ui,
                    "eye",
                    tr("Show hidden files (Ctrl+H)"),
                    true,
                    on,
                    Command::ToggleHidden,
                );
            }
            "split" => {
                let on = self.other.is_some();
                button(
                    self,
                    ui,
                    "columns-2",
                    tr("Split into two folders (F3)"),
                    true,
                    on,
                    Command::ToggleSplit,
                );
            }
            "new_folder" => button(
                self,
                ui,
                "folder-plus",
                tr("New folder (Ctrl+Shift+N)"),
                in_folder,
                false,
                Command::NewFolder,
            ),
            "terminal" => button(
                self,
                ui,
                "terminal",
                tr("Open in terminal (F4)"),
                in_folder,
                false,
                Command::OpenInTerminal(None),
            ),
            "previewer" => {
                let on = self.settings.show_preview;
                let enabled = !my_pc || self.selected_device.is_some();
                button(
                    self,
                    ui,
                    "panel-right",
                    tr("Previewer (Space)"),
                    enabled,
                    on,
                    Command::TogglePreview,
                );
            }
            "plugins" => {
                for (plugin, action, icon, title) in self.plugin_toolbar_buttons() {
                    if !self.settings.plugin_button_shown(&plugin, &action) {
                        continue;
                    }
                    button(
                        self,
                        ui,
                        &icon,
                        &title,
                        in_folder,
                        false,
                        Command::RunPluginAction { plugin, action },
                    );
                }
            }
            "view_switcher" => {
                let view = self.tab().view;
                let mut all = [
                    (ViewMode::List, "list", tr("List (Ctrl+1)")),
                    (ViewMode::Grid, "layout-grid", tr("Grid (Ctrl+2)")),
                    (ViewMode::Columns, "columns-3", tr("Columns (Ctrl+3)")),
                    (ViewMode::Map, "chart-pie", tr("Disk usage map (Ctrl+4)")),
                    (ViewMode::Photos, "images", tr("Photos (Ctrl+5)")),
                ];
                if rtl {
                    all.reverse();
                }
                // Simple: the two that everybody knows, and the one in use.
                let simple = self.settings.simple_interface;
                let shown = |m: ViewMode| !simple || matches!(m, ViewMode::List | ViewMode::Grid) || m == view;
                for (mode, icon, tip) in all.into_iter().filter(|v| shown(v.0)) {
                    button(self, ui, icon, tip, !my_pc, view == mode, Command::SetView(mode));
                }
            }
            "filter" => {
                ui.add_space(6.0);
                self.filter_field(ui, in_folder);
                // Without room the path matters more: what the menu does can be written.
                if ui.available_width() < 110.0 {
                    return;
                }
                let listed = in_folder || !self.tab().entries.is_empty();
                let some = !ferret_core::query::filters(&self.tab().filter).is_empty();
                let funnel = IconButton::new("list-filter", tr("Filter by kind, date, size…"))
                    .enabled(listed)
                    .active(some)
                    .show(ui, &mut self.icons);
                self.filter_menu(&funnel, commands);
            }
            "new" => {
                let enabled = in_folder || self.tab().location.server().is_some();
                let t = theme::current(ui.ctx());
                // A plus and the arrow of a menu; the names are in the menu.
                let new_button = Button::new("")
                    .variant(ButtonVariant::Secondary)
                    .enabled(enabled)
                    .width(52.0)
                    .show(ui)
                    .on_hover_text(tr("New"));
                crate::states::name(ui, &new_button, tr("New"));
                let rect = new_button.rect;
                let (color, muted) = if enabled {
                    (t.accent, t.text_muted)
                } else {
                    (t.text_muted.gamma_multiply(0.5), t.text_muted.gamma_multiply(0.5))
                };
                let y = rect.center().y;
                self.icons
                    .paint(ui, "circle-plus", pos2(rect.center().x - 9.0, y), 17.0, color);
                self.icons
                    .paint(ui, "chevron-down", pos2(rect.center().x + 12.0, y), 13.0, muted);
                egui::Popup::menu(&new_button).show(|ui| {
                    ui.set_min_width(150.0);
                    if ui.button(tr("New Folder…")).clicked() {
                        commands.push(Command::NewFolder);
                    }
                    if ui.button(tr("New File…")).clicked() {
                        commands.push(Command::NewFile);
                    }
                    let templates = self.template_items(crate::menu::Menu::new());
                    if !templates.is_empty() {
                        ui.separator();
                        commands.extend(templates.show(ui, &mut self.icons));
                    }
                });
            }
            _ => {}
        }
    }

    /// Typing filters this folder; Enter searches recursively below it.
    fn filter_field(&mut self, ui: &mut egui::Ui, enabled: bool) {
        let id = ui.scope_id().with("ferret-filter");
        let hidden = self.settings.show_hidden;
        let gitignore = self.settings.search_gitignore;
        let waker = self.waker.clone();
        let focus = std::mem::take(&mut self.focus_filter);
        let index = self.index_for(self.tab().location.dir());
        // Inside an archive or a server only what is listed is filtered.
        let listed = self.tab().location.archive().is_some() || self.tab().location.server().is_some();
        let tab = self.tab_mut();
        let searching = tab.search.is_some();
        // A stable box: tall as the icons beside it, never half the window.
        let width = (ui.available_width() * 0.34).clamp(148.0, 260.0);
        let response = ui.add(
            crate::fonts::field(&mut tab.filter)
                .id(id)
                .interactive(enabled || listed)
                // Room for the magnifier.
                .margin(egui::Margin {
                    left: 28,
                    right: 8,
                    top: 0,
                    bottom: 0,
                })
                .hint_text(if enabled {
                    tr("Filter · Enter searches")
                } else if listed {
                    tr("Filter")
                } else {
                    tr("Search in a folder")
                })
                .desired_width(width),
        );
        if focus {
            response.request_focus();
        }
        if response.changed() {
            if searching {
                tab.search = None;
            }
            tab.refilter();
        }
        if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let q = tab.filter.clone();
            tab.start_search(q, hidden, gitignore, index, &waker);
        }
        // Esc makes the field lose focus in the same frame, so check both.
        if (response.has_focus() || response.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            tab.filter.clear();
            tab.search = None;
            tab.refilter();
        }
        let at = pos2(response.rect.left() + 15.0, response.rect.center().y);
        let color = theme::current(ui.ctx()).text_muted;
        self.icons.paint(ui, "search", at, 14.0, color);
    }

    /// Where the contents of a file kept by a cloud service are.
    pub(super) fn cloud_badge(
        &mut self,
        ui: &mut egui::Ui,
        entry: &Entry,
        cloud: ferret_core::cloud::State,
        center: egui::Pos2,
    ) {
        use ferret_core::cloud::{State, service};
        let t = theme::current(ui.ctx());
        let color = match cloud {
            State::Online => t.accent,
            State::Conflict => t.warning,
            State::Here | State::Kept => t.success,
        };
        self.icons.paint(ui, cloud.icon(), center, 12.0, color);
        let hover = Rect::from_center_size(center, vec2(16.0, 16.0));
        let id = ui.scope_id().with(("cloud-hint", &entry.path));
        ui.interact(hover, id, Sense::hover()).on_hover_ui(|ui| {
            let service = service(&entry.path).unwrap_or(tr("Cloud"));
            ui.label(format!("{service}: {}", cloud.label().to_lowercase()));
        });
    }

    /// The mark of a link; another one when it goes nowhere.
    pub(super) fn link_badge(&mut self, ui: &mut egui::Ui, entry: &Entry, center: egui::Pos2) {
        let t = theme::current(ui.ctx());
        let (icon, color, hint) = if entry.kind == ferret_core::entry::EntryKind::BrokenLink {
            ("unlink", t.warning, tr("Broken link: what it points to is not there"))
        } else {
            (
                "corner-up-right",
                t.accent,
                tr("Shortcut: this item points to another location"),
            )
        };
        self.icons.paint(ui, icon, center, 12.0, color);
        let hover = Rect::from_center_size(center, vec2(16.0, 16.0));
        let id = ui.scope_id().with(("link-hint", &entry.path));
        ui.interact(hover, id, Sense::hover()).on_hover_text(hint);
    }

    fn path_bar(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        if self.path_edit.is_some() {
            self.path_field(ui, commands);
            return;
        }
        let location = self.tab().location.clone();
        let editable = location.dir().is_some();
        let (rect, bar) = ui.allocate_exact_size(vec2(ui.available_width(), crumb_height(ui.ctx())), Sense::CLICK);
        // Framed like a field and led by a folder: it is told apart from the buttons around it.
        let corners = crisol::style::get(ui.ctx()).control();
        ui.painter().rect_filled(rect, corners, t.sunken);
        ui.painter().rect_stroke(
            rect,
            corners,
            egui::Stroke::new(1.0, t.border),
            egui::StrokeKind::Inside,
        );
        // Where it is narrow, the name of the folder needs the room more.
        let lead = if rect.width() > 220.0 { 28.0 } else { 8.0 };
        if lead > 8.0 {
            let at = pos2(rect.left() + 15.0, rect.center().y);
            self.icons.paint(ui, "folder", at, 14.0, t.accent);
        }
        let mut navigated = false;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_max(
                    pos2(rect.left() + lead, rect.top()),
                    pos2(rect.right() - 8.0, rect.bottom()),
                ))
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                match &location {
                    Location::Dir(dir) => {
                        // Clip to the bar, and drop leading crumbs that do not fit:
                        // a "…" before the rest opens the nearest hidden folder.
                        ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                        let crumbs = breadcrumbs(dir);
                        let n = crumbs.len();
                        let paths: Vec<PathBuf> = crumbs.iter().map(|(_, p)| p.clone()).collect();
                        let first = first_fitting_crumb(ui, &crumbs, ui.available_width());
                        if first > 0 {
                            let hidden = crumbs[first - 1].1.clone();
                            let btn = ui
                                .add(egui::Button::new(RichText::new("…").color(t.text_muted)).frame(false))
                                .on_hover_text(hidden.to_string_lossy());
                            crate::states::name(ui, &btn, &hidden.to_string_lossy());
                            let parent_label = ferret_core::places::folder_name(&hidden);
                            self.dnd.register_rect(
                                ui,
                                btn.rect,
                                DropAction::MoveInto(hidden.clone()),
                                PRIORITY_HEADER,
                                crisol::style::get(ui.ctx()).control(),
                                parent_label,
                            );
                            if btn.clicked() {
                                navigated = true;
                                commands.push(Command::Go(Location::Dir(hidden)));
                            }
                            ui.label(RichText::new("/").color(t.text_muted));
                        }
                        for (i, (label, path)) in crumbs.into_iter().enumerate().skip(first) {
                            let last = i + 1 == n;
                            let text = RichText::new(&label).color(if last { t.text } else { t.text_muted });
                            let text = if last { text.strong() } else { text };
                            let btn = ui.add(egui::Button::new(text).frame(false));
                            if label == "/" {
                                // A screen reader has no word for a "/".
                                btn.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::Role::Button, true, tr("File System"))
                                });
                            }
                            if last && editable && btn.clicked() {
                                commands.push(Command::EditPath);
                            }
                            if !last {
                                self.dnd.register_rect(
                                    ui,
                                    btn.rect,
                                    DropAction::MoveInto(path.clone()),
                                    PRIORITY_HEADER,
                                    crisol::style::get(ui.ctx()).control(),
                                    &label,
                                );
                                if btn.clicked() {
                                    navigated = true;
                                    commands.push(Command::Go(Location::Dir(path.clone())));
                                }
                            }
                            // The root is itself a "/".
                            if !last
                                && label != "/"
                                && let Some(to) = self.crumb_menu(ui, &path, paths.get(i + 1).map(PathBuf::as_path))
                            {
                                navigated = true;
                                commands.push(Command::Go(Location::Dir(to)));
                            }
                        }
                    }
                    Location::Archive(..) | Location::Server(..) => {
                        // Folder of the archive › archive (or server) › folders inside it.
                        let (top, inner) = match &location {
                            Location::Archive(archive, inner) => (archive.clone(), inner),
                            Location::Server(base, inner) => (PathBuf::from(base), inner),
                            _ => return,
                        };
                        let archive = &top;
                        let at = |inner: String| match &location {
                            Location::Server(base, _) => Location::Server(base.clone(), inner),
                            _ => Location::Archive(top.clone(), inner),
                        };
                        let mut crumbs: Vec<(String, Location)> = Vec::new();
                        if location.archive().is_some()
                            && let Some(parent) = archive.parent()
                        {
                            let label = ferret_core::places::folder_name(parent);
                            crumbs.push((label, Location::Dir(parent.to_path_buf())));
                        }
                        let name = archive
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let name = match &location {
                            Location::Server(base, _) => crate::server_ui::host(base),
                            _ => name,
                        };
                        crumbs.push((name, at(String::new())));
                        let mut acc = String::new();
                        for part in inner.split('/').filter(|p| !p.is_empty()) {
                            if !acc.is_empty() {
                                acc.push('/');
                            }
                            acc.push_str(part);
                            crumbs.push((part.to_owned(), at(acc.clone())));
                        }
                        let n = crumbs.len();
                        ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                        let first = first_fitting_crumb(ui, &crumbs, ui.available_width());
                        if let Some((name, hidden)) = first.checked_sub(1).and_then(|i| crumbs.get(i)) {
                            let more = egui::Button::new(RichText::new("…").color(t.text_muted)).frame(false);
                            let more = ui.add(more).on_hover_text(name);
                            crate::states::name(ui, &more, name);
                            if more.clicked() {
                                navigated = true;
                                commands.push(Command::Go(hidden.clone()));
                            }
                            ui.label(RichText::new("/").color(t.text_muted));
                        }
                        for (i, (label, target)) in crumbs.into_iter().enumerate().skip(first) {
                            let last = i + 1 == n;
                            let text = RichText::new(&label).color(if last { t.text } else { t.text_muted });
                            let btn = ui.add(egui::Button::new(if last { text.strong() } else { text }).frame(false));
                            if !last && btn.clicked() {
                                navigated = true;
                                commands.push(Command::Go(target));
                            }
                            if !last {
                                ui.label(RichText::new("/").color(t.text_muted));
                            }
                        }
                    }
                    other => {
                        ui.label(RichText::new(other.label()).strong());
                    }
                }
            },
        );
        if editable && bar.clicked() && !navigated {
            commands.push(Command::EditPath);
        }
        if editable {
            bar.on_hover_text(tr("Click to type a path"));
        }
    }
}

/// A button of the toolbar being dragged to another place.
struct ToolDrag(&'static str);

/// Where an item of the toolbar was drawn, for [`drag_area`] in the next frame.
fn note_area(ui: &egui::Ui, id: &'static str, rect: Rect) {
    let key = ui.scope_id().with(("ferret-tool-at", id));
    ui.ctx().data_mut(|d| d.insert_temp(key, rect));
}

/// Lets an item be dragged onto another one, and says what was dropped on it. It goes before
/// the item is drawn: under its buttons, so that a click is still theirs.
fn drag_area(ui: &egui::Ui, (id, name): (&'static str, &str)) -> Option<(&'static str, &'static str)> {
    // The filter is for typing, and dragging there selects what is typed.
    if matches!(id, "filter" | "spacer") {
        return None;
    }
    let key = ui.scope_id().with(("ferret-tool-at", id));
    let rect: Rect = ui.ctx().data(|d| d.get_temp(key))?;
    if rect.width() < 8.0 {
        return None;
    }
    // Only dragging: a click still goes to the button under it.
    let grab = ui.interact(rect, ui.scope_id().with(("ferret-tool", id)), Sense::DRAG);
    let called = trf!("Move {name}", name = name);
    grab.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &called));
    grab.dnd_set_drag_payload(ToolDrag(id));
    if grab.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    if grab.dnd_hover_payload::<ToolDrag>().is_some_and(|p| p.0 != id) {
        let stroke = egui::Stroke::new(2.0, theme::current(ui.ctx()).accent);
        ui.painter().hline(rect.x_range(), rect.bottom(), stroke);
    }
    let dropped = grab.dnd_release_payload::<ToolDrag>()?;
    (dropped.0 != id).then_some((dropped.0, id))
}

/// Index of the first crumb to show so the rest fits in `width` (0: all fit). The last
/// crumb always shows.
fn first_fitting_crumb<T>(ui: &egui::Ui, crumbs: &[(String, T)], width: f32) -> usize {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let text = |t: &str| {
        ui.fonts_mut(|f| {
            f.layout_no_wrap(t.to_owned(), font.clone(), Color32::PLACEHOLDER)
                .size()
                .x
        })
    };
    let gap = ui.spacing().item_spacing.x;
    // A crumb is a frameless button (text + padding); a "/" label follows it.
    let button = |t: &str| text(t) + ui.spacing().button_padding.x * 2.0 + gap;
    let slash = text("/") + gap;
    // The current folder is painted strong: leave it a little extra room.
    let width = width - 8.0;
    let widths: Vec<f32> = crumbs.iter().map(|(label, _)| button(label) + slash).collect();
    if widths.iter().sum::<f32>() <= width {
        return 0;
    }
    let mut used = button("…") + slash;
    let mut first = crumbs.len();
    for (i, w) in widths.iter().enumerate().rev() {
        if used + w > width && first < crumbs.len() {
            break;
        }
        used += w;
        first = i;
    }
    first.max(1).min(crumbs.len().saturating_sub(1))
}
