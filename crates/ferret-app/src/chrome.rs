//! Title bar, sidebar, tab strip and status bar.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::{Path, PathBuf};

use crisol::components::prelude::*;
use crisol::egui::{self, Align, Layout, Sense, Vec2};
use crisol::{StatusItem, TitleBar, apply_window_action, is_maximized, show_title_bar, theme, title_menu};
use ferret_core::format;
use ferret_core::settings::{DEFAULT_SIDEBAR_WIDTH, ViewMode};

use crate::app::App;
use crate::commands::Command;
use crate::dnd::{DropAction, DropTarget, PRIORITY_HEADER, PRIORITY_ITEM};
use crate::menu::Menu;
use crate::tab::Location;

pub const ROW_HEIGHT: f32 = 26.0;

/// A small round eject button for removable drives; true when clicked.
pub fn eject_button(ui: &mut egui::Ui, icons: &mut crisol::Icons, center: egui::Pos2, mount: &Path) -> bool {
    let t = theme::current(ui.ctx());
    let rect = egui::Rect::from_center_size(center, Vec2::splat(22.0));
    let response = ui
        .interact(rect, ui.scope_id().with(("eject", mount)), Sense::click())
        .on_hover_text(tr("Eject safely"))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.has_focus() {
        crate::states::paint_focus_ring(ui, rect, 11);
    }
    if response.hovered() {
        ui.painter().circle_filled(center, 11.0, t.accent.gamma_multiply(0.22));
    }
    let color = if response.hovered() { t.accent } else { t.text_muted };
    icons.paint(ui, "eject", center, 14.0, color);
    let name = trf!("Eject {path}", path = mount.display());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    response.clicked()
}

/// Multiplier for row heights and paddings from the density preset.
pub fn density_factor(ctx: &egui::Context) -> f32 {
    crisol::style::get(ctx).density.factor()
}

/// One sidebar row: icon + label, selected when it is the current location.
pub fn place_row(
    ui: &mut egui::Ui,
    icons: &mut crisol::Icons,
    icon: &str,
    label: &str,
    selected: bool,
) -> egui::Response {
    place_row_with_sense(ui, icons, icon, label, selected, Sense::click())
}

/// Where the color of the row about to be drawn is left.
fn place_tint() -> egui::Id {
    egui::Id::unique("ferret-place-tint")
}

pub(crate) fn row_height(ctx: &egui::Context) -> f32 {
    (ROW_HEIGHT.max(crate::fonts::size(ctx, 13.0) * 1.95) * density_factor(ctx)).round()
}

fn place_row_with_sense(
    ui: &mut egui::Ui,
    icons: &mut crisol::Icons,
    icon: &str,
    label: &str,
    selected: bool,
    sense: Sense,
) -> egui::Response {
    let t = theme::current(ui.ctx());
    let width = ui.available_width();
    let height = row_height(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);
    let radius = crisol::style::get(ui.ctx()).control();
    if selected {
        ui.painter().rect_filled(rect, radius, t.selection);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, radius, t.hover);
    }
    let tint = ui.data(|d| d.get_temp::<Option<egui::Color32>>(place_tint())).flatten();
    let color = tint.unwrap_or(if selected { t.text } else { t.text_muted });
    icons.paint(ui, icon, egui::pos2(rect.left() + 18.0, rect.center().y), 16.0, color);
    if response.has_focus() {
        crate::states::paint_focus_ring(ui, rect, radius);
    }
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

fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| path.display().to_string())
}

fn sidebar_drop_slot(ui: &mut egui::Ui, icons: &mut crisol::Icons, icon: &str, label: &str) -> egui::Rect {
    let t = theme::current(ui.ctx());
    let width = ui.available_width();
    let height = row_height(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let radius = crisol::style::get(ui.ctx()).control();
    let fill = if response.hovered() {
        t.accent.gamma_multiply(0.14)
    } else {
        t.accent.gamma_multiply(0.06)
    };
    ui.painter().rect(
        rect,
        radius,
        fill,
        egui::Stroke::new(1.0, t.accent.gamma_multiply(0.55)),
        egui::StrokeKind::Inside,
    );
    icons.paint(
        ui,
        icon,
        egui::pos2(rect.left() + 18.0, rect.center().y),
        16.0,
        t.accent,
    );
    let galley = crate::fonts::one_line(
        ui,
        label,
        crate::fonts::proportional(ui.ctx(), 12.5),
        t.text_muted,
        rect.width() - 44.0,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0),
        galley,
        t.text_muted,
    );
    rect
}

/// Around the device cards of the sidebar.
const CARD_GAP: f32 = 8.0;

impl App {
    pub fn file_menu(&self) -> Menu {
        let has_selection = !self.tab().selected.is_empty();
        Menu::new()
            .item("square-plus", tr("New Tab"), "Ctrl+T", Command::NewTab)
            .item("copy", tr("Duplicate Tab"), "Ctrl+Shift+D", Command::DuplicateTab)
            .item(
                "rotate-ccw",
                tr("Reopen Closed Tab"),
                "Ctrl+Shift+T",
                Command::ReopenClosedTab,
            )
            .enabled(!self.closed_tabs.is_empty())
            .item("folder-plus", tr("New Folder…"), "Ctrl+Shift+N", Command::NewFolder)
            .item("file-plus", tr("New File…"), "Ctrl+Alt+N", Command::NewFile)
            .item(
                "terminal",
                tr("Open in Terminal"),
                "Shift+F4",
                Command::OpenInTerminal(None),
            )
            .enabled(self.current_dir().is_some())
            .item("server", tr("Connect to Server…"), "", Command::ConnectServer(None))
            .item("wand-sparkles", tr("Automation Rules…"), "", Command::AutomationRules)
            .item_if(
                self.settings.cleanup_tools,
                "sparkles",
                tr("Clean Up…"),
                "",
                Command::Cleanup(crate::cleanup_ui::CleanupTab::Duplicates),
            )
            .item(
                "trash",
                tr("Manage Trash…"),
                "",
                Command::Cleanup(crate::cleanup_ui::CleanupTab::Trash),
            )
            .separator()
            .item("folder-open", tr("Open"), "Enter", Command::OpenSelection)
            .enabled(has_selection)
            .item(
                "external-link",
                tr("Open with Default App"),
                "Ctrl+Enter",
                Command::OpenWithDefault,
            )
            .enabled(has_selection)
            .item("info", tr("Details"), "Alt+Enter", Command::Details)
            .separator()
            .item("x", tr("Close Tab"), "Ctrl+W", Command::CloseCurrentTab)
            .item("log-out", tr("Quit"), "Ctrl+Q", Command::Quit)
    }

    pub fn edit_menu(&self) -> Menu {
        let has_selection = !self.tab().selected.is_empty();
        Menu::new()
            .item("scissors", tr("Cut"), "Ctrl+X", Command::Cut)
            .enabled(has_selection)
            .item("copy", tr("Copy"), "Ctrl+C", Command::Copy)
            .enabled(has_selection)
            .item("clipboard-paste", tr("Paste"), "Ctrl+V", Command::Paste)
            .enabled(self.clipboard.is_some())
            .item("zap", tr("Copy to…"), "F5", Command::CopyTo)
            .enabled(has_selection)
            .item("folder-input", tr("Move to…"), "F6", Command::MoveTo)
            .enabled(has_selection)
            .separator()
            .item("undo-2", tr("Undo"), "Ctrl+Z", Command::Undo)
            .enabled(!self.journal.undo.is_empty())
            .item("redo-2", tr("Redo"), "Ctrl+Shift+Z", Command::Redo)
            .enabled(!self.journal.redo.is_empty())
            .item("history", tr("Undo History…"), "", Command::UndoHistory)
            .separator()
            .item("pencil", tr("Rename"), "F2", Command::Rename)
            .enabled(self.tab().selected.len() == 1)
            .item("trash-2", tr("Move to Trash"), "Delete", Command::Trash)
            .enabled(has_selection)
            .item(
                "x",
                tr("Delete Permanently…"),
                "Shift+Delete",
                Command::DeletePermanently,
            )
            .enabled(has_selection)
            .danger()
            .separator()
            .item("list-checks", tr("Select All"), "Ctrl+A", Command::SelectAll)
            .item("link", tr("Copy Path"), "Ctrl+Shift+C", Command::CopyPath)
            .enabled(has_selection)
            .separator()
            .item("settings", tr("Settings…"), "Ctrl+,", Command::Settings)
    }

    pub fn view_menu(&self) -> Menu {
        use ferret_core::settings::PaneLayout;
        let view = self.tab().view;
        let by_rows = self.settings.pane_layout == PaneLayout::Rows;
        let menu = Menu::new()
            .toggle(
                "list",
                tr("List"),
                "Ctrl+1",
                view == ViewMode::List,
                Command::SetView(ViewMode::List),
            )
            .toggle(
                "layout-grid",
                tr("Grid"),
                "Ctrl+2",
                view == ViewMode::Grid,
                Command::SetView(ViewMode::Grid),
            )
            .toggle(
                "columns-3",
                tr("Columns"),
                "Ctrl+3",
                view == ViewMode::Columns,
                Command::SetView(ViewMode::Columns),
            )
            .toggle(
                "chart-pie",
                tr("Disk Usage Map"),
                "Ctrl+4",
                view == ViewMode::Map,
                Command::SetView(ViewMode::Map),
            )
            .toggle(
                "images",
                tr("Photos"),
                "Ctrl+5",
                view == ViewMode::Photos,
                Command::SetView(ViewMode::Photos),
            )
            .separator();
        let menu = self
            .group_items(menu)
            .separator()
            .toggle(
                "layout-dashboard",
                tr("Simple Interface"),
                "",
                self.settings.simple_interface,
                Command::ToggleSimple,
            )
            .toggle(
                "eye",
                tr("Hidden Files"),
                "Ctrl+H",
                self.settings.show_hidden,
                Command::ToggleHidden,
            )
            .toggle(
                "panel-right",
                tr("Previewer"),
                "Space",
                self.settings.show_preview,
                Command::TogglePreview,
            )
            .toggle("panel-left", tr("Sidebar"), "F9", self.sidebar, Command::ToggleSidebar)
            .toggle(
                "terminal",
                tr("Terminal"),
                "F4",
                self.terminal.open,
                Command::ToggleTerminal,
            )
            .toggle(
                "columns-2",
                tr("Split Folders"),
                "F3",
                self.other.is_some(),
                Command::ToggleSplit,
            )
            .item_if(
                self.other.is_some(),
                "plus",
                tr("Add Another Folder"),
                "Shift+F3",
                Command::AddPane,
            )
            .item_if(
                self.other.is_some(),
                if by_rows { "columns-2" } else { "rows-2" },
                if by_rows {
                    tr("Folders Side by Side")
                } else {
                    tr("Folders One Above the Other")
                },
                "",
                Command::SetPaneLayout(if by_rows { PaneLayout::Auto } else { PaneLayout::Rows }),
            )
            .item_if(
                self.pane_count() > 2 && self.settings.pane_layout != PaneLayout::Columns,
                "columns-3",
                tr("Folders in a Row of Columns"),
                "",
                Command::SetPaneLayout(PaneLayout::Columns),
            )
            .item_if(
                self.other.is_some(),
                "arrow-left-right",
                tr("Swap Folders"),
                "Ctrl+U",
                Command::SwapPanes,
            )
            .item_if(
                self.other.is_some(),
                "git-compare",
                tr("Mark Differences"),
                "",
                Command::CompareWithNextTab,
            )
            .item_if(
                self.other.is_some(),
                "folder-sync",
                tr("Update Other Side…"),
                "",
                Command::SyncToOther,
            )
            .item("folder-sync", tr("Synchronized Folders…"), "", Command::SyncPairs)
            .item_if(
                self.other.is_some(),
                "link-2",
                if self.settings.sync_panes {
                    tr("Move Each Folder on Its Own")
                } else {
                    tr("Move Both Folders Together")
                },
                "",
                Command::ToggleSyncPanes,
            )
            .separator()
            .item("layout-panel-left", tr("Save Layout…"), "", Command::SaveWorkspace)
            .item("square-plus", tr("Save These Tabs…"), "", Command::SaveTabGroup)
            .item("zoom-in", tr("Zoom In"), "Ctrl++", Command::ZoomIn)
            .item("zoom-out", tr("Zoom Out"), "Ctrl+-", Command::ZoomOut)
            .item("scan", tr("Actual Size"), "Ctrl+0", Command::ZoomReset)
            .separator()
            .item("search", tr("Command Palette…"), "Ctrl+K", Command::CommandPalette)
            .item("puzzle", tr("Plugin Marketplace…"), "", Command::OpenMarketplace)
            .item("refresh-cw", tr("Refresh"), "Ctrl+R", Command::Refresh);
        ferret_core::settings::Workspace::builtin()
            .into_iter()
            .chain(self.settings.workspaces.iter().cloned())
            .fold(menu.separator(), |menu, w| {
                let now = self.settings.sidebar_open == w.sidebar
                    && self.settings.show_preview == w.preview
                    && self.other.is_some() == w.split;
                let label = trf!("Layout: {name}", name = w.name);
                menu.toggle("layout-dashboard", label, "", now, Command::ApplyWorkspace(Box::new(w)))
            })
    }

    pub fn go_menu(&self) -> Menu {
        let tab = self.tab();
        let mut menu = Menu::new()
            .item("arrow-left", tr("Back"), "Alt+Left", Command::Back)
            .enabled(!tab.back.is_empty())
            .item("arrow-right", tr("Forward"), "Alt+Right", Command::Forward)
            .enabled(!tab.forward.is_empty())
            .item("arrow-up", tr("Parent Folder"), "Alt+Up", Command::Up)
            .enabled(tab.location.has_parent())
            .item("search", tr("Go Anywhere…"), "Ctrl+G", Command::GoAnywhere)
            .item("house", tr("Home"), "Alt+Home", Command::Home)
            .separator()
            .item("text-cursor-input", tr("Location…"), "Ctrl+L", Command::EditPath)
            .item("search", tr("Search…"), "Ctrl+F", Command::Find);
        let frequent = self.frequent_folders(6);
        if !frequent.is_empty() {
            menu = menu.separator();
        }
        for path in frequent {
            menu = menu.item("history", folder_name(&path), "", Command::Go(Location::Dir(path)));
        }
        menu
    }

    /// Menu of the empty parts of the sidebar.
    fn sidebar_menu(&self) -> Menu {
        let sec = self.settings.sidebar_sections;
        Menu::new()
            .toggle(
                "panel-left",
                tr("Tabs in the Sidebar"),
                "",
                self.settings.vertical_tabs,
                Command::ToggleVerticalTabs,
            )
            .toggle(
                "folder-tree",
                tr("Folder Tree"),
                "",
                sec.tree,
                Command::ToggleSidebarSection("tree"),
            )
            .toggle(
                "star",
                tr("Starred"),
                "",
                sec.starred,
                Command::ToggleSidebarSection("starred"),
            )
            .toggle(
                "history",
                tr("Frequent Folders"),
                "",
                sec.frequent,
                Command::ToggleSidebarSection("frequent"),
            )
            .toggle(
                "hard-drive",
                tr("Devices"),
                "",
                sec.devices,
                Command::ToggleSidebarSection("devices"),
            )
            .toggle(
                "server",
                tr("Servers"),
                "",
                sec.servers,
                Command::ToggleSidebarSection("servers"),
            )
            .separator()
            .item("panel-left-close", tr("Hide Sidebar"), "F9", Command::ToggleSidebar)
    }

    fn status_menu(&self) -> Menu {
        let sb = self.settings.status_bar;
        [
            ("items", tr("Item Count"), sb.item_count),
            ("selection", tr("Selection Size"), sb.selection),
            ("free", tr("Free Space"), sb.free_space),
            ("clipboard", tr("Clipboard"), sb.clipboard),
            ("transfers", tr("Transfers"), sb.transfers),
            ("hints", tr("Shortcut Hints"), sb.hints),
        ]
        .into_iter()
        .fold(Menu::new(), |menu, (id, name, on)| {
            menu.toggle("check", name, "", on, Command::ToggleStatusItem(id))
        })
    }

    pub fn help_menu(&self) -> Menu {
        Menu::new()
            .item("book-open", tr("Guide…"), "", Command::Guide)
            .item("keyboard", tr("Keyboard Shortcuts…"), "?", Command::CheatSheet)
            .item("sparkles", tr("What's New…"), "", Command::WhatsNew)
            .item("compass", tr("Welcome Tour…"), "", Command::Welcome)
            .separator()
            .item("message-square", tr("Send Feedback…"), "", Command::Feedback)
            .item("stethoscope", tr("Diagnostic Report…"), "", Command::Diagnostics)
            .separator()
            .item("refresh-cw", tr("Check for Updates…"), "", Command::CheckUpdates)
            .item("info", tr("About Ferret…"), "", Command::About)
    }

    pub fn ui_title_bar(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        // Another program says what the file is for.
        let asked = self.chooser.as_ref().map(|c| c.request.title.clone());
        let title = asked
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| self.tab().location.label());
        let mut bar = TitleBar::new("Ferret");
        bar.title = &title;
        bar.logo = "logo";
        bar.maximized = is_maximized(ui.ctx());
        let menus = [
            (tr("File"), self.file_menu()),
            (tr("Edit"), self.edit_menu()),
            (tr("View"), self.view_menu()),
            (tr("Go"), self.go_menu()),
            (tr("Help"), self.help_menu()),
        ];
        let mut open_marketplace = false;
        let mut open_settings = false;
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
                if IconButton::new("settings", tr("Settings (Ctrl+,)"))
                    .show(ui, icons)
                    .clicked()
                {
                    open_settings = true;
                }
                if IconButton::new("puzzle", tr("Plugin Marketplace"))
                    .show(ui, icons)
                    .clicked()
                {
                    open_marketplace = true;
                }
            },
        );
        if open_settings {
            commands.push(Command::Settings);
        }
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
        let (by, ended) = crate::states::divider(ui, &drag_resp, tr("Width of the sidebar"));
        if by != 0.0 {
            // From what is seen, which the window may have made narrower than asked.
            let window = ui.ctx().content_rect().width();
            let new_w = (panel_rect.width() + by).clamp(window * crate::shell::SIDEBAR_PART, window) as u16;
            self.settings.sidebar_width = new_w;
        }
        if drag_resp.double_clicked() {
            self.settings.sidebar_width = DEFAULT_SIDEBAR_WIDTH;
            self.save_settings();
        } else if ended {
            self.save_settings();
        }

        self.sidebar_hot = false;
        let location = self.tab().location.clone();
        let current = location.dir().map(Path::to_path_buf);
        let home = dirs::home_dir();
        let radius = crisol::style::get(ui.ctx()).control();
        crate::views::touch_scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false])).show(ui, |ui| {
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            self.section_tabs(ui, radius, &mut commands);
            if let Some(home) = &home {
                let row = place_row(ui, &mut self.icons, "house", tr("Home"), current.as_ref() == Some(home));
                self.dnd.register_rect(
                    ui,
                    row.rect,
                    DropAction::MoveInto(home.clone()),
                    PRIORITY_ITEM,
                    radius,
                    tr("Home"),
                );
                if row.clicked() {
                    commands.push(Command::Go(Location::Dir(home.clone())));
                }
            }
            if place_row(ui, &mut self.icons, "monitor", tr("My PC"), location == Location::MyPc).clicked() {
                commands.push(Command::Go(Location::MyPc));
            }
            if place_row(ui, &mut self.icons, "clock", tr("Recent"), location == Location::Recent).clicked() {
                commands.push(Command::Go(Location::Recent));
            }
            let starred_row = place_row(
                ui,
                &mut self.icons,
                "star",
                tr("Starred"),
                location == Location::Starred,
            );
            self.dnd.register_rect(
                ui,
                starred_row.rect,
                DropAction::Favorite,
                PRIORITY_ITEM,
                radius,
                tr("Starred"),
            );
            if starred_row.clicked() {
                commands.push(Command::Go(Location::Starred));
            }
            if let Some(trash) = ferret_core::trash::folder() {
                let row = place_row(
                    ui,
                    &mut self.icons,
                    "trash-2",
                    tr("Trash"),
                    current.as_ref() == Some(&trash),
                );
                self.dnd
                    .register_rect(ui, row.rect, DropAction::Trash, PRIORITY_ITEM, radius, tr("Trash"));
                if row.clicked() {
                    commands.push(Command::Go(Location::Dir(trash)));
                }
            } else {
                let trash_active = self.cleanup.open && self.cleanup.tab == crate::cleanup_ui::CleanupTab::Trash;
                let row = place_row(ui, &mut self.icons, "trash-2", tr("Recycle Bin"), trash_active);
                self.dnd.register_rect(
                    ui,
                    row.rect,
                    DropAction::Trash,
                    PRIORITY_ITEM,
                    radius,
                    tr("Recycle Bin"),
                );
                if row.clicked() {
                    commands.push(Command::Cleanup(crate::cleanup_ui::CleanupTab::Trash));
                }
            }
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);
            for id in self.settings.sections() {
                match id {
                    "pinned" => self.section_pinned(ui, current.as_ref(), radius, &mut commands),
                    "starred" => self.section_starred(ui, current.as_ref(), radius, &mut commands),
                    "frequent" => self.section_frequent(ui, &mut commands),
                    "collections" => self.section_collections(ui, &mut commands),
                    "servers" => self.section_servers(ui, &mut commands),
                    "tree" => self.section_tree(ui, current.as_ref(), radius, &mut commands),
                    "widgets" => self.section_widgets(ui, &mut commands),
                    _ => self.section_devices(ui, current.as_ref(), radius, &mut commands),
                }
            }
        });
        if ui.rect_contains_pointer(panel_rect) && ui.input(|i| i.pointer.secondary_clicked()) && !self.sidebar_hot {
            egui::Popup::open_id(ui.ctx(), ui.scope_id().with("sidebar-popup"));
        }
        let menu = self.sidebar_menu();
        egui::Popup::new(
            ui.scope_id().with("sidebar-popup"),
            ui.ctx().clone(),
            egui::PopupAnchor::PointerFixed,
            ui.layer_id(),
        )
        .kind(egui::PopupKind::Menu)
        .open_memory(None)
        .show(|ui| commands.extend(menu.show(ui, &mut self.icons)));
        commands
    }

    /// The title of a section: a click folds it, its menu moves it.
    pub(crate) fn section_title(
        &mut self,
        ui: &mut egui::Ui,
        id: &'static str,
        title: &str,
        commands: &mut Vec<Command>,
    ) -> (egui::Response, bool) {
        let t = theme::current(ui.ctx());
        let open = !self.settings.collapsed_sections.contains(id);
        ui.add_space(6.0);
        let height = (crate::fonts::size(ui.ctx(), 11.5) * 1.8).round();
        let (rect, row) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
        let color = if row.hovered() { t.text } else { t.text_muted };
        let galley = crate::fonts::one_line(
            ui,
            title,
            crate::fonts::proportional(ui.ctx(), 11.5),
            color,
            rect.width() - 36.0,
        );
        ui.painter().galley(
            egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
        let chevron = if open { "chevron-down" } else { "chevron-right" };
        if !open || row.hovered() {
            self.icons.paint(
                ui,
                chevron,
                egui::pos2(rect.right() - 14.0, rect.center().y),
                13.0,
                color,
            );
        }
        row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
        if row.clicked() {
            commands.push(Command::ToggleSection(id));
        }
        self.sidebar_hot |= row.hovered();
        let order = self.settings.sections();
        let menu = Menu::new()
            .item(
                chevron,
                if open { tr("Fold") } else { tr("Unfold") },
                "",
                Command::ToggleSection(id),
            )
            .item("arrow-up", tr("Move Up"), "", Command::MoveSection { id, delta: -1 })
            .enabled(order.first() != Some(&id))
            .item("arrow-down", tr("Move Down"), "", Command::MoveSection { id, delta: 1 })
            .enabled(order.last() != Some(&id));
        let icons = &mut self.icons;
        row.context_menu(|ui| commands.extend(menu.show(ui, icons)));
        (row, open)
    }

    fn section_pinned(
        &mut self,
        ui: &mut egui::Ui,
        current: Option<&PathBuf>,
        radius: egui::CornerRadius,
        commands: &mut Vec<Command>,
    ) {
        let dragging_folder = self.dnd.is_dragging_folder();
        let (_, open) = self.section_title(ui, "pinned", tr("PLACES"), commands);
        if !open {
            return;
        }
        let places = self.user_places.clone();
        let default_paths: Vec<PathBuf> = places.iter().map(|p| p.path.clone()).collect();
        let ordered_places = self.settings.ordered_place_paths(&default_paths);
        let places_count = ordered_places.len();
        for (idx, path) in ordered_places.iter().enumerate() {
            let builtin = places.iter().find(|pl| &pl.path == path);
            let (icon, name, is_pinned) = match builtin {
                Some(pl) => (pl.icon, pl.label.clone(), false),
                None => {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| path.display().to_string());
                    ("pin", name, true)
                }
            };
            let (icon, tint) = self.place_look(path, icon);
            ui.data_mut(|d| d.insert_temp(place_tint(), tint));
            let mut row = place_row_with_sense(
                ui,
                &mut self.icons,
                &icon,
                &name,
                current == Some(path),
                Sense::click_and_drag(),
            );
            ui.data_mut(|d| d.remove::<Option<egui::Color32>>(place_tint()));
            self.sidebar_hot |= row.hovered();
            if is_pinned {
                row = row.on_hover_text(path.to_string_lossy());
            }
            if row.drag_started_by(egui::PointerButton::Primary) {
                self.dnd.start_reorder_pinned(ui.ctx(), path.clone());
            }
            self.dnd.register_rect(
                ui,
                row.rect,
                DropAction::MoveInto(path.clone()),
                PRIORITY_ITEM,
                radius,
                &name,
            );
            let mid_y = row.rect.center().y;
            let top_half = egui::Rect::from_min_max(row.rect.min, egui::pos2(row.rect.max.x, mid_y));
            let bot_half = egui::Rect::from_min_max(egui::pos2(row.rect.min.x, mid_y), row.rect.max);
            self.dnd.register_target(DropTarget::insertion_line(
                top_half,
                row.rect.top(),
                DropAction::ReorderPinned {
                    target: path.clone(),
                    after: false,
                },
                PRIORITY_ITEM,
                &name,
            ));
            self.dnd.register_target(DropTarget::insertion_line(
                bot_half,
                row.rect.bottom(),
                DropAction::ReorderPinned {
                    target: path.clone(),
                    after: true,
                },
                PRIORITY_ITEM,
                &name,
            ));
            if row.clicked() {
                commands.push(Command::Go(Location::Dir(path.clone())));
            }
            let icons = &mut self.icons;
            row.context_menu(|ui| {
                let mut menu = Menu::new()
                    .item("folder-open", tr("Open"), "", Command::Go(Location::Dir(path.clone())))
                    .item(
                        "square-plus",
                        tr("Open in New Tab"),
                        "",
                        Command::OpenInNewTab(path.clone()),
                    )
                    .item(
                        "terminal",
                        tr("Open in Terminal"),
                        "",
                        Command::OpenInTerminal(Some(path.clone())),
                    )
                    .separator()
                    .item(
                        "arrow-up",
                        tr("Move Up"),
                        "",
                        Command::MovePinnedPlace {
                            path: path.clone(),
                            delta: -1,
                        },
                    )
                    .enabled(idx > 0)
                    .item(
                        "arrow-down",
                        tr("Move Down"),
                        "",
                        Command::MovePinnedPlace {
                            path: path.clone(),
                            delta: 1,
                        },
                    )
                    .enabled(idx + 1 < places_count);
                menu = menu
                    .separator()
                    .item("palette", tr("Icon and Color…"), "", Command::PlaceIcon(path.clone()));
                if is_pinned {
                    menu = menu.item(
                        "pin-off",
                        tr("Unpin from Sidebar"),
                        "",
                        Command::TogglePinnedPlace(path.clone()),
                    );
                }
                commands.extend(menu.show(ui, icons));
            });
        }
        let here = self.tab().location.server().map(|(base, _)| base.to_owned());
        for place in self.plugin_places() {
            let on = here.as_ref() == Some(&place.base);
            let row = place_row(ui, &mut self.icons, place.icon, &place.title, on);
            self.sidebar_hot |= row.hovered();
            if row.on_hover_text(&place.plugin).clicked() {
                let pending = crate::plugin_v3::Pending {
                    plugin: place.id,
                    place: Some(place.base),
                    ..Default::default()
                };
                commands.push(Command::RunPluginOn(Box::new(pending)));
            }
        }
        if dragging_folder {
            let slot_rect = sidebar_drop_slot(ui, &mut self.icons, "pin", tr("Drop folder to pin"));
            self.dnd.register_rect(
                ui,
                slot_rect,
                DropAction::PinPlace,
                PRIORITY_HEADER,
                radius,
                tr("Pin to Sidebar"),
            );
        }
    }

    fn section_starred(
        &mut self,
        ui: &mut egui::Ui,
        current: Option<&PathBuf>,
        radius: egui::CornerRadius,
        commands: &mut Vec<Command>,
    ) {
        let dragging_folder = self.dnd.is_dragging_folder();
        let favorites: Vec<PathBuf> = self.settings.favorites.clone();
        let places = self.user_places.clone();
        let folders: Vec<&PathBuf> = favorites
            .iter()
            .filter(|p| !places.iter().any(|pl| &pl.path == *p))
            .collect();
        if !folders.is_empty() && self.settings.sidebar_sections.starred {
            let (header_resp, open) = self.section_title(ui, "starred", tr("STARRED"), commands);
            self.dnd.register_rect(
                ui,
                header_resp.rect,
                DropAction::Favorite,
                PRIORITY_HEADER,
                radius,
                tr("Starred"),
            );
            let fav_count = folders.len();
            for (idx, path) in folders.into_iter().enumerate().filter(|_| open) {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let (icon, tint) = self.place_look(path, "folder");
                ui.data_mut(|d| d.insert_temp(place_tint(), tint));
                let row = place_row_with_sense(
                    ui,
                    &mut self.icons,
                    &icon,
                    &name,
                    current == Some(path),
                    Sense::click_and_drag(),
                );
                ui.data_mut(|d| d.remove::<Option<egui::Color32>>(place_tint()));
                self.sidebar_hot |= row.hovered();
                let row = row.on_hover_text(path.to_string_lossy());
                if row.drag_started_by(egui::PointerButton::Primary) {
                    self.dnd.start_reorder_favorite(ui.ctx(), path.clone());
                }
                self.dnd.register_rect(
                    ui,
                    row.rect,
                    DropAction::MoveInto(path.clone()),
                    PRIORITY_ITEM,
                    radius,
                    &name,
                );
                let mid_y = row.rect.center().y;
                let top_half = egui::Rect::from_min_max(row.rect.min, egui::pos2(row.rect.max.x, mid_y));
                let bot_half = egui::Rect::from_min_max(egui::pos2(row.rect.min.x, mid_y), row.rect.max);
                self.dnd.register_target(DropTarget::insertion_line(
                    top_half,
                    row.rect.top(),
                    DropAction::ReorderFavorite {
                        target: path.clone(),
                        after: false,
                    },
                    PRIORITY_ITEM,
                    &name,
                ));
                self.dnd.register_target(DropTarget::insertion_line(
                    bot_half,
                    row.rect.bottom(),
                    DropAction::ReorderFavorite {
                        target: path.clone(),
                        after: true,
                    },
                    PRIORITY_ITEM,
                    &name,
                ));
                if row.clicked() {
                    commands.push(Command::Go(Location::Dir(path.clone())));
                }
                let pinned = self.settings.is_pinned_place(path);
                let icons = &mut self.icons;
                row.context_menu(|ui| {
                    let menu = Menu::new()
                        .item("folder-open", tr("Open"), "", Command::Go(Location::Dir(path.clone())))
                        .item(
                            "square-plus",
                            tr("Open in New Tab"),
                            "",
                            Command::OpenInNewTab(path.clone()),
                        )
                        .item(
                            "terminal",
                            tr("Open in Terminal"),
                            "",
                            Command::OpenInTerminal(Some(path.clone())),
                        )
                        .separator()
                        .item(
                            "arrow-up",
                            tr("Move Up"),
                            "",
                            Command::MoveFavorite {
                                path: path.clone(),
                                delta: -1,
                            },
                        )
                        .enabled(idx > 0)
                        .item(
                            "arrow-down",
                            tr("Move Down"),
                            "",
                            Command::MoveFavorite {
                                path: path.clone(),
                                delta: 1,
                            },
                        )
                        .enabled(idx + 1 < fav_count)
                        .separator()
                        .item("palette", tr("Icon and Color…"), "", Command::PlaceIcon(path.clone()))
                        .item(
                            if pinned { "pin-off" } else { "pin" },
                            if pinned {
                                tr("Unpin from Sidebar")
                            } else {
                                tr("Pin to Sidebar")
                            },
                            "",
                            Command::TogglePinnedPlace(path.clone()),
                        )
                        .item(
                            "star-off",
                            tr("Remove from Starred"),
                            "",
                            Command::ToggleFavorite(path.clone()),
                        );
                    commands.extend(menu.show(ui, icons));
                });
            }
            if dragging_folder {
                let slot_rect = sidebar_drop_slot(ui, &mut self.icons, "star", tr("Drop folder to star"));
                self.dnd.register_rect(
                    ui,
                    slot_rect,
                    DropAction::Favorite,
                    PRIORITY_HEADER,
                    radius,
                    tr("Starred"),
                );
            }
        }
    }

    fn section_frequent(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        if !self.settings.sidebar_sections.frequent {
            return;
        }
        let folders = self.frequent_folders(5);
        if folders.is_empty() {
            return;
        }
        let (_, open) = self.section_title(ui, "frequent", tr("FREQUENT"), commands);
        for path in folders.into_iter().filter(|_| open) {
            let row = place_row(ui, &mut self.icons, "history", &folder_name(&path), false)
                .on_hover_text(path.to_string_lossy());
            self.sidebar_hot |= row.hovered();
            if row.clicked() {
                commands.push(Command::Go(Location::Dir(path.clone())));
            }
            let icons = &mut self.icons;
            row.context_menu(|ui| {
                let menu = Menu::new()
                    .item(
                        "square-plus",
                        tr("Open in New Tab"),
                        "",
                        Command::OpenInNewTab(path.clone()),
                    )
                    .item(
                        "pin",
                        tr("Pin to Sidebar"),
                        "",
                        Command::TogglePinnedPlace(path.clone()),
                    )
                    .separator()
                    .item(
                        "eraser",
                        tr("Clear Recent Files and Frequent Folders"),
                        "",
                        Command::ClearHistory,
                    );
                commands.extend(menu.show(ui, icons));
            });
        }
    }

    /// Plugin widgets that asked for a place here.
    fn section_widgets(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let widgets: Vec<_> = self
            .enabled_plugins()
            .filter(|p| self.may_preview(p))
            .flat_map(|p| {
                p.manifest
                    .widgets
                    .iter()
                    .map(move |w| (p.manifest.id.clone(), w.clone()))
            })
            .filter(|(_, w)| w.place == ferret_plugins::Place::Sidebar)
            .collect();
        if widgets.is_empty() {
            return;
        }
        self.refresh_widgets(false);
        let (_, open) = self.section_title(ui, "widgets", tr("WIDGETS"), commands);
        let t = theme::current(ui.ctx());
        for (plugin, widget) in widgets.into_iter().filter(|_| open) {
            let icon = widget.icon.as_deref().unwrap_or("puzzle");
            let row = place_row(ui, &mut self.icons, icon, &widget.title, false);
            self.sidebar_hot |= row.hovered();
            let (text, color) = match self.widgets.results.get(&(plugin, widget.id)) {
                None => continue,
                Some(Ok(r)) => (
                    r.message.clone().or_else(|| r.text.clone()).unwrap_or_default(),
                    t.text_muted,
                ),
                Some(Err(e)) => (e.clone(), t.danger),
            };
            ui.horizontal(|ui| {
                ui.add_space(30.0);
                ui.add(egui::Label::new(egui::RichText::new(&text).color(color).small()).truncate())
                    .on_hover_text(&text);
            });
        }
    }

    fn section_collections(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        if !self.settings.collections.is_empty() {
            let (_, open) = self.section_title(ui, "collections", tr("SMART COLLECTIONS"), commands);
            ui.add_space(2.0);
            let collections = self.settings.collections.clone();
            for (i, c) in collections.iter().enumerate().filter(|_| open) {
                let row = place_row(ui, &mut self.icons, "search", &c.name, false).on_hover_text(&c.query);
                self.sidebar_hot |= row.hovered();
                if row.clicked() {
                    commands.push(Command::RunCollection(i));
                }
                let icons = &mut self.icons;
                row.context_menu(|ui| {
                    let menu = Menu::new()
                        .item("search", tr("Run"), "", Command::RunCollection(i))
                        .item("trash-2", tr("Remove Collection"), "", Command::RemoveCollection(i));
                    commands.extend(menu.show(ui, icons));
                });
            }
        }
    }

    /// The saved servers. They stay here connected or not, and open with one click.
    fn section_servers(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        if self.settings.remote_profiles.is_empty() || !self.settings.sidebar_sections.servers {
            return;
        }
        self.refresh_mounts(false);
        let (_, open) = self.section_title(ui, "servers", tr("SERVERS"), commands);
        let t = theme::current(ui.ctx());
        let profiles = self.settings.remote_profiles.clone();
        for (i, p) in profiles.iter().enumerate().filter(|_| open) {
            let title = p.title();
            let place = self.place_of_server(p);
            let here = place.as_ref().is_some_and(|place| self.is_in_server(place));
            let busy = self.remote.connecting.as_deref() == Some(title.as_str());
            let absent = self.remote.absent.contains(&p.uri());
            let row = place_row(ui, &mut self.icons, p.protocol.icon(), &title, here);
            self.sidebar_hot |= row.hovered();
            let mark = egui::pos2(row.rect.right() - 14.0, row.rect.center().y);
            let state = if busy {
                let size = Vec2::splat(12.0);
                egui::Spinner::new().paint_at(ui, egui::Rect::from_center_size(mark, size));
                tr("Connecting…")
            } else if place.is_some() {
                ui.painter().circle_filled(mark, 3.5, t.success);
                tr("Connected")
            } else if absent {
                self.icons.paint(ui, "cloud-off", mark, 14.0, t.warning);
                tr("It did not answer the last time")
            } else {
                tr("Not connected: it connects when it is opened")
            };
            row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{title}, {state}")));
            let row = row.on_hover_text(format!("{}\n{state}", p.uri()));
            if row.clicked() {
                commands.push(Command::ConnectProfile(i));
            }
            let base = place.as_ref().map(|_| self.address_of_server(p));
            let icons = &mut self.icons;
            row.context_menu(|ui| {
                let menu = Menu::new()
                    .item("folder-open", tr("Open"), "", Command::ConnectProfile(i))
                    .item("pencil", tr("Edit…"), "", Command::ConnectServer(Some(i)))
                    .separator();
                let menu = match base {
                    Some(base) => menu.item("unplug", tr("Disconnect"), "", Command::DisconnectServer(base)),
                    None => menu,
                };
                let menu = menu.item("trash-2", tr("Remove"), "", Command::RemoveProfile(i));
                commands.extend(menu.show(ui, icons));
            });
        }
    }

    fn section_devices(
        &mut self,
        ui: &mut egui::Ui,
        current: Option<&PathBuf>,
        radius: egui::CornerRadius,
        commands: &mut Vec<Command>,
    ) {
        let some = !self.volumes.is_empty() || !self.phones.list.is_empty();
        if some && self.settings.sidebar_sections.devices {
            let (_, open) = self.section_title(ui, "devices", tr("DEVICES"), commands);
            ui.add_space(2.0);
            for phone in self.phones.list.clone().iter().filter(|_| open) {
                let row = place_row(ui, &mut self.icons, "smartphone", &phone.name, false);
                let row = row.on_hover_text(tr("Show the files of the phone (KDE Connect)"));
                self.sidebar_hot |= row.hovered();
                if row.clicked() {
                    commands.push(Command::OpenPhone(phone.id.clone()));
                }
            }
            let volumes = self.volumes.clone();
            for v in volumes.iter().filter(|_| open) {
                let resp = self.volume_card(ui, v, current.map(PathBuf::as_path), commands);
                self.sidebar_hot |= resp.hovered();
                // Nothing can be dropped on a device that is not mounted yet.
                if !v.unmounted {
                    self.dnd.register_rect(
                        ui,
                        resp.rect,
                        DropAction::MoveInto(v.mount.clone()),
                        PRIORITY_ITEM,
                        radius,
                        &v.label,
                    );
                }
                if resp.clicked() {
                    commands.push(Command::Go(Location::Dir(v.mount.clone())));
                }
                let icons = &mut self.icons;
                resp.context_menu(|ui| {
                    let menu = Menu::new()
                        .item(
                            "folder-open",
                            tr("Open"),
                            "",
                            Command::Go(Location::Dir(v.mount.clone())),
                        )
                        .item_if(
                            !v.unmounted,
                            "square-plus",
                            tr("Open in New Tab"),
                            "",
                            Command::OpenInNewTab(v.mount.clone()),
                        )
                        .item_if(
                            !v.unmounted,
                            "terminal",
                            tr("Open in Terminal"),
                            "",
                            Command::OpenInTerminal(Some(v.mount.clone())),
                        )
                        .item_if(
                            v.kind == ferret_core::places::DriveKind::Usb,
                            "eject",
                            tr("Eject"),
                            "",
                            Command::Eject(v.mount.clone()),
                        )
                        .item_if(
                            ferret_core::drive_tools::offered(v),
                            "pencil",
                            tr("Rename Drive…"),
                            "",
                            Command::DriveTool(crate::drive_ui::Task::Rename, v.mount.clone()),
                        )
                        .item_if(
                            ferret_core::drive_tools::offered(v),
                            "eraser",
                            tr("Format…"),
                            "",
                            Command::DriveTool(crate::drive_ui::Task::Format, v.mount.clone()),
                        )
                        .separator()
                        .item(
                            "chart-pie",
                            tr("Analyze Disk Usage"),
                            "",
                            Command::AnalyzeUsage(Some(v.mount.clone())),
                        );
                    commands.extend(menu.show(ui, icons));
                });
                // As far from each other as from the edges.
                ui.add_space(CARD_GAP - ui.spacing().item_spacing.y);
            }
        }
    }

    fn volume_card(
        &mut self,
        ui: &mut egui::Ui,
        v: &ferret_core::places::Volume,
        current: Option<&Path>,
        commands: &mut Vec<Command>,
    ) -> egui::Response {
        let t = theme::current(ui.ctx());
        let dark = self.is_dark();
        let selected = current == Some(v.mount.as_path());
        let w = ui.available_width();
        let (space, response) = ui.allocate_exact_size(Vec2::new(w, 56.0), Sense::click());
        // Clear of the edges of the sidebar.
        let rect = space.shrink2(Vec2::new(CARD_GAP, 0.0));
        let radius = crisol::style::get(ui.ctx()).container();

        crate::mypc::paint_card_shadow(ui.painter(), rect, radius, dark);
        let bg = if selected {
            t.selection
        } else if response.hovered() {
            t.hover
        } else {
            t.surface_raised
        };
        let stroke = if selected {
            egui::Stroke::new(1.5, t.accent)
        } else {
            egui::Stroke::new(1.0, t.border)
        };
        ui.painter().rect(rect, radius, bg, stroke, egui::StrokeKind::Inside);

        let icon = match v.kind {
            ferret_core::places::DriveKind::Usb => "usb",
            ferret_core::places::DriveKind::Network => "network",
            _ => "hard-drive",
        };
        let icon_color = if selected { t.accent } else { t.text_muted };
        self.icons.paint(
            ui,
            icon,
            egui::pos2(rect.left() + 16.0, rect.top() + 16.0),
            15.0,
            icon_color,
        );

        let used_frac = if v.total > 0 {
            (v.used() as f32 / v.total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let pct = format!("{:.0}%", (used_frac * 100.0).round());
        let pct_g = ui
            .painter()
            .layout_no_wrap(pct, crate::fonts::proportional(ui.ctx(), 10.5), t.text_muted);
        let ejectable = matches!(
            v.kind,
            ferret_core::places::DriveKind::Usb | ferret_core::places::DriveKind::Network
        ) || v.is_removable;
        let eject_room = if ejectable { 22.0 } else { 0.0 };
        let title_w = (rect.width() - 36.0 - pct_g.size().x - 10.0 - eject_room).max(20.0);
        let title_g = crate::fonts::one_line(
            ui,
            &v.label,
            crate::fonts::proportional(ui.ctx(), 12.5),
            t.text,
            title_w,
        );
        ui.painter()
            .galley(egui::pos2(rect.left() + 30.0, rect.top() + 8.0), title_g, t.text);
        ui.painter().galley(
            egui::pos2(rect.right() - pct_g.size().x - 8.0 - eject_room, rect.top() + 9.0),
            pct_g,
            t.text_muted,
        );

        let bar_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 10.0, rect.top() + 28.0),
            Vec2::new((rect.width() - 20.0).max(24.0), 8.0),
        );
        crate::mypc::paint_storage_bar(ui, bar_rect, used_frac, dark);

        let info_g = crate::fonts::one_line(
            ui,
            &if v.unmounted {
                trf!("{size} · not mounted, click to open", size = format::size(v.total))
            } else {
                trf!(
                    "{size} free of {size2}",
                    size = format::size(v.free),
                    size2 = format::size(v.total)
                )
            },
            crate::fonts::proportional(ui.ctx(), 10.5),
            t.text_muted,
            (rect.width() - 20.0).max(20.0),
        );
        ui.painter().galley(
            egui::pos2(rect.left() + 10.0, rect.bottom() - 16.0),
            info_g,
            t.text_muted,
        );

        if ejectable
            && eject_button(
                ui,
                &mut self.icons,
                egui::pos2(rect.right() - 17.0, rect.top() + 16.0),
                &v.mount,
            )
        {
            commands.push(Command::Eject(v.mount.clone()));
        }

        response.on_hover_text(format!("{} ({})", v.mount.display(), v.fs_type))
    }

    pub fn ui_tab_strip(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let tabs = self.shown_tabs();
        let items: Vec<crate::tabbar::TabBarItem<'_>> = tabs.iter().map(|t| t.item()).collect();
        let room = (self.pane_count() < crate::panes::MOST).then_some(self.central_rect);
        let event = crate::tabbar::show(
            ui,
            &mut self.icons,
            &items,
            self.active,
            &crate::tabbar::Around {
                panes: if self.other.is_some() { &self.pane_rects } else { &[] },
                room,
            },
            40.0,
            |ui, icons| {
                if IconButton::new("plus", tr("New tab (Ctrl+T)"))
                    .show(ui, icons)
                    .clicked()
                {
                    commands.push(Command::NewTab);
                }
            },
        );
        commands.extend(event.map(crate::vertical_tabs::command_of));
        if self.dnd.is_active() {
            let bar = ui.max_rect();
            let strip_right = (bar.right() - 40.0).max(bar.left() + 80.0);
            let font = egui::FontId::proportional(12.5);
            let now = ui.input(|i| i.time);
            let radius = crisol::style::get(ui.ctx()).control();
            let mut x = bar.left() + 6.0;
            for (i, tab) in tabs.iter().enumerate() {
                let label = tab.item().label;
                let text_width = ui
                    .painter()
                    .layout_no_wrap(label.to_owned(), font.clone(), egui::Color32::WHITE)
                    .rect
                    .width();
                let w = (text_width + 58.0).clamp(96.0, 240.0);
                let tab_rect = egui::Rect::from_min_max(
                    egui::pos2(x, bar.top()),
                    egui::pos2((x + w).min(strip_right), bar.bottom()),
                );
                x += w + 2.0;
                if tab_rect.width() <= 4.0 {
                    break;
                }
                if i != self.active
                    && let Some(dir) = tab.dir.clone()
                {
                    self.dnd
                        .register_rect(ui, tab_rect, DropAction::MoveInto(dir), PRIORITY_HEADER, radius, label);
                    if self.dnd.check_tab_spring_load(i, tab_rect, now) {
                        commands.push(Command::SelectTab(i));
                    }
                }
            }
        }
        commands
    }

    pub fn ui_status_bar(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let st = self.settings.status_bar;
        let tab = self.tab();
        let mut left = Vec::new();
        if tab.location == Location::MyPc {
            if st.item_count {
                left.push(StatusItem::new(trf!("{n} devices", n = self.volumes.len())));
            }
            if st.free_space
                && let Some(mount) = &self.selected_device
                && let Some(vol) = self.volumes.iter().find(|v| &v.mount == mount)
            {
                left.push(StatusItem::new(trf!(
                    "{what} · {size} free of {size2}",
                    what = vol.label,
                    size = format::size(vol.free),
                    size2 = format::size(vol.total)
                )));
            }
        } else if let Some(search) = &tab.search {
            if search.similar {
                left.push(StatusItem::new(tr("Nothing has that name: these are like it")));
            }
            left.push(StatusItem::new(trf!(
                "{x} found{x2}",
                x = format::items(search.results.len() as u64),
                x2 = if search.done {
                    String::new()
                } else {
                    trf!(" · searching ({visited} folders)", visited = search.visited)
                }
            )));
        } else if st.item_count {
            left.push(StatusItem::new(format::items(tab.visible.len() as u64)));
        }
        if tab.location.dir().is_some_and(|d| self.settings.has_profile(d)) {
            left.push(StatusItem::new(tr("Own view")));
        }
        let selected = tab.selected_entries();
        if st.selection && !selected.is_empty() {
            let bytes: u64 = selected.iter().map(|e| e.size).sum();
            left.push(StatusItem::new(trf!(
                "{n} selected · {size}",
                n = selected.len(),
                size = format::size(bytes)
            )));
        }
        if st.clipboard
            && let Some(clip) = &self.clipboard
        {
            left.push(StatusItem::new(trf!(
                "{x} {x2} on clipboard",
                x = format::items(clip.paths.len() as u64),
                x2 = if clip.cut { tr("cut") } else { tr("copied") }
            )));
        }
        let running = self.copies.iter().filter(|c| !c.finished()).count();
        let mut right = Vec::new();
        if st.hints {
            let hints = tr("Space Preview · F5 Copy · Ctrl+K Commands · Ctrl+, Settings");
            // What is going on goes first: they are only there when they fit.
            let font = egui::TextStyle::Body.resolve(ui.style());
            let wide = |text: &str| {
                let galley = ui
                    .painter()
                    .layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::WHITE);
                galley.size().x + 16.0
            };
            let taken: f32 = left.iter().map(|i| wide(&i.text)).sum();
            if taken + wide(hints) < ui.available_width() {
                right.push(StatusItem::new(hints));
            }
        }
        if st.transfers && running > 0 {
            let p = self
                .copies
                .iter()
                .filter(|c| !c.finished())
                .map(|c| c.fraction())
                .sum::<f32>()
                / running as f32;
            right.insert(
                0,
                StatusItem::new(trf!(
                    "{running} transfer(s) · {x}%",
                    running = running,
                    x = format!("{:.0}", p * 100.0)
                )),
            );
        }
        let area = ui.max_rect();
        let menu = self.status_menu();
        ui.interact(area, ui.scope_id().with("ferret-status-menu"), Sense::CLICK)
            .context_menu(|ui| commands.extend(menu.show(ui, &mut self.icons)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            commands.extend(self.ui_listener_pills(ui));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                StatusBar::new().left_items(left).right_items(right).show(ui);
            });
        });
        // Clicking the transfers item brings hidden copy windows back.
        if running > 0 && ui.rect_contains_pointer(ui.max_rect()) && ui.input(|i| i.pointer.primary_clicked()) {
            for c in &mut self.copies {
                c.hidden = false;
            }
        }
        commands
    }
}
