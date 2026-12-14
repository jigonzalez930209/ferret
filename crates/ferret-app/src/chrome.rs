//! Title bar, sidebar, tab strip and status bar.
use std::path::{Path, PathBuf};

use crisol::components::prelude::*;
use crisol::egui::{self, Align, Layout, RichText, Sense, Vec2};
use crisol::{StatusItem, TitleBar, apply_window_action, is_maximized, show_title_bar, theme, title_menu};
use ferret_core::format;
use ferret_core::settings::{DEFAULT_SIDEBAR_WIDTH, ViewMode};

use crate::app::App;
use crate::commands::Command;
use crate::menu::Menu;
use crate::tab::Location;

pub const ROW_HEIGHT: f32 = 30.0;

/// One sidebar row: icon + label, selected when it is the current location.
pub fn place_row(
    ui: &mut egui::Ui,
    icons: &mut crisol::Icons,
    icon: &str,
    label: &str,
    selected: bool,
) -> egui::Response {
    let t = theme::current(ui.ctx());
    let width = ui.available_width();
    let height = ROW_HEIGHT.max((crate::fonts::size(ui.ctx(), 13.0) * 2.2).round());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let radius = crisol::style::get(ui.ctx()).control();
    if selected {
        ui.painter().rect_filled(rect, radius, t.selection);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, radius, t.hover);
    }
    let color = if selected { t.text } else { t.text_muted };
    icons.paint(ui, icon, egui::pos2(rect.left() + 18.0, rect.center().y), 16.0, color);
    let galley = crate::fonts::one_line(
        ui,
        label,
        crate::fonts::proportional(ui.ctx(), 13.0),
        t.text,
        rect.width() - 44.0,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0),
        galley,
        t.text,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response
}

impl App {
    pub fn file_menu(&self) -> Menu {
        let has_selection = !self.tab().selected.is_empty();
        Menu::new()
            .item("square-plus", "New Tab", "Ctrl+T", Command::NewTab)
            .item("copy", "Duplicate Tab", "Ctrl+Shift+D", Command::DuplicateTab)
            .item(
                "rotate-ccw",
                "Reopen Closed Tab",
                "Ctrl+Shift+T",
                Command::ReopenClosedTab,
            )
            .enabled(!self.closed_tabs.is_empty())
            .item("folder-plus", "New Folder…", "Ctrl+Shift+N", Command::NewFolder)
            .item("file-plus", "New File…", "Ctrl+Alt+N", Command::NewFile)
            .separator()
            .item("folder-open", "Open", "Enter", Command::OpenSelection)
            .enabled(has_selection)
            .item(
                "external-link",
                "Open with Default App",
                "Ctrl+Enter",
                Command::OpenWithDefault,
            )
            .enabled(has_selection)
            .item("info", "Details", "Alt+Enter", Command::Details)
            .separator()
            .item("refresh-cw", "Check for Updates…", "", Command::CheckUpdates)
            .item("x", "Close Tab", "Ctrl+W", Command::CloseCurrentTab)
            .item("log-out", "Quit", "Ctrl+Q", Command::Quit)
    }

    pub fn edit_menu(&self) -> Menu {
        let has_selection = !self.tab().selected.is_empty();
        Menu::new()
            .item("scissors", "Cut", "Ctrl+X", Command::Cut)
            .enabled(has_selection)
            .item("copy", "Copy", "Ctrl+C", Command::Copy)
            .enabled(has_selection)
            .item("clipboard-paste", "Paste", "Ctrl+V", Command::Paste)
            .enabled(self.clipboard.is_some())
            .item("zap", "Copy to…", "F5", Command::CopyTo)
            .enabled(has_selection)
            .item("folder-input", "Move to…", "F6", Command::MoveTo)
            .enabled(has_selection)
            .separator()
            .item("pencil", "Rename", "F2", Command::Rename)
            .enabled(self.tab().selected.len() == 1)
            .item("trash-2", "Move to Trash", "Delete", Command::Trash)
            .enabled(has_selection)
            .item("x", "Delete Permanently…", "Shift+Delete", Command::DeletePermanently)
            .enabled(has_selection)
            .danger()
            .separator()
            .item("list-checks", "Select All", "Ctrl+A", Command::SelectAll)
            .item("link", "Copy Path", "Ctrl+Shift+C", Command::CopyPath)
            .enabled(has_selection)
            .separator()
            .item("settings", "Settings…", "Ctrl+,", Command::Settings)
    }

    pub fn view_menu(&self) -> Menu {
        let view = self.tab().view;
        Menu::new()
            .toggle(
                "list",
                "List",
                "Ctrl+1",
                view == ViewMode::List,
                Command::SetView(ViewMode::List),
            )
            .toggle(
                "layout-grid",
                "Grid",
                "Ctrl+2",
                view == ViewMode::Grid,
                Command::SetView(ViewMode::Grid),
            )
            .toggle(
                "columns-3",
                "Columns",
                "Ctrl+3",
                view == ViewMode::Columns,
                Command::SetView(ViewMode::Columns),
            )
            .toggle(
                "chart-pie",
                "Disk Usage Map",
                "Ctrl+4",
                view == ViewMode::Map,
                Command::SetView(ViewMode::Map),
            )
            .separator()
            .toggle(
                "eye",
                "Hidden Files",
                "Ctrl+H",
                self.settings.show_hidden,
                Command::ToggleHidden,
            )
            .toggle(
                "panel-right",
                "Previewer",
                "Space",
                self.settings.show_preview,
                Command::TogglePreview,
            )
            .toggle("panel-left", "Sidebar", "F9", self.sidebar, Command::ToggleSidebar)
            .separator()
            .item("zoom-in", "Zoom In", "Ctrl++", Command::ZoomIn)
            .item("zoom-out", "Zoom Out", "Ctrl+-", Command::ZoomOut)
            .item("scan", "Actual Size", "Ctrl+0", Command::ZoomReset)
            .separator()
            .item("search", "Command Palette…", "Ctrl+K", Command::CommandPalette)
            .item("puzzle", "Plugin Marketplace…", "", Command::OpenMarketplace)
            .item("refresh-cw", "Refresh", "Ctrl+R", Command::Refresh)
    }

    pub fn go_menu(&self) -> Menu {
        let tab = self.tab();
        Menu::new()
            .item("arrow-left", "Back", "Alt+Left", Command::Back)
            .enabled(!tab.back.is_empty())
            .item("arrow-right", "Forward", "Alt+Right", Command::Forward)
            .enabled(!tab.forward.is_empty())
            .item("arrow-up", "Parent Folder", "Alt+Up", Command::Up)
            .enabled(tab.location.dir().and_then(Path::parent).is_some())
            .item("house", "Home", "Alt+Home", Command::Home)
            .separator()
            .item("text-cursor-input", "Location…", "Ctrl+L", Command::EditPath)
            .item("search", "Search…", "Ctrl+F", Command::Find)
    }

    pub fn help_menu(&self) -> Menu {
        Menu::new()
            .item("refresh-cw", "Check for Updates…", "", Command::CheckUpdates)
            .separator()
            .item("info", "About Ferret…", "", Command::About)
    }

    pub fn ui_title_bar(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let title = self.tab().location.label();
        let mut bar = TitleBar::new("Ferret");
        bar.title = &title;
        bar.logo = "logo";
        bar.maximized = is_maximized(ui.ctx());
        let menus = [
            ("File", self.file_menu()),
            ("Edit", self.edit_menu()),
            ("View", self.view_menu()),
            ("Go", self.go_menu()),
            ("Help", self.help_menu()),
        ];
        let mut open_marketplace = false;
        let output = show_title_bar(
            ui,
            &mut self.icons,
            &bar,
            |ui, icons| {
                for (name, menu) in menus {
                    title_menu(ui, name, 0.0, |ui| {
                        if let Some(c) = menu.show(ui, icons) {
                            commands.push(c);
                        }
                    });
                }
            },
            |ui, icons| {
                if IconButton::new("puzzle", "Plugin Marketplace")
                    .show(ui, icons)
                    .clicked()
                {
                    open_marketplace = true;
                }
            },
        );
        if open_marketplace {
            commands.push(Command::OpenMarketplace);
        }
        if let Some(action) = output.window {
            apply_window_action(ui.ctx(), action);
        }
        commands
    }

    pub fn ui_sidebar(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let panel_rect = ui.max_rect();
        let drag_rect = egui::Rect::from_min_max(egui::pos2(panel_rect.max.x - 6.0, panel_rect.min.y), panel_rect.max);
        let drag_resp = ui.interact(
            drag_rect,
            ui.scope_id().with("sidebar-resize-handle"),
            Sense::drag() | Sense::click(),
        );
        if drag_resp.hovered() || drag_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if drag_resp.dragged() {
            let new_w = (f32::from(self.settings.sidebar_width) + drag_resp.drag_delta().x)
                .round()
                .clamp(160.0, 560.0) as u16;
            self.settings.sidebar_width = new_w;
        }
        if drag_resp.double_clicked() {
            self.settings.sidebar_width = DEFAULT_SIDEBAR_WIDTH;
            self.save_settings();
        } else if drag_resp.drag_stopped() {
            self.save_settings();
        }

        let location = self.tab().location.clone();
        let current = location.dir().map(Path::to_path_buf);
        let home = dirs::home_dir();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(6.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            if let Some(home) = &home
                && place_row(ui, &mut self.icons, "house", "Home", current.as_ref() == Some(home)).clicked()
            {
                commands.push(Command::Go(Location::Dir(home.clone())));
            }
            if place_row(ui, &mut self.icons, "clock", "Recent", location == Location::Recent).clicked() {
                commands.push(Command::Go(Location::Recent));
            }
            if place_row(ui, &mut self.icons, "star", "Starred", location == Location::Starred).clicked() {
                commands.push(Command::Go(Location::Starred));
            }
            if let Some(trash) = ferret_core::places::trash_dir()
                && place_row(
                    ui,
                    &mut self.icons,
                    "trash-2",
                    "Trash",
                    current.as_ref() == Some(&trash),
                )
                .clicked()
            {
                commands.push(Command::Go(Location::Dir(trash)));
            }
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);
            let favorites: Vec<PathBuf> = self.settings.favorites.clone();
            let pinned_places: Vec<PathBuf> = self.settings.pinned_places.clone();
            let places = self.user_places.clone();
            for place in &places {
                let row = place_row(
                    ui,
                    &mut self.icons,
                    place.icon,
                    &place.label,
                    current.as_ref() == Some(&place.path),
                );
                if row.clicked() {
                    commands.push(Command::Go(Location::Dir(place.path.clone())));
                }
                let icons = &mut self.icons;
                row.context_menu(|ui| {
                    let menu = Menu::new()
                        .item(
                            "folder-open",
                            "Open",
                            "",
                            Command::Go(Location::Dir(place.path.clone())),
                        )
                        .item(
                            "square-plus",
                            "Open in New Tab",
                            "",
                            Command::OpenInNewTab(place.path.clone()),
                        );
                    commands.extend(menu.show(ui, icons));
                });
            }
            for path in pinned_places.iter().filter(|p| !places.iter().any(|pl| &pl.path == *p)) {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| path.display().to_string());
                let row = place_row(ui, &mut self.icons, "pin", &name, current.as_ref() == Some(path))
                    .on_hover_text(path.to_string_lossy());
                if row.clicked() {
                    commands.push(Command::Go(Location::Dir(path.clone())));
                }
                let icons = &mut self.icons;
                row.context_menu(|ui| {
                    let menu = Menu::new()
                        .item("folder-open", "Open", "", Command::Go(Location::Dir(path.clone())))
                        .item(
                            "square-plus",
                            "Open in New Tab",
                            "",
                            Command::OpenInNewTab(path.clone()),
                        )
                        .separator()
                        .item(
                            "pin-off",
                            "Unpin from Sidebar",
                            "",
                            Command::TogglePinnedPlace(path.clone()),
                        );
                    commands.extend(menu.show(ui, icons));
                });
            }
            let folders: Vec<&PathBuf> = favorites
                .iter()
                .filter(|p| !places.iter().any(|pl| &pl.path == *p))
                .collect();
            if !folders.is_empty() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    Label::new("STARRED").size(Size::Sm).tone(Tone::Muted).show(ui);
                });
                for path in folders {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let row = place_row(ui, &mut self.icons, "folder", &name, current.as_ref() == Some(path));
                    let row = row.on_hover_text(path.to_string_lossy());
                    if row.clicked() {
                        commands.push(Command::Go(Location::Dir(path.clone())));
                    }
                    let pinned = self.settings.is_pinned_place(path);
                    let icons = &mut self.icons;
                    row.context_menu(|ui| {
                        let menu = Menu::new()
                            .item("folder-open", "Open", "", Command::Go(Location::Dir(path.clone())))
                            .item(
                                "square-plus",
                                "Open in New Tab",
                                "",
                                Command::OpenInNewTab(path.clone()),
                            )
                            .separator()
                            .item(
                                if pinned { "pin-off" } else { "pin" },
                                if pinned { "Unpin from Sidebar" } else { "Pin to Sidebar" },
                                "",
                                Command::TogglePinnedPlace(path.clone()),
                            )
                            .item(
                                "star-off",
                                "Remove from Starred",
                                "",
                                Command::ToggleFavorite(path.clone()),
                            );
                        commands.extend(menu.show(ui, icons));
                    });
                }
            }
            if !self.volumes.is_empty() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    Label::new("DEVICES").size(Size::Sm).tone(Tone::Muted).show(ui);
                });
                ui.add_space(2.0);
                let volumes = self.volumes.clone();
                for v in &volumes {
                    let resp = self.volume_card(ui, v, current.as_deref());
                    if resp.clicked() {
                        commands.push(Command::Go(Location::Dir(v.mount.clone())));
                    }
                    let icons = &mut self.icons;
                    resp.context_menu(|ui| {
                        let menu = Menu::new()
                            .item("folder-open", "Open", "", Command::Go(Location::Dir(v.mount.clone())))
                            .item(
                                "square-plus",
                                "Open in New Tab",
                                "",
                                Command::OpenInNewTab(v.mount.clone()),
                            )
                            .separator()
                            .item(
                                "chart-pie",
                                "Analyze Disk Usage",
                                "",
                                Command::AnalyzeUsage(Some(v.mount.clone())),
                            );
                        commands.extend(menu.show(ui, icons));
                    });
                    ui.add_space(4.0);
                }
            }
        });
        commands
    }

    fn volume_card(
        &mut self,
        ui: &mut egui::Ui,
        v: &ferret_core::places::Volume,
        current: Option<&Path>,
    ) -> egui::Response {
        let t = theme::current(ui.ctx());
        let selected = current == Some(v.mount.as_path());
        let response = place_row(ui, &mut self.icons, "hard-drive", &v.label, selected).on_hover_text(format!(
            "{} ({})",
            v.mount.display(),
            v.fs_type
        ));
        let used = if v.total > 0 {
            (v.used() as f32 / v.total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        ui.horizontal(|ui| {
            ui.add_space(36.0);
            let width = ui.available_width() - 8.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 4.0), Sense::hover());
            ui.painter().rect_filled(rect, 2.0, t.hover);
            let mut fill = rect;
            fill.set_width(rect.width() * used);
            ui.painter()
                .rect_filled(fill, 2.0, if used > 0.9 { t.danger } else { t.accent });
        });
        ui.horizontal(|ui| {
            ui.add_space(36.0);
            ui.label(
                RichText::new(format!("{} free of {}", format::size(v.free), format::size(v.total)))
                    .size(crate::fonts::size(ui.ctx(), 11.0))
                    .color(t.text_muted),
            );
        });
        response
    }

    pub fn ui_tab_strip(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let labels: Vec<(String, bool)> = self
            .tabs
            .iter()
            .map(|t| (t.location.label(), t.view == ferret_core::settings::ViewMode::Map))
            .collect();
        // A map tab says so with its icon.
        let items: Vec<TabItem<'_>> = labels
            .iter()
            .map(|(l, map)| TabItem::new(l, TabIcon::Glyph(if *map { "chart-pie" } else { "folder" })))
            .collect();
        let event = TabStrip::new(&items, self.active)
            .controls_width(40.0)
            .show(ui, &mut self.icons, |ui, icons| {
                if IconButton::new("plus", "New tab (Ctrl+T)").show(ui, icons).clicked() {
                    commands.push(Command::NewTab);
                }
            });
        match event {
            Some(TabEvent::Select(i)) => commands.push(Command::SelectTab(i)),
            Some(TabEvent::Close(i)) => commands.push(Command::CloseTab(i)),
            _ => {}
        }
        commands
    }

    pub fn ui_status_bar(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let tab = self.tab();
        let mut left = Vec::new();
        if let Some(search) = &tab.search {
            left.push(StatusItem::new(format!(
                "{} found{}",
                format::items(search.results.len() as u64),
                if search.done {
                    String::new()
                } else {
                    format!(" · searching ({} folders)", search.visited)
                }
            )));
        } else {
            left.push(StatusItem::new(format::items(tab.visible.len() as u64)));
        }
        let selected = tab.selected_entries();
        if !selected.is_empty() {
            let bytes: u64 = selected.iter().map(|e| e.size).sum();
            left.push(StatusItem::new(format!(
                "{} selected · {}",
                selected.len(),
                format::size(bytes)
            )));
        }
        if let Some(clip) = &self.clipboard {
            left.push(StatusItem::new(format!(
                "{} {} on clipboard",
                format::items(clip.paths.len() as u64),
                if clip.cut { "cut" } else { "copied" }
            )));
        }
        let running = self.copies.iter().filter(|c| !c.finished()).count();
        let mut right = vec![StatusItem::new("Space Preview · F5 Copy · Ctrl+, Settings")];
        if running > 0 {
            let p = self
                .copies
                .iter()
                .filter(|c| !c.finished())
                .map(|c| c.progress.fraction())
                .sum::<f32>()
                / running as f32;
            right.insert(0, StatusItem::new(format!("{running} transfer(s) · {:.0}%", p * 100.0)));
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            StatusBar::new().left_items(left).right_items(right).show(ui);
        });
        // Clicking the transfers item brings hidden copy windows back.
        if running > 0 && ui.rect_contains_pointer(ui.max_rect()) && ui.input(|i| i.pointer.primary_clicked()) {
            for c in &mut self.copies {
                c.hidden = false;
            }
        }
        let _ = &mut commands;
        commands
    }
}
