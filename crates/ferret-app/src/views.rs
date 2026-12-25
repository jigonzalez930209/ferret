//! The central area: toolbar (history, breadcrumbs, filter, view switch) and the
//! list, grid and column views. Painting reads only the listing already in memory.
use ferret_core::i18n::tr;
use ferret_core::image_ops::ImageOp;
use ferret_core::trf;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, TextureHandle, Vec2, pos2, vec2};
use crisol::{Icons, theme};
use ferret_core::entry::{Entry, SortDir, SortKey};
use ferret_core::format;
use ferret_core::settings::ViewMode;

use crate::app::App;
use crate::commands::Command;
use crate::dnd::{DropAction, PRIORITY_BACKGROUND, PRIORITY_HEADER, PRIORITY_ITEM};
use crate::menu::Menu;
use crate::tab::Location;

const LIST_ROW: f32 = 28.0;
const TILE: Vec2 = Vec2::new(112.0, 118.0);

/// The place of a file. It is known by its path, and not by its position: what is open on
/// it, as its menu, stays with it when others come or go.
fn file_area(ui: &mut egui::Ui, size: Vec2, path: &Path) -> (Rect, egui::Response) {
    let (_, rect) = ui.allocate_space(size);
    let id = ui.scope_id().with(("file", path));
    (rect, ui.interact(rect, id, Sense::click_and_drag()))
}

/// Height of a list row: 28 points, taller when the text is larger.
fn list_row(ctx: &egui::Context) -> f32 {
    // The density scales the row, including the floor that keeps large text readable.
    (LIST_ROW.max(crate::fonts::size(ctx, 13.0) * 2.15) * crate::chrome::density_factor(ctx)).round()
}

/// Size of a grid tile: grows with larger text so two lines of name still fit.
fn tile(ctx: &egui::Context) -> Vec2 {
    let scale = crisol::style::get(ctx).text_scale().max(1.0);
    if gallery(ctx) {
        let side = (GALLERY_TILE * scale).round();
        return vec2(side, side + (40.0 * scale).round());
    }
    let density = crate::chrome::density_factor(ctx);
    vec2(
        (TILE.x * scale).round(),
        (TILE.y * scale * (0.5 + 0.5 * density)).round(),
    )
}
/// Gallery tiles: a large square picture over the name.
const GALLERY_TILE: f32 = 220.0;

fn gallery_id() -> egui::Id {
    egui::Id::unique("ferret-gallery")
}

fn gallery(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(gallery_id())).unwrap_or(false)
}
/// Height of the path bar.
fn crumb_height(ctx: &egui::Context) -> f32 {
    (28.0 * (0.5 + 0.5 * crate::chrome::density_factor(ctx))).round()
}

const COLUMN_WIDTH: f32 = 230.0;
/// Space between a cell's text and the column lines.
const CELL_PAD: f32 = 8.0;
/// Width of the moving dots shown while a size is measured.
pub const LOADING_DOTS_WIDTH: f32 = 18.0;
/// The star toggle at the end of a list row.
const STAR_WIDTH: f32 = 28.0;
/// The name column never gets narrower than this.
const MIN_NAME: f32 = 120.0;

/// Where the list's columns are: Name grows with the window, Size and Modified have
/// the widths the user set (shrunk proportionally when the window is too narrow).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListColumns {
    pub left: f32,
    pub name_end: f32,
    pub size_end: f32,
    pub date_end: f32,
}

impl ListColumns {
    pub fn fit(left: f32, width: f32, [size, modified]: [f32; 2]) -> Self {
        // Leave the star and the scroll bar their room.
        let room = (width - STAR_WIDTH - 12.0).max(0.0);
        let fixed = size + modified;
        let (size, modified) = if room - fixed >= MIN_NAME {
            (size, modified)
        } else {
            let k = ((room - MIN_NAME) / fixed).clamp(0.0, 1.0);
            let min = ferret_core::settings::MIN_COLUMN.min(room / 4.0);
            ((size * k).max(min), (modified * k).max(min))
        };
        let date_end = left + room;
        let size_end = date_end - modified;
        let name_end = size_end - size;
        Self {
            left,
            name_end,
            size_end,
            date_end,
        }
    }

    /// The name cell (after the icon) of a row or header `rect`.
    pub fn name(&self, rect: Rect) -> Rect {
        Rect::from_x_y_ranges(
            rect.left() + 32.0..=(self.name_end).max(rect.left() + 33.0),
            rect.y_range(),
        )
    }

    pub fn size(&self, rect: Rect) -> Rect {
        Rect::from_x_y_ranges(self.name_end..=self.size_end, rect.y_range())
    }

    pub fn modified(&self, rect: Rect) -> Rect {
        Rect::from_x_y_ranges(self.size_end..=self.date_end, rect.y_range())
    }
}

/// Three dots that pulse one after the other, centred on `center`: something is
/// being worked out. The caller keeps the window repainting while it shows them.
pub fn loading_dots(ui: &egui::Ui, center: egui::Pos2, color: Color32) {
    let time = ui.input(|i| i.time) as f32;
    for k in 0..3 {
        let phase = (time * 5.0 - k as f32 * 0.9).sin() * 0.5 + 0.5;
        let alpha = 0.25 + 0.75 * phase;
        let pos = pos2(center.x + (k as f32 - 1.0) * 5.0, center.y + 3.0 - phase * 2.0);
        ui.painter().circle_filled(pos, 1.7, color.gamma_multiply(alpha));
    }
}

/// Tiles per row in the grid view, for keyboard navigation.
pub fn grid_columns(ctx: &egui::Context) -> usize {
    ctx.memory(|m| m.data.get_temp::<usize>(egui::Id::unique("ferret-grid-columns")))
        .unwrap_or(1)
}

/// The color icons of files and folders, or plain ones, as the settings say.
#[derive(Clone, Default)]
pub struct IconLook {
    pub plain: bool,
    pub filled: bool,
    /// Colors by extension for the plain ones.
    pub colors: std::collections::BTreeMap<String, String>,
}

fn icon_look_id() -> egui::Id {
    egui::Id::unique("ferret-icon-look")
}

pub fn set_icon_look(ctx: &egui::Context, look: IconLook) {
    ctx.data_mut(|d| d.insert_temp(icon_look_id(), std::sync::Arc::new(look)));
}

/// Whether files can be added to this archive.
fn can_add(path: &Path) -> bool {
    use ferret_core::archive::{Format, browse_as_folder, detect};
    let known = matches!(
        detect(path),
        Some(Format::Zip | Format::Tar | Format::TarGz | Format::TarXz)
    );
    // Not into a .docx or a .jar: those are zip files too, but documents to people.
    known && browse_as_folder(path)
}

/// Lucide, where the other icons come from, only draws with lines: these are the same
/// shapes filled in, with what they hold cut out.
pub(crate) fn register_filled(icons: &mut Icons) {
    const PAGE: &str = "M6 2h8l6 6v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z";
    let holes = [
        ("filled-file", ""),
        (
            "filled-image",
            "M7 19h10l-3.4-5-2.4 3-1.7-2zM9 9a1.6 1.6 0 1 0 0 3.2A1.6 1.6 0 0 0 9 9z",
        ),
        ("filled-play", "M9.5 10.5v7l6-3.5z"),
        ("filled-music", "M11 9.5v5.2a2 2 0 1 0 1.5 1.9V12l3 1v-1.8z"),
        (
            "filled-archive",
            "M9 4h2v2H9zM11 6h2v2h-2zM9 8h2v2H9zM11 10h2v2h-2zM9 13h4v5H9z",
        ),
        (
            "filled-code",
            "M10 10.5l-3.5 3.5 3.5 3.5 1-1L8.5 14l2.5-2.5zM14 10.5l-1 1 2.5 2.5-2.5 2.5 1 1 3.5-3.5z",
        ),
        ("filled-text", "M8 11h8v1.5H8zM8 14h8v1.5H8zM8 17h5v1.5H8z"),
    ];
    let svg = |path: &str| {
        let head = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">"#;
        format!(r##"{head}<path fill="#ffffff" fill-rule="evenodd" d="{path}"/></svg>"##).into_bytes()
    };
    for (name, hole) in holes {
        icons.register(name, svg(&format!("{PAGE}{hole}")));
    }
    let folder = "M4 3h5l2 3h9a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z";
    icons.register("filled-folder", svg(folder));
}

fn plain_icon(entry: &Entry, filled: bool) -> &'static str {
    if entry.is_dir() {
        return if filled { "filled-folder" } else { "folder" };
    }
    [
        ("image", "file-image", "filled-image"),
        ("video", "file-play", "filled-play"),
        ("audio", "file-music", "filled-music"),
        ("archive", "file-archive", "filled-archive"),
        ("code", "file-code", "filled-code"),
        ("document", "file-text", "filled-text"),
    ]
    .into_iter()
    .find(|(kind, ..)| ferret_core::query::kind_matches(kind, entry))
    .map_or(if filled { "filled-file" } else { "file" }, |(_, line, fill)| {
        if filled { fill } else { line }
    })
}

/// Sizes of file icons kept drawn at once.
const ICON_SIZES: usize = 8;

/// Every zoom draws the icons again at its own size, and nobody lets go of the old
/// ones: after a few sizes they are all dropped, and those in use drawn again. That
/// takes about a millisecond, less than keeping count of each one.
fn forget_old_sizes(icons: &mut Icons, ctx: &egui::Context, size: f32) {
    let pixels = (size * ctx.pixels_per_point()).round() as u32;
    let full = ctx.data_mut(|d| {
        let sizes = d.get_temp_mut_or_default::<std::collections::BTreeSet<u32>>(egui::Id::unique("ferret-icon-sizes"));
        let full = !sizes.contains(&pixels) && sizes.len() >= ICON_SIZES;
        if full {
            sizes.clear();
        }
        sizes.insert(pixels);
        full
    });
    if full {
        icons.material = crisol::MaterialIcons::new();
    }
}

/// The icon of an entry and the color to paint it with.
pub fn file_icon(
    icons: &mut Icons,
    ctx: &egui::Context,
    entry: &Entry,
    light: bool,
    size: f32,
) -> Option<(TextureHandle, Color32)> {
    let look = ctx.data(|d| d.get_temp::<std::sync::Arc<IconLook>>(icon_look_id()));
    if let Some(look) = look.filter(|l| l.plain) {
        let t = theme::current(ctx);
        let tint = look
            .colors
            .get(&entry.extension().to_lowercase())
            .and_then(|hex| ferret_core::theme_file::parse_hex(hex))
            .map_or(if entry.is_dir() { t.accent } else { t.text_muted }, |[r, g, b]| {
                Color32::from_rgb(r, g, b)
            });
        return Some((icons.texture_sized(ctx, plain_icon(entry, look.filled), size)?, tint));
    }
    forget_old_sizes(icons, ctx, size);
    let id = if entry.is_dir() {
        icons.material.folder_icon(&entry.name, false, false, light)
    } else {
        icons.material.file_icon(&entry.path, light)
    };
    Some((icons.material.texture_sized(ctx, &id, light, size)?, Color32::WHITE))
}

fn size_text(entry: &Entry) -> String {
    if entry.is_dir() {
        entry.items.map(format::items).unwrap_or_default()
    } else {
        format::size(entry.size)
    }
}

impl App {
    pub fn ui_central(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        if self.other.is_none() {
            return self.ui_focused_pane(ui);
        }
        let mut commands = Vec::new();
        let avail = ui.available_size();
        let gap = 5.0;
        let ratio = self.split_ratio.clamp(0.22, 0.78);
        let left_w = ((avail.x - gap) * ratio).clamp(220.0, (avail.x - gap - 220.0).max(220.0));
        let right_w = (avail.x - gap - left_w).max(220.0);
        let focused_right = self.focused_right;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui_with_layout(vec2(left_w, avail.y), Layout::top_down(Align::Min), |ui| {
                commands.extend(self.show_split_pane(ui, !focused_right, "pane-left"));
            });
            let (released, dragged) = {
                let (rect, response) = ui.allocate_exact_size(vec2(gap, avail.y), Sense::drag());
                let t = theme::current(ui.ctx());
                ui.painter().vline(
                    rect.center().x,
                    rect.y_range(),
                    egui::Stroke::new(
                        1.0,
                        if response.hovered() || response.dragged() {
                            t.accent
                        } else {
                            t.border
                        },
                    ),
                );
                let delta = response.drag_delta().x;
                (response.drag_stopped(), if response.dragged() { delta } else { 0.0 })
            };
            if dragged != 0.0 {
                self.split_ratio = (self.split_ratio + dragged / avail.x.max(1.0)).clamp(0.22, 0.78);
            }
            if released {
                self.sync_session_state();
                self.save_settings();
            }
            ui.allocate_ui_with_layout(vec2(right_w, avail.y), Layout::top_down(Align::Min), |ui| {
                commands.extend(self.show_split_pane(ui, focused_right, "pane-right"));
            });
        });
        commands
    }

    /// One side of the split. Both sides use the same list, grid and toolbar.
    /// Clicks on the side that does not have the keyboard are applied to that side
    /// before the panes are swapped back.
    fn show_split_pane(&mut self, ui: &mut egui::Ui, focused: bool, salt: &str) -> Vec<Command> {
        let mut commands = Vec::new();
        if !focused {
            self.other_rect = ui.available_rect_before_wrap();
        }
        ui.push_id(salt, |ui| {
            if let Some(focus) = self.pane_heading(ui, focused) {
                commands.push(focus);
            }
            if focused {
                commands.extend(self.pane_with_own_preview(ui));
                return;
            }
            // Any click inside the side without the keyboard gives it the keyboard, so
            // sidebar clicks and shortcuts that follow act on the pane the user is in.
            let pane_rect = ui.available_rect_before_wrap();
            let pressed_inside = ui.input(|i| {
                i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|p| pane_rect.contains(p))
            });
            if pressed_inside {
                commands.push(Command::FocusOtherPane);
            }
            self.swap_panes();
            self.drawing_other = true;
            let theirs = self.pane_with_own_preview(ui);
            let ctx = ui.ctx().clone();
            for command in theirs {
                self.handle(&ctx, command);
            }
            self.drawing_other = false;
            self.swap_panes();
            self.sync_session_state();
        });
        commands
    }

    /// Files, and this pane's preview on its own right edge. The other pane does not share it.
    fn pane_with_own_preview(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        if !self.settings.show_preview {
            return self.ui_focused_pane(ui);
        }
        let mut commands = Vec::new();
        let avail = ui.available_size();
        let preview_w = (avail.x * 0.38).clamp(150.0, 380.0);
        let list_w = (avail.x - preview_w - 4.0).max(140.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.allocate_ui_with_layout(vec2(list_w, avail.y), Layout::top_down(Align::Min), |ui| {
                commands.extend(self.ui_focused_pane(ui));
            });
            ui.allocate_ui_with_layout(vec2(preview_w, avail.y), Layout::top_down(Align::Min), |ui| {
                commands.extend(self.ui_preview(ui));
            });
        });
        commands
    }

    /// Folder name above a split pane. The active side gets a short accent mark, not a frame.
    fn pane_heading(&mut self, ui: &mut egui::Ui, focused: bool) -> Option<Command> {
        let t = theme::current(ui.ctx());
        let title = if focused {
            self.tab().location.label()
        } else {
            self.other
                .as_ref()
                .map(|side| side.tab().location.label())
                .unwrap_or_default()
        };
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
        if focused {
            ui.painter()
                .rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, t.accent);
        }
        ui.painter().text(
            pos2(rect.left() + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            crate::fonts::proportional(ui.ctx(), 12.5),
            if focused { t.text } else { t.text_muted },
        );
        (!focused && response.clicked()).then_some(Command::FocusOtherPane)
    }

    fn ui_focused_pane(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let density = crate::chrome::density_factor(ui.ctx());
        ui.add_space((3.0 * (density - 0.8)).max(0.0));
        self.toolbar(ui, &mut commands);
        self.filter_chips(ui);
        ui.add_space(4.0 * density);
        if self.tab().location == Location::MyPc {
            self.ui_mypc(ui, &mut commands);
            return commands;
        }
        let tab = self.tab();
        if let Some(error) = tab.error.clone() {
            self.folder_error(ui, &error, &mut commands);
            return commands;
        }
        if tab.loading.is_some() && tab.entries.is_empty() {
            if tab.so_far > 0 {
                let found = ferret_core::format::items(tab.so_far as u64);
                let color = theme::current(ui.ctx()).text_muted;
                ui.label(egui::RichText::new(trf!("Reading the folder: {found} so far…", found = found)).color(color));
            }
            crate::states::skeleton_rows(ui, list_row(ui.ctx()));
            return commands;
        }
        let view = tab.view;
        let empty = tab.visible.is_empty() && tab.loading.is_none() && tab.search.as_ref().is_none_or(|s| s.done);
        if empty {
            let (icon, msg, hint) = if tab.search.is_some() {
                (
                    "search-x",
                    tr("No matches"),
                    tr("Nothing below this folder matches. Try fewer words."),
                )
            } else if !tab.filter.is_empty() {
                (
                    "search-x",
                    tr("No matches"),
                    tr("Press Enter in the filter to search the folders below too."),
                )
            } else {
                match tab.location {
                    Location::Starred => (
                        "star",
                        tr("Nothing starred yet"),
                        tr("Click the star of a file, or drag it to Starred."),
                    ),
                    Location::Recent => ("clock", tr("Nothing recent"), tr("Files you open appear here.")),
                    _ => (
                        "folder-open",
                        tr("Folder is empty"),
                        tr("Drop files here, or right-click to create some."),
                    ),
                }
            };
            let response = ui.allocate_response(ui.available_size(), Sense::click());
            crate::app::suppress_pointing_hand(ui.ctx(), response.id);
            if let Some(action) = self.drop_here() {
                let label = self.tab().location.label();
                self.dnd.register_rect(
                    ui,
                    response.rect,
                    action,
                    PRIORITY_BACKGROUND,
                    egui::CornerRadius::ZERO,
                    label,
                );
            }
            crate::states::empty_state(ui, &mut self.icons, response.rect, icon, msg, hint);
            self.background_menu(&response, &mut commands);
            return commands;
        }
        let area = ui.available_rect_before_wrap();
        match view {
            ViewMode::List => self.list_view(ui, &mut commands),
            ViewMode::Grid => self.grid_view(ui, &mut commands),
            ViewMode::Columns => self.columns_view(ui, &mut commands),
            ViewMode::Map => self.map_view(ui, &mut commands),
        }
        if view != ViewMode::Map {
            self.selection_chip_ui(ui, area);
        }
        commands
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let (can_back, can_fwd) = (!self.tab().back.is_empty(), !self.tab().forward.is_empty());
        let can_up = self.tab().location.has_parent();
        let items = self.settings.toolbar_items();
        // In a narrow pane the path matters more than the view buttons (Ctrl+1…4 and the
        // View menu still change the view).
        let narrow = ui.available_width() < 600.0;
        let shown: Vec<&str> = items
            .iter()
            .filter(|i| i.2 && !(narrow && i.0 == "view_switcher"))
            .map(|i| i.0)
            .collect();
        let at = shown.iter().position(|id| *id == "path").unwrap_or(0);
        let (left, right) = shown.split_at(at);
        let bar = ui.available_rect_before_wrap();
        // Behind the buttons: what is not one of them opens the toolbar's own menu.
        let height = 28f32.max(ui.spacing().interact_size.y);
        let behind = ui.interact(
            Rect::from_min_size(bar.min, vec2(bar.width(), height)),
            ui.scope_id().with("ferret-toolbar-menu"),
            Sense::click(),
        );
        behind.context_menu(|ui| self.toolbar_menu(ui, commands));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = (4.0 * crate::chrome::density_factor(ui.ctx())).round();
            for id in left {
                self.toolbar_item(ui, id, false, (can_back, can_fwd, can_up), commands);
            }
            ui.add_space(4.0);
            // Right-hand controls first so the path takes the remaining width.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for id in right.iter().skip(1).rev() {
                    self.toolbar_item(ui, id, true, (can_back, can_fwd, can_up), commands);
                }
                ui.add_space(6.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.path_bar(ui, commands));
            });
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
                ];
                if rtl {
                    all.reverse();
                }
                for (mode, icon, tip) in all {
                    button(self, ui, icon, tip, !my_pc, view == mode, Command::SetView(mode));
                }
            }
            "filter" => {
                ui.add_space(6.0);
                self.filter_field(ui, in_folder);
            }
            "new" => {
                let enabled = in_folder || self.tab().location.server().is_some();
                let style = crisol::style::get(ui.ctx());
                let t = theme::current(ui.ctx());
                let text = ui
                    .painter()
                    .layout_no_wrap(tr("New").to_owned(), style.font(Size::Md.text()), t.text);
                // The name stays in the middle, between a plus and the arrow of a menu.
                let new_button = Button::new(tr("New"))
                    .variant(ButtonVariant::Secondary)
                    .enabled(enabled)
                    .width(text.size().x + 72.0)
                    .show(ui);
                let rect = new_button.rect;
                let (color, muted) = if enabled {
                    (t.accent, t.text_muted)
                } else {
                    (t.text_muted.gamma_multiply(0.5), t.text_muted.gamma_multiply(0.5))
                };
                let (plus, arrow) = if rtl {
                    (rect.right() - 19.0, rect.left() + 17.0)
                } else {
                    (rect.left() + 19.0, rect.right() - 17.0)
                };
                let y = rect.center().y;
                self.icons.paint(ui, "circle-plus", pos2(plus, y), 17.0, color);
                self.icons.paint(ui, "chevron-down", pos2(arrow, y), 13.0, muted);
                egui::Popup::menu(&new_button).show(|ui| {
                    ui.set_min_width(150.0);
                    if ui.button(tr("New Folder…")).clicked() {
                        commands.push(Command::NewFolder);
                    }
                    if ui.button(tr("New File…")).clicked() {
                        commands.push(Command::NewFile);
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
    }

    /// Where the contents of a file kept by a cloud service are.
    fn cloud_badge(&mut self, ui: &mut egui::Ui, entry: &Entry, cloud: ferret_core::cloud::State, center: egui::Pos2) {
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

    fn path_bar(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        if self.path_edit.is_some() {
            self.path_field(ui, commands);
            return;
        }
        let location = self.tab().location.clone();
        let editable = location.dir().is_some();
        let (rect, bar) = ui.allocate_exact_size(vec2(ui.available_width(), crumb_height(ui.ctx())), Sense::click());
        ui.painter()
            .rect_filled(rect, crisol::style::get(ui.ctx()).control(), t.sunken);
        let mut navigated = false;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(8.0, 0.0)))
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
                            let parent_label = hidden
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "/".into());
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
                                && path.parent().is_some()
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
                            let label = parent
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "/".into());
                            crumbs.push((label, Location::Dir(parent.to_path_buf())));
                        }
                        let name = archive
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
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
                            if ui.add(more).on_hover_text(name).clicked() {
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

    /// Column titles laid out with the same geometry as `list_row`: click a title to
    /// sort (the arrow icon right of it shows the direction), drag the line between
    /// two titles to resize, double-click it to restore the default widths.
    fn header(&mut self, ui: &mut egui::Ui, cols: ListColumns, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        let ferret_core::entry::Sort { key, dir, .. } = self.sort();
        let height = 22f32.max((crate::fonts::size(ui.ctx(), 12.0) * 1.9).round());
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let font = crate::fonts::proportional(ui.ctx(), 12.0);
        let icon = crate::fonts::size(ui.ctx(), 12.0);
        let titles = [
            (SortKey::Name, tr("Name"), cols.name(rect), false),
            (SortKey::Size, tr("Size"), cols.size(rect), true),
            (SortKey::Modified, tr("Modified"), cols.modified(rect), true),
        ];
        for (k, label, r, right) in titles {
            let response = ui.interact(r, ui.scope_id().with(("ferret-sort", label)), Sense::click());
            let active = k == key;
            let color = if active || response.hovered() {
                t.text
            } else {
                t.text_muted
            };
            let arrow = if active {
                Some(if dir == SortDir::Asc { "arrow-up" } else { "arrow-down" })
            } else if response.hovered() {
                Some("arrow-up-down")
            } else {
                None
            };
            // Room for the label, the icon after it and the cell padding.
            let room = r.width() - icon - 3.0 * CELL_PAD;
            let galley = crate::fonts::one_line(ui, label, font.clone(), color, room);
            let text_left = if right {
                r.right() - CELL_PAD - icon - CELL_PAD / 2.0 - galley.size().x
            } else {
                r.left()
            };
            let text_pos = pos2(text_left, r.center().y - galley.size().y / 2.0);
            let icon_center = pos2(text_left + galley.size().x + CELL_PAD / 2.0 + icon / 2.0, r.center().y);
            ui.painter().with_clip_rect(r).galley(text_pos, galley, color);
            if let Some(name) = arrow {
                let tint = if active { t.accent } else { t.text_muted };
                self.icons.paint(ui, name, icon_center, icon, tint);
            }
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColumnHeader, true, label));
            if response.clicked() {
                commands.push(Command::SortBy(k));
            }
        }
        ui.interact(rect, ui.scope_id().with("ferret-header-menu"), Sense::hover());
        if ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.secondary_clicked()) {
            egui::Popup::open_id(ui.ctx(), ui.scope_id().with("ferret-header-popup"));
        }
        let menu = Menu::new()
            .toggle(
                "arrow-up-down",
                tr("Keep Own Order and Columns Here"),
                "",
                self.has_own_order(),
                Command::ToggleFolderSort,
            )
            .toggle(
                "folder",
                tr("Folders First"),
                "",
                self.settings.folders_first,
                Command::ToggleFoldersFirst,
            )
            .separator()
            .item("rotate-ccw", tr("Reset Column Widths"), "", Command::ResetColumns);
        egui::Popup::new(
            ui.scope_id().with("ferret-header-popup"),
            ui.ctx().clone(),
            egui::PopupAnchor::PointerFixed,
            ui.layer_id(),
        )
        .kind(egui::PopupKind::Menu)
        .open_memory(None)
        .show(|ui| commands.extend(menu.show(ui, &mut self.icons)));
        // The column dividers: a line each, draggable.
        let defaults = ferret_core::settings::DEFAULT_LIST_COLUMNS;
        for (i, x) in [cols.name_end, cols.size_end].into_iter().enumerate() {
            let hit = Rect::from_center_size(pos2(x, rect.center().y), vec2(9.0, rect.height()));
            let response = ui
                .interact(
                    hit,
                    ui.scope_id().with(("ferret-col-divider", i)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            let strong = response.hovered() || response.dragged();
            let stroke = if strong {
                egui::Stroke::new(2.0, t.accent)
            } else {
                egui::Stroke::new(1.0, t.border)
            };
            ui.painter().vline(x, rect.y_range().shrink(3.0), stroke);
            let mut widths = self.list_widths();
            if response.dragged() {
                let dx = response.drag_delta().x;
                if i == 0 {
                    // Name | Size: the name takes what the size gives up.
                    widths[0] -= dx;
                } else {
                    widths[0] += dx;
                    widths[1] -= dx;
                }
                self.set_list_widths(widths.map(|w| {
                    w.clamp(ferret_core::settings::MIN_COLUMN, ferret_core::settings::MAX_COLUMN)
                        .round() as u16
                }));
            }
            if response.drag_stopped() {
                self.save_settings();
            }
            if response.double_clicked() {
                self.set_list_widths(defaults);
                self.save_settings();
            }
        }
        ui.separator();
    }

    /// Widths of the Size and Modified columns: the folder's own, or the general ones.
    fn list_widths(&self) -> [f32; 2] {
        let own = self
            .tab()
            .location
            .dir()
            .and_then(|d| self.settings.folder_columns.get(&*d.to_string_lossy()));
        match own {
            Some(own) => {
                own.map(|w| f32::from(w).clamp(ferret_core::settings::MIN_COLUMN, ferret_core::settings::MAX_COLUMN))
            }
            None => self.settings.list_widths(),
        }
    }

    fn set_list_widths(&mut self, widths: [u16; 2]) {
        let dir = self.current_dir();
        let own = dir.and_then(|d| self.settings.folder_columns.get_mut(&*d.to_string_lossy()));
        match own {
            Some(own) => *own = widths,
            None => self.settings.list_columns = widths,
        }
    }

    fn list_view(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let left = ui.available_rect_before_wrap().left();
        let cols = ListColumns::fit(left, ui.available_width(), self.list_widths());
        self.header(ui, cols, commands);
        let lines_top = ui.cursor().top();
        let rows = self.tab().visible.len();
        let now = SystemTime::now();
        let light = !self.is_dark();
        // Background first, so rows painted later win the hit test; it covers the empty
        // space below the last row. show_rows adds item_spacing to the row height, so it
        // must be zero here or the content gets taller than the rows (blank tail).
        let bg = self.background_area(ui, "ferret-list-bg", tr("File list"));
        if let Some(action) = self.drop_here() {
            let label = self.tab().location.label();
            self.dnd.register_rect(
                ui,
                bg.rect,
                action,
                PRIORITY_BACKGROUND,
                egui::CornerRadius::ZERO,
                label,
            );
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut scroll = touch_scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false]));
        if std::mem::take(&mut self.tab_mut().scroll_to_cursor)
            && let Some(c) = self.tab().cursor
        {
            let viewport = ui.available_height();
            let current: f32 = ui
                .ctx()
                .memory(|m| m.data.get_temp(ui.scope_id().with("ferret-list-offset")))
                .unwrap_or(0.0);
            let top = c as f32 * list_row(ui.ctx());
            let offset = if top < current {
                top
            } else if top + list_row(ui.ctx()) > current + viewport {
                top + list_row(ui.ctx()) - viewport
            } else {
                current
            };
            scroll = scroll.vertical_scroll_offset(offset.max(0.0));
        }
        if self.settings.sync_panes && self.other.is_some() && self.drawing_other {
            scroll = scroll.vertical_scroll_offset(self.sync_scroll);
        }
        let output = scroll.show_rows(ui, list_row(ui.ctx()), rows, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in range {
                let Some(entry) = self.tab().visible_entry(row).cloned() else {
                    continue;
                };
                self.list_row(ui, row, &entry, cols, now, light, commands);
            }
        });
        ui.ctx().memory_mut(|m| {
            m.data.insert_temp(
                ui.scope_id().with("ferret-list-offset"),
                output.state.clamped_offset().y,
            )
        });
        if !self.drawing_other {
            self.sync_scroll = output.state.clamped_offset().y;
        }
        // Faint column lines down the list, where the titles' dividers are.
        let t = theme::current(ui.ctx());
        let bottom = output.inner_rect.bottom();
        let faint = egui::Stroke::new(1.0, t.border.gamma_multiply(0.45));
        for x in [cols.name_end, cols.size_end] {
            ui.painter().vline(x, lines_top..=bottom, faint);
        }
        self.background_menu(&bg, commands);
    }

    /// The click/right-click target behind a view's rows: the whole remaining area.
    fn background_area(&mut self, ui: &mut egui::Ui, id: &str, label: &str) -> egui::Response {
        let rect = ui.available_rect_before_wrap();
        let bg = ui.interact(rect, ui.scope_id().with(id), Sense::click());
        crate::app::suppress_pointing_hand(ui.ctx(), bg.id);
        bg.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        if bg.clicked() {
            self.tab_mut().selected.clear();
        }
        bg
    }

    #[allow(clippy::too_many_arguments)]
    fn list_row(
        &mut self,
        ui: &mut egui::Ui,
        row: usize,
        entry: &Entry,
        cols: ListColumns,
        now: SystemTime,
        light: bool,
        commands: &mut Vec<Command>,
    ) {
        let t = theme::current(ui.ctx());
        let (rect, response) = file_area(ui, vec2(ui.available_width(), list_row(ui.ctx())), &entry.path);
        let selected = self.tab().selected.contains(&entry.path);
        let cut = self
            .clipboard
            .as_ref()
            .is_some_and(|c| c.cut && c.paths.contains(&entry.path));
        let radius = crisol::style::get(ui.ctx()).control();
        // Zebra and divider options sit under the selection / hover fills.
        if self.settings.list_zebra && row % 2 == 1 && !selected {
            ui.painter().rect_filled(rect, 0.0, t.hover.gamma_multiply(0.35));
        }
        if self.settings.list_dividers {
            ui.painter().hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                egui::Stroke::new(1.0, t.border.gamma_multiply(0.4)),
            );
        }
        self.paint_row_state(ui, rect, &entry.path, selected, response.hovered());
        let ui_now = ui.input(|i| i.time);
        if let Some(alpha) = self.anim.pulse_alpha(&entry.path, ui_now, self.theme.reduced_motion()) {
            ui.painter()
                .rect_filled(rect, radius, t.accent.gamma_multiply(0.22 * alpha));
            ui.painter().rect_stroke(
                rect,
                radius,
                egui::Stroke::new(1.5, t.accent.gamma_multiply(0.85 * alpha)),
                egui::StrokeKind::Inside,
            );
            ui.ctx().request_repaint();
        }
        if self.tab().cursor == Some(row) && ui.memory(|m| m.focused().is_none()) {
            crate::states::paint_focus_ring(ui, rect, radius);
        }
        self.paint_label_dot(ui, &entry.path, pos2(rect.left() + 6.0, rect.center().y), 3.5);
        if let Some((tex, tint)) = file_icon(&mut self.icons, ui.ctx(), entry, light, 18.0) {
            let r = Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(18.0));
            let tint = if cut || entry.hidden {
                tint.gamma_multiply(0.55)
            } else {
                tint
            };
            ui.painter().image(tex.id(), r, crisol::FULL_UV, tint);
        }
        let text_color = if entry.hidden || cut { t.text_muted } else { t.text };
        let name_rect = cols.name(rect);
        let renaming = self.tab().rename.as_ref().is_some_and(|r| r.path == entry.path);
        if renaming {
            self.inline_rename(ui, name_rect.shrink2(vec2(0.0, 3.0)));
        } else {
            let name = entry.name.clone();
            // On the right of the name: how it compares with the other pane, or the
            // folder a search result is in.
            let note = match self
                .compared
                .as_ref()
                .filter(|_| self.other.is_some())
                .and_then(|c| c.marks.get(&entry.path))
            {
                Some(diff) => crate::panes::mark_look(*diff, &t).map(|(text, color)| (text.to_owned(), color)),
                None => self.result_folder(&entry.path).map(|f| (f, t.text_muted)),
            };
            let mut room = name_rect.width() - CELL_PAD;
            // What a plugin says about the file (its state in Git).
            if let Some((text, color, tip)) = self.file_mark(&entry.path, &t) {
                let font = crate::fonts::monospace(ui.ctx(), 12.0);
                let galley = crate::fonts::one_line(ui, &text, font, color, 30.0);
                let at = pos2(
                    name_rect.right() - CELL_PAD - galley.size().x,
                    rect.center().y - galley.size().y / 2.0,
                );
                if let Some(tip) = tip {
                    let id = ui.scope_id().with(("plugin-mark", &entry.path));
                    ui.interact(Rect::from_min_size(at, galley.size()), id, Sense::hover())
                        .on_hover_text(tip);
                }
                room -= galley.size().x + CELL_PAD;
                ui.painter().galley(at, galley, color);
            }
            let note_right = name_rect.left() + room;
            if let Some((text, color)) = note {
                let font = crate::fonts::proportional(ui.ctx(), 11.5);
                let galley = crate::fonts::one_line(ui, &text, font, color, room * 0.45);
                room -= galley.size().x + CELL_PAD;
                ui.painter().galley(
                    pos2(note_right - galley.size().x, rect.center().y - galley.size().y / 2.0),
                    galley,
                    color,
                );
            }
            // Cut with "…" where the column ends.
            let galley =
                crate::fonts::one_line(ui, &name, crate::fonts::proportional(ui.ctx(), 13.0), text_color, room);
            let text_width = galley.size().x;
            ui.painter().galley(
                pos2(name_rect.left(), rect.center().y - galley.size().y / 2.0),
                galley,
                text_color,
            );
            let mut after = text_width;
            if let Some(cloud) = entry.cloud {
                let center = pos2(name_rect.left() + after + 12.0, rect.center().y);
                if center.x + 8.0 < name_rect.right() {
                    self.cloud_badge(ui, entry, cloud, center);
                    after += 18.0;
                }
            }
            if entry.is_symlink {
                // A shortcut arrow after the name, with a plain-language tooltip.
                let center = pos2(name_rect.left() + after + 12.0, rect.center().y);
                if center.x + 8.0 < name_rect.right() {
                    self.icons.paint(ui, "corner-up-right", center, 12.0, t.accent);
                    let hover = Rect::from_center_size(center, vec2(16.0, 16.0));
                    let id = ui.scope_id().with(("link-hint", &entry.path));
                    ui.interact(hover, id, Sense::hover())
                        .on_hover_text(tr("Shortcut: this item points to another location"));
                }
            }
        }
        // Size: bytes for files; "items / size" for folders, with moving dots while
        // the folder is being measured.
        let size_cell = cols.size(rect).shrink2(vec2(CELL_PAD, 0.0));
        let measuring = entry.is_dir() && entry.total.is_none() && self.sizes.is_measuring(&entry.path);
        let dots = if measuring { LOADING_DOTS_WIDTH } else { 0.0 };
        let text = if entry.is_dir() {
            let items = format::folder(entry.items, entry.total);
            if measuring && !items.is_empty() {
                format!("{items} /")
            } else {
                items
            }
        } else {
            size_text(entry)
        };
        let font = crate::fonts::monospace(ui.ctx(), 12.0);
        let galley = crate::fonts::one_line(ui, &text, font, t.text_muted, size_cell.width() - dots);
        let text_right = size_cell.right() - dots;
        ui.painter().galley(
            pos2(text_right - galley.size().x, rect.center().y - galley.size().y / 2.0),
            galley,
            t.text_muted,
        );
        if measuring {
            loading_dots(ui, pos2(size_cell.right() - dots / 2.0, rect.center().y), t.text_muted);
        }
        let date = entry.modified.map(|m| format::relative(m, now)).unwrap_or_default();
        let date_cell = cols.modified(rect).shrink2(vec2(CELL_PAD, 0.0));
        let galley = crate::fonts::one_line(
            ui,
            &date,
            crate::fonts::proportional(ui.ctx(), 12.5),
            t.text_muted,
            date_cell.width(),
        );
        ui.painter().galley(
            pos2(
                date_cell.right() - galley.size().x,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            t.text_muted,
        );
        // Star toggle at the end of the row.
        let star_rect = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), Vec2::splat(20.0));
        let starred = self.settings.is_favorite(&entry.path);
        let star_resp = ui.interact(star_rect, ui.scope_id().with(("star", &entry.path)), Sense::click());
        let star_color = if starred {
            t.warning
        } else if star_resp.hovered() {
            t.text
        } else {
            t.text_muted
        };
        star_resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                starred,
                trf!("Star {name}", name = entry.name),
            )
        });
        if star_resp.has_focus() {
            crate::states::paint_focus_ring(ui, star_rect, 5);
        }
        if starred || response.hovered() || star_resp.hovered() || star_resp.has_focus() {
            self.icons.paint(ui, "star", star_rect.center(), 14.0, star_color);
        }
        let star_resp = star_resp.on_hover_text(if starred {
            tr("Remove from Starred")
        } else {
            tr("Add to Starred")
        });
        if star_resp.clicked() {
            commands.push(Command::ToggleFavorite(entry.path.clone()));
            return;
        }
        if let Some(action) = self.drop_on(entry) {
            self.dnd
                .register_rect(ui, rect, action, PRIORITY_ITEM, radius, &entry.name);
        }
        let response = if !self.dnd.is_active() {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        };
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, &entry.name));
        self.row_interaction(ui, row, entry, &response, commands);
    }

    /// What dropping files on the background of the list does.
    fn drop_here(&self) -> Option<DropAction> {
        if let Some((archive, inner)) = self.tab().location.archive() {
            return can_add(archive).then(|| DropAction::AddToArchive(archive.to_path_buf(), inner.to_owned()));
        }
        self.current_dir()
            .or_else(|| self.server_folder())
            .map(DropAction::MoveInto)
    }

    /// What dropping files on an entry does.
    fn drop_on(&self, entry: &Entry) -> Option<DropAction> {
        if let Some((archive, _)) = self.tab().location.archive() {
            let inner = crate::tab::archive_inner(archive, &entry.path).filter(|_| entry.is_dir())?;
            return can_add(archive).then(|| DropAction::AddToArchive(archive.to_path_buf(), inner));
        }
        if entry.is_dir() {
            return Some(DropAction::MoveInto(entry.path.clone()));
        }
        can_add(&entry.path).then(|| DropAction::AddToArchive(entry.path.clone(), String::new()))
    }

    /// Folder of a search result, below the one searched.
    fn result_folder(&self, path: &Path) -> Option<String> {
        let tab = self.tab();
        tab.search.as_ref()?;
        let rel = path.parent()?.strip_prefix(tab.location.dir()?).ok()?;
        (!rel.as_os_str().is_empty()).then(|| rel.display().to_string())
    }

    /// The selection pill with its accent bar, or the hover fading in and out.
    fn paint_row_state(&self, ui: &egui::Ui, rect: Rect, path: &Path, selected: bool, hovered: bool) {
        let t = theme::current(ui.ctx());
        let radius = crisol::style::get(ui.ctx()).control();
        let pill = rect.shrink2(vec2(3.0, 1.0));
        let hover = ui.ctx().animate_bool_with_time(
            ui.scope_id().with(("row-hover", path)),
            hovered && !selected,
            if self.theme.reduced_motion() { 0.0 } else { 0.12 },
        );
        if selected {
            ui.painter().rect_filled(pill, radius, t.selection);
            let bar = Rect::from_min_size(
                pos2(pill.left() + 1.0, pill.top() + 5.0),
                vec2(3.0, (pill.height() - 10.0).max(2.0)),
            );
            ui.painter().rect_filled(bar, 2.0, t.accent);
        } else if hover > 0.0 {
            ui.painter().rect_filled(pill, radius, t.hover.gamma_multiply(hover));
        }
    }

    fn paint_label_dot(&self, ui: &egui::Ui, path: &Path, center: egui::Pos2, radius: f32) {
        if let Some([r, g, b]) = self
            .settings
            .file_labels
            .get(&*path.to_string_lossy())
            .and_then(|id| ferret_core::labels::color_of(id))
        {
            ui.painter().circle_filled(center, radius, Color32::from_rgb(r, g, b));
        }
    }

    fn inline_rename(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let mut commit = false;
        let mut cancel = false;
        if let Some(rename) = &mut self.tab_mut().rename {
            let edit = crate::fonts::field(&mut rename.text).id(ui.scope_id().with("ferret-rename"));
            let response = ui.put(rect, edit);
            if std::mem::take(&mut rename.focus) {
                response.request_focus();
                // Select the stem, not the extension.
                let stem = Path::new(&rename.text)
                    .file_stem()
                    .map(|s| s.to_string_lossy().chars().count())
                    .unwrap_or(0);
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), response.id) {
                    let range =
                        egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(stem));
                    state.cursor.set_char_range(Some(range));
                    state.store(ui.ctx(), response.id);
                }
            }
            if response.lost_focus() {
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                } else {
                    commit = true;
                }
            }
        }
        if commit {
            self.commit_rename();
        } else if cancel {
            self.tab_mut().rename = None;
        }
    }

    pub(crate) fn row_interaction(
        &mut self,
        ui: &egui::Ui,
        row: usize,
        entry: &Entry,
        response: &egui::Response,
        commands: &mut Vec<Command>,
    ) {
        let mods = ui.input(|i| i.modifiers);
        if response.clicked() {
            self.tab_mut().click(row, mods.command, mods.shift);
        }
        if response.secondary_clicked() && !self.tab().selected.contains(&entry.path) {
            self.tab_mut().click(row, false, false);
        }
        let single = self.settings.single_click && response.clicked() && !mods.command && !mods.shift && !mods.alt;
        if single || (response.double_clicked() && !self.settings.single_click) {
            if entry.is_dir() {
                commands.push(Command::Go(Location::Dir(entry.path.clone())));
            } else {
                commands.push(Command::Open(entry.path.clone()));
            }
        }
        if response.middle_clicked() && entry.is_dir() {
            commands.push(Command::OpenInNewTab(entry.path.clone()));
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            self.start_item_drag(ui.ctx(), &entry.path);
        }
        self.item_menu(response, entry, commands);
    }

    /// Context menu for one or more selected items.
    pub fn item_menu_def(&self, entry: &Entry) -> Menu {
        if self.tab().location.server().is_some() {
            return self.server_item_menu(entry);
        }
        if self.tab().location.archive().is_some() {
            // Inside an archive: open, and ways to get the files out.
            let open = if entry.is_dir() {
                Menu::new().item("folder-open", tr("Open"), "Enter", Command::Open(entry.path.clone()))
            } else {
                Menu::new().item(
                    "external-link",
                    tr("Open with Default App"),
                    "Enter",
                    Command::Open(entry.path.clone()),
                )
            };
            return open
                .separator()
                .item("package-open", tr("Extract Here"), "", Command::ExtractHere)
                .item("folder-output", tr("Extract To…"), "", Command::ExtractTo);
        }
        let selection = self.tab().selected_entries().into_iter().cloned().collect::<Vec<_>>();
        let actions = self.plugin_actions_for(&selection);
        let starred = self.settings.is_favorite(&entry.path);
        let single = selection.len() <= 1;
        let mut m = if entry.is_dir() {
            Menu::new()
                .item(
                    "folder-open",
                    tr("Open"),
                    "Enter",
                    Command::Go(Location::Dir(entry.path.clone())),
                )
                .item(
                    "square-plus",
                    tr("Open in New Tab"),
                    tr("Middle click"),
                    Command::OpenInNewTab(entry.path.clone()),
                )
                .item(
                    "terminal",
                    tr("Open in Terminal"),
                    "",
                    Command::OpenInTerminal(Some(entry.path.clone())),
                )
        } else if single && self.opens_here(&entry.path) {
            let (icon, label) = if ferret_core::preview::is_image(&entry.path) {
                ("image", tr("View in Ferret"))
            } else {
                ("play", tr("Play in Ferret"))
            };
            Menu::new()
                .item(icon, label, "Enter", Command::Open(entry.path.clone()))
                .item(
                    "external-link",
                    tr("Open with Default App"),
                    "Ctrl+Enter",
                    Command::OpenWithDefault,
                )
        } else {
            Menu::new().item(
                "external-link",
                tr("Open with Default App"),
                "Enter",
                Command::OpenWithDefault,
            )
        };
        m = m.separator().item("scissors", tr("Cut"), "Ctrl+X", Command::Cut).item(
            "copy",
            tr("Copy"),
            "Ctrl+C",
            Command::Copy,
        );
        if entry.is_dir() && single {
            let into = if self.clipboard.as_ref().is_some_and(|clip| clip.cut) {
                tr("Move into folder")
            } else {
                tr("Paste Into Folder")
            };
            m = m
                .item("clipboard-paste", into, "", Command::PasteInto(entry.path.clone()))
                .enabled(self.clipboard.is_some());
        }
        m = m
            .item("zap", tr("Copy to…"), "F5", Command::CopyTo)
            .item("folder-input", tr("Move to…"), "F6", Command::MoveTo)
            .separator()
            .item("pencil", tr("Rename"), "F2", Command::Rename)
            .enabled(single)
            .item(
                if starred { "star-off" } else { "star" },
                if starred {
                    tr("Remove from Starred")
                } else {
                    tr("Add to Starred")
                },
                "",
                Command::ToggleFavorite(entry.path.clone()),
            );
        if single && self.tab().location.dir() != entry.path.parent() {
            m = m
                .item(
                    "folder-search",
                    tr("Show in Its Folder"),
                    "",
                    Command::Reveal(entry.path.clone()),
                )
                .item(
                    "square-plus",
                    tr("Show in Its Folder, in a New Tab"),
                    "",
                    Command::RevealInNewTab(entry.path.clone()),
                );
        }
        if entry.is_dir() {
            m = m.item(
                "columns-2",
                tr("Open on the Other Side"),
                "",
                Command::OpenInOtherPane(entry.path.clone()),
            );
            let pinned = self.settings.is_pinned_place(&entry.path);
            m = m.item(
                if pinned { "pin-off" } else { "pin" },
                if pinned {
                    tr("Unpin from Sidebar")
                } else {
                    tr("Pin to Sidebar")
                },
                "",
                Command::TogglePinnedPlace(entry.path.clone()),
            );
        }
        m = m.item("link", tr("Copy Path"), "Ctrl+Shift+C", Command::CopyPath);
        let chosen = self.tab().selected_paths();
        m = if ferret_core::hidden::by_user(&entry.path) {
            m.item("eye", tr("Stop Hiding"), "", Command::SetHidden(chosen, false))
        } else {
            // What the system hides already is hidden.
            m.item_if(
                !entry.hidden,
                "eye-off",
                tr("Hide in Ferret"),
                "",
                Command::SetHidden(chosen, true),
            )
        };
        m = m.separator();
        if !entry.is_dir() && ferret_core::archive::detect(&entry.path).is_some() {
            m = m
                .item("package-open", tr("Extract Here"), "", Command::ExtractHere)
                .item("folder-output", tr("Extract To…"), "", Command::ExtractTo)
                .item("shield-check", tr("Test Archive"), "", Command::TestArchive);
        }
        m = m.item("package", tr("Compress…"), "", Command::CompressTo);
        if !entry.is_dir() && ferret_core::image_ops::editable(&entry.path) {
            m = m
                .separator()
                .item(
                    "rotate-cw",
                    tr("Rotate Right"),
                    "",
                    Command::ImageOp(ImageOp::RotateRight),
                )
                .item(
                    "rotate-ccw",
                    tr("Rotate Left"),
                    "",
                    Command::ImageOp(ImageOp::RotateLeft),
                )
                .item(
                    "arrow-left-right",
                    tr("Flip Horizontally"),
                    "",
                    Command::ImageOp(ImageOp::FlipHorizontal),
                )
                .item("scaling", tr("Resize…"), "", Command::ResizeImages)
                .item("file-image", tr("Convert…"), "", Command::ConvertImages)
                .item(
                    "eraser",
                    tr("Strip Metadata"),
                    "",
                    Command::ImageOp(ImageOp::StripMetadata),
                );
        }
        if !actions.is_empty() {
            m = m.separator();
            for (plugin, action, title) in actions {
                let icon = self.plugin_icon(&plugin, &action);
                m = m.item(icon, title, "", Command::RunPluginAction { plugin, action });
            }
        }
        m.separator()
            .item("trash-2", tr("Move to Trash"), "Delete", Command::Trash)
            .item(
                "x",
                tr("Delete Permanently…"),
                "Shift+Delete",
                Command::DeletePermanently,
            )
            .danger()
            .separator()
            .item("shield", tr("Permissions and Dates…"), "", Command::Attributes)
            .item("info", tr("Details…"), "Alt+Enter", Command::Details)
            .item(
                "chart-pie",
                tr("Analyze Disk Usage"),
                "",
                Command::AnalyzeUsage(Some(if entry.is_dir() {
                    entry.path.clone()
                } else {
                    entry.path.parent().map(Path::to_path_buf).unwrap_or_default()
                })),
            )
    }

    fn item_menu(&mut self, response: &egui::Response, entry: &Entry, commands: &mut Vec<Command>) {
        let menu_id = egui::Popup::default_response_id(response);
        let keyboard = self.context_target.as_ref() == Some(&entry.path);
        if keyboard {
            egui::Popup::open_id(&response.ctx, menu_id);
            self.context_target = None;
        }
        let touch = response
            .ctx
            .data(|d| d.get_temp::<bool>(egui::Id::unique("ferret-touch")))
            .unwrap_or(false);
        if touch && long_press(response) {
            egui::Popup::open_id(&response.ctx, menu_id);
        }
        if !response.secondary_clicked() && !keyboard && !egui::Popup::is_id_open(&response.ctx, menu_id) {
            return;
        }
        let menu = self.item_menu_def(entry);
        let icons = &mut self.icons;
        response.context_menu(|ui| commands.extend(menu.show(ui, icons)));
    }

    pub(crate) fn has_own_order(&self) -> bool {
        self.current_dir()
            .is_some_and(|d| self.settings.folder_sorts.contains_key(&*d.to_string_lossy()))
    }

    pub fn background_menu_def(&self) -> Menu {
        let hidden = self.settings.show_hidden;
        let cut = self.clipboard.as_ref().is_some_and(|clip| clip.cut);
        let mut m = Menu::new()
            .item("folder-plus", tr("New Folder…"), "Ctrl+Shift+N", Command::NewFolder)
            .item("file-plus", tr("New File…"), "Ctrl+Alt+N", Command::NewFile)
            .item("terminal", tr("Open in Terminal"), "F4", Command::OpenInTerminal(None))
            .separator()
            .item(
                "clipboard-paste",
                if cut { tr("Move here") } else { tr("Paste") },
                "Ctrl+V",
                Command::Paste,
            )
            .enabled(self.clipboard.is_some())
            .item("list-checks", tr("Select All"), "Ctrl+A", Command::SelectAll)
            .separator()
            .item(
                "layout-list",
                tr("Apply This View to All Subfolders"),
                "",
                Command::ApplyViewToSubfolders,
            )
            .toggle(
                "arrow-up-down",
                tr("Keep Own Order and Columns Here"),
                "",
                self.has_own_order(),
                Command::ToggleFolderSort,
            )
            .item_if(
                self.current_dir().is_some_and(|d| self.settings.has_profile(&d)),
                "eraser",
                tr("Forget This Folder's View and Order"),
                "",
                Command::ForgetFolder,
            )
            .toggle("eye", tr("Show Hidden Files"), "Ctrl+H", hidden, Command::ToggleHidden)
            .item("refresh-cw", tr("Refresh"), "Ctrl+R", Command::Refresh);
        let actions = self.plugin_actions_background();
        if !actions.is_empty() {
            m = m.separator();
            for (plugin, action, title) in actions {
                let icon = self.plugin_icon(&plugin, &action);
                m = m.item(icon, title, "", Command::RunPluginAction { plugin, action });
            }
        }
        if let Some(dir) = self.tab().location.dir() {
            let dir = dir.to_path_buf();
            let pinned = self.settings.is_pinned_place(&dir);
            let starred = self.settings.is_favorite(&dir);
            m = m
                .separator()
                .item(
                    if pinned { "pin-off" } else { "pin" },
                    if pinned {
                        tr("Unpin Folder from Sidebar")
                    } else {
                        tr("Pin Folder to Sidebar")
                    },
                    "",
                    Command::TogglePinnedPlace(dir.clone()),
                )
                .item(
                    if starred { "star-off" } else { "star" },
                    if starred {
                        tr("Remove Folder from Starred")
                    } else {
                        tr("Add Folder to Starred")
                    },
                    "",
                    Command::ToggleFavorite(dir),
                );
        }
        m.separator()
            .item("info", tr("Folder Details…"), "Alt+Enter", Command::Details)
            .item(
                "chart-pie",
                tr("Analyze Disk Usage"),
                "Ctrl+Shift+U",
                Command::AnalyzeUsage(None),
            )
    }

    fn background_menu(&mut self, response: &egui::Response, commands: &mut Vec<Command>) {
        let menu = match self.tab().location {
            Location::Dir(_) => self.background_menu_def(),
            Location::Server(..) => self.server_background_menu(),
            _ => return,
        };
        let icons = &mut self.icons;
        response.context_menu(|ui| commands.extend(menu.show(ui, icons)));
    }

    fn grid_view(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let big = self.settings.gallery;
        ui.ctx().data_mut(|d| d.insert_temp(gallery_id(), big));
        self.thumbs.set_size(if big {
            crate::thumbs::GALLERY_SIZE
        } else {
            crate::thumbs::SIZE
        });
        let width = ui.available_width();
        let per_row = ((width / (tile(ui.ctx()).x + 8.0)).floor() as usize).max(1);
        ui.ctx()
            .memory_mut(|m| m.data.insert_temp(egui::Id::unique("ferret-grid-columns"), per_row));
        let count = self.tab().visible.len();
        let rows = count.div_ceil(per_row);
        let light = !self.is_dark();
        let bg = self.background_area(ui, "ferret-grid-bg", tr("File grid"));
        if let Some(action) = self.drop_here() {
            let label = self.tab().location.label();
            self.dnd.register_rect(
                ui,
                bg.rect,
                action,
                PRIORITY_BACKGROUND,
                egui::CornerRadius::ZERO,
                label,
            );
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut scroll = touch_scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false]));
        if std::mem::take(&mut self.tab_mut().scroll_to_cursor)
            && let Some(c) = self.tab().cursor
        {
            scroll = scroll.vertical_scroll_offset(((c / per_row) as f32 * (tile(ui.ctx()).y + 8.0) - 40.0).max(0.0));
        }
        let output = scroll.show_rows(ui, tile(ui.ctx()).y + 8.0, rows, |ui, range| {
            for r in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for c in 0..per_row {
                        let index = r * per_row + c;
                        let Some(entry) = self.tab().visible_entry(index).cloned() else {
                            break;
                        };
                        self.tile(ui, index, &entry, light, commands);
                    }
                });
                ui.add_space(8.0);
            }
        });
        let _ = output;
        self.background_menu(&bg, commands);
    }

    fn tile(&mut self, ui: &mut egui::Ui, row: usize, entry: &Entry, light: bool, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        let (rect, response) = file_area(ui, tile(ui.ctx()), &entry.path);
        let selected = self.tab().selected.contains(&entry.path);
        let radius = crisol::style::get(ui.ctx()).container();
        if selected {
            ui.painter().rect_filled(rect, radius, t.selection);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, radius, t.hover);
        }
        let ui_now = ui.input(|i| i.time);
        if let Some(alpha) = self.anim.pulse_alpha(&entry.path, ui_now, self.theme.reduced_motion()) {
            ui.painter()
                .rect_filled(rect, radius, t.accent.gamma_multiply(0.22 * alpha));
            ui.painter().rect_stroke(
                rect,
                radius,
                egui::Stroke::new(1.5, t.accent.gamma_multiply(0.85 * alpha)),
                egui::StrokeKind::Inside,
            );
            ui.ctx().request_repaint();
        }
        if self.tab().cursor == Some(row) {
            crate::states::paint_focus_ring(ui, rect, radius);
        }
        self.paint_label_dot(ui, &entry.path, rect.min + vec2(9.0, 9.0), 4.5);
        let big = gallery(ui.ctx());
        let icon_rect = if big {
            Rect::from_min_size(rect.min + vec2(8.0, 8.0), Vec2::splat(rect.width() - 16.0))
        } else {
            Rect::from_center_size(pos2(rect.center().x, rect.top() + 42.0), Vec2::splat(64.0))
        };
        let icon_side = if big { 96.0 } else { 48.0 };
        let thumb = if ferret_core::media::has_thumbnail(&entry.path) {
            self.thumbs.get(&entry.path)
        } else {
            None
        };
        if let Some(tex) = thumb {
            // Framed thumbnail: a soft shadow, a letterbox backdrop the image fits
            // into without distortion, and a crisp border.
            let size = tex.size_vec2();
            let frame = icon_rect.shrink(1.0);
            let dark = !light;
            crate::mypc::paint_card_shadow(ui.painter(), frame, 4, dark);
            ui.painter().rect_filled(frame, 4, t.surface);
            let scale = ((frame.width() - 4.0) / size.x).min((frame.height() - 4.0) / size.y);
            let r = Rect::from_center_size(frame.center(), size * scale);
            ui.painter().image(tex.id(), r, crisol::FULL_UV, Color32::WHITE);
            ui.painter()
                .rect_stroke(frame, 4, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            if ferret_core::media::is_video(&entry.path) {
                paint_video_marks(ui, r, self.thumbs.duration(&entry.path));
            }
        } else if let Some((tex, tint)) = file_icon(&mut self.icons, ui.ctx(), entry, light, icon_side) {
            ui.painter().image(
                tex.id(),
                Rect::from_center_size(icon_rect.center(), Vec2::splat(icon_side)),
                crisol::FULL_UV,
                tint,
            );
        }
        // File-extension badge on the icon's bottom-right corner.
        if !entry.is_dir()
            && let Some(ext) = entry.path.extension().map(|e| e.to_string_lossy().to_uppercase())
            && !ext.is_empty()
            && ext.chars().count() <= 5
        {
            let galley = ui
                .painter()
                .layout_no_wrap(ext, crate::fonts::proportional(ui.ctx(), 9.5), t.text_muted);
            let pill = Rect::from_min_size(
                pos2(
                    icon_rect.right() - galley.size().x - 8.0,
                    icon_rect.bottom() - galley.size().y - 3.0,
                ),
                galley.size() + vec2(8.0, 3.0),
            );
            ui.painter().rect_filled(pill, 4, t.surface_raised);
            ui.painter()
                .rect_stroke(pill, 4, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            ui.painter().galley(pill.min + vec2(4.0, 1.5), galley, t.text_muted);
        }
        if let Some((text, color, _)) = self.file_mark(&entry.path, &t) {
            let font = crate::fonts::monospace(ui.ctx(), 12.0);
            ui.painter().text(
                pos2(rect.right() - 8.0, rect.top() + 6.0),
                egui::Align2::RIGHT_TOP,
                text,
                font,
                color,
            );
        }
        if let Some(cloud) = entry.cloud {
            self.cloud_badge(ui, entry, cloud, icon_rect.left_bottom() + vec2(8.0, -8.0));
        }
        let name_top = if big {
            icon_rect.bottom() + 6.0
        } else {
            rect.top() + 80.0
        };
        let name_rect = Rect::from_min_max(
            pos2(rect.left() + 4.0, name_top),
            pos2(rect.right() - 4.0, rect.bottom() - 2.0),
        );
        if self.tab().rename.as_ref().is_some_and(|r| r.path == entry.path) {
            self.inline_rename(ui, Rect::from_min_size(name_rect.min, vec2(name_rect.width(), 22.0)));
        } else {
            let mut job = egui::text::LayoutJob::simple(
                entry.name.clone(),
                crate::fonts::proportional(ui.ctx(), 12.5),
                t.text,
                name_rect.width(),
            );
            job.halign = Align::Center;
            job.wrap.max_rows = 2;
            job.wrap.break_anywhere = true;
            let galley = ui.painter().layout_job(job);
            ui.painter()
                .galley(pos2(name_rect.center().x, name_rect.top()), galley, t.text);
        }
        if let Some(action) = self.drop_on(entry) {
            self.dnd
                .register_rect(ui, rect, action, PRIORITY_ITEM, radius, &entry.name);
        }
        let response = if self.dnd.is_active() {
            response
        } else {
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{}\n{}", entry.name, size_text(entry)))
        };
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, &entry.name));
        self.row_interaction(ui, row, entry, &response, commands);
    }

    /// Miller columns: the current folder, then one column per selected subfolder.
    fn columns_view(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        self.sync_columns();
        let light = !self.is_dark();
        let t = theme::current(ui.ctx());
        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .stick_to_right(true)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.set_min_height(ui.available_height());
                    // First column: the folder itself, with full selection behaviour.
                    let col0_resp = ui.allocate_ui_with_layout(
                        vec2(COLUMN_WIDTH, ui.available_height()),
                        Layout::top_down(Align::Min),
                        |ui| {
                            touch_scroll(ui, egui::ScrollArea::vertical())
                                .id_salt("col-0")
                                .auto_shrink([false, false])
                                .show_rows(ui, list_row(ui.ctx()), self.tab().visible.len(), |ui, range| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    for row in range {
                                        let Some(entry) = self.tab().visible_entry(row).cloned() else {
                                            continue;
                                        };
                                        self.column_row(ui, Some(row), &entry, light, commands);
                                    }
                                });
                        },
                    );
                    if let Some(dir) = self.current_dir() {
                        let label = self.tab().location.label();
                        self.dnd.register_rect(
                            ui,
                            col0_resp.response.rect,
                            DropAction::MoveInto(dir),
                            PRIORITY_BACKGROUND,
                            egui::CornerRadius::ZERO,
                            label,
                        );
                    }
                    let columns = self.tab().columns.clone();
                    for (i, (dir, entries)) in columns.iter().enumerate() {
                        let (sep, _) = ui.allocate_exact_size(vec2(1.0, ui.available_height()), Sense::hover());
                        ui.painter().rect_filled(sep, 0.0, t.border);
                        let col_resp = ui.allocate_ui_with_layout(
                            vec2(COLUMN_WIDTH, ui.available_height()),
                            Layout::top_down(Align::Min),
                            |ui| {
                                touch_scroll(ui, egui::ScrollArea::vertical())
                                    .id_salt(("col", i + 1))
                                    .auto_shrink([false, false])
                                    .show_rows(ui, list_row(ui.ctx()), entries.len(), |ui, range| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        for e in range.filter_map(|r| entries.get(r)) {
                                            self.column_row(ui, None, e, light, commands);
                                        }
                                    });
                                if entries.is_empty() {
                                    ui.label(RichText::new(tr("Empty")).color(t.text_muted));
                                }
                            },
                        );
                        let dir_label = dir
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| dir.display().to_string());
                        self.dnd.register_rect(
                            ui,
                            col_resp.response.rect,
                            DropAction::MoveInto(dir.clone()),
                            PRIORITY_BACKGROUND,
                            egui::CornerRadius::ZERO,
                            dir_label,
                        );
                    }
                });
            });
    }

    fn column_row(
        &mut self,
        ui: &mut egui::Ui,
        row: Option<usize>,
        entry: &Entry,
        light: bool,
        commands: &mut Vec<Command>,
    ) {
        let t = theme::current(ui.ctx());
        let (rect, response) = file_area(ui, vec2(COLUMN_WIDTH - 8.0, list_row(ui.ctx())), &entry.path);
        let in_chain = self.tab().columns.iter().any(|(d, _)| d == &entry.path);
        let selected = self.tab().selected.contains(&entry.path) || in_chain;
        let radius = crisol::style::get(ui.ctx()).control();
        self.paint_row_state(ui, rect, &entry.path, selected, response.hovered());
        self.paint_label_dot(ui, &entry.path, pos2(rect.left() + 4.0, rect.center().y), 3.0);
        if row.is_some() && self.tab().cursor == row && ui.memory(|m| m.focused().is_none()) {
            crate::states::paint_focus_ring(ui, rect, radius);
        }
        let ui_now = ui.input(|i| i.time);
        if let Some(alpha) = self.anim.pulse_alpha(&entry.path, ui_now, self.theme.reduced_motion()) {
            ui.painter()
                .rect_filled(rect, radius, t.accent.gamma_multiply(0.22 * alpha));
            ui.painter().rect_stroke(
                rect,
                radius,
                egui::Stroke::new(1.5, t.accent.gamma_multiply(0.85 * alpha)),
                egui::StrokeKind::Inside,
            );
            ui.ctx().request_repaint();
        }
        if let Some((tex, tint)) = file_icon(&mut self.icons, ui.ctx(), entry, light, 16.0) {
            let r = Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), Vec2::splat(16.0));
            ui.painter().image(tex.id(), r, crisol::FULL_UV, tint);
        }
        let name_rect = Rect::from_min_max(
            pos2(rect.left() + 28.0, rect.top()),
            pos2(rect.right() - 18.0, rect.bottom()),
        );
        let galley = ui.painter().layout(
            entry.name.clone(),
            crate::fonts::proportional(ui.ctx(), 13.0),
            t.text,
            f32::INFINITY,
        );
        ui.painter().with_clip_rect(name_rect).galley(
            pos2(name_rect.left(), rect.center().y - galley.size().y / 2.0),
            galley,
            t.text,
        );
        if entry.is_dir() {
            self.icons.paint(
                ui,
                "chevron-right",
                pos2(rect.right() - 10.0, rect.center().y),
                12.0,
                t.text_muted,
            );
        }
        if let Some(action) = self.drop_on(entry) {
            self.dnd
                .register_rect(ui, rect, action, PRIORITY_ITEM, radius, &entry.name);
        }
        let response = if !self.dnd.is_active() {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        };
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, &entry.name));
        match row {
            Some(row) => {
                if self.tab().rename.as_ref().is_some_and(|r| r.path == entry.path) {
                    self.inline_rename(ui, name_rect.shrink2(vec2(0.0, 3.0)));
                }
                self.row_interaction(ui, row, entry, &response, commands);
            }
            None => {
                // Deeper columns: a click extends the chain; double click navigates.
                if response.clicked() {
                    self.extend_columns(entry);
                }
                if response.double_clicked() {
                    commands.push(if entry.is_dir() {
                        Command::Go(Location::Dir(entry.path.clone()))
                    } else {
                        Command::Open(entry.path.clone())
                    });
                }
                if response.drag_started_by(egui::PointerButton::Primary) {
                    self.dnd.start_local(ui.ctx(), vec![entry.path.clone()]);
                }
            }
        }
    }
}

/// `/home/u/src` → [("/", "/"), ("home", "/home"), ("u", "/home/u"), ("src", …)], with the
/// home folder collapsed into a single "Home" crumb.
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

pub fn breadcrumbs(dir: &Path) -> Vec<(String, PathBuf)> {
    let home = dirs::home_dir();
    let mut out = Vec::new();
    let mut acc = PathBuf::new();
    for comp in dir.components() {
        acc.push(comp);
        if home.as_deref() == Some(acc.as_path()) {
            out.clear();
            out.push((tr("Home").to_owned(), acc.clone()));
            continue;
        }
        let label = match comp {
            std::path::Component::RootDir => "/".to_owned(),
            other => other.as_os_str().to_string_lossy().into_owned(),
        };
        out.push((label, acc.clone()));
    }
    out
}

/// A play glyph in the middle of a video thumbnail and its length in the corner.
pub(crate) fn touch_scroll(ui: &egui::Ui, scroll: egui::ScrollArea) -> egui::ScrollArea {
    let touch = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::unique("ferret-touch")))
        .unwrap_or(false);
    if !touch {
        return scroll;
    }
    scroll.scroll_source(egui::scroll_area::ScrollSource {
        scroll_bar: true,
        drag: egui::scroll_area::DragScroll::Always,
        mouse_wheel: true,
    })
}

/// A held, nearly still primary press. Touch mode opens the item menu from it.
fn long_press(response: &egui::Response) -> bool {
    if response.dragged() || !response.hovered() {
        return false;
    }
    response.ctx.input(|input| {
        input.pointer.primary_down()
            && input
                .pointer
                .press_start_time()
                .is_some_and(|start| input.time - start >= 0.5)
            && input.pointer.velocity().length() < 40.0
    })
}

fn paint_video_marks(ui: &egui::Ui, r: Rect, duration: Option<f64>) {
    let p = ui.painter();
    let c = r.center();
    let radius = (r.width().min(r.height()) * 0.2).clamp(9.0, 26.0);
    p.circle_filled(c, radius, Color32::from_black_alpha(140));
    let s = radius * 0.5;
    p.add(egui::Shape::convex_polygon(
        vec![
            pos2(c.x - s * 0.7, c.y - s),
            pos2(c.x + s, c.y),
            pos2(c.x - s * 0.7, c.y + s),
        ],
        Color32::WHITE,
        egui::Stroke::NONE,
    ));
    if let Some(d) = duration {
        let galley = p.layout_no_wrap(
            ferret_core::media::format_duration(d),
            crate::fonts::proportional(ui.ctx(), 9.5),
            Color32::WHITE,
        );
        let badge = Rect::from_min_size(
            pos2(r.right() - galley.size().x - 8.0, r.bottom() - galley.size().y - 6.0),
            galley.size() + vec2(6.0, 3.0),
        );
        p.rect_filled(badge, 3, Color32::from_black_alpha(170));
        p.galley(badge.min + vec2(3.0, 1.5), galley, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_of_old_sizes_are_let_go() {
        let ctx = egui::Context::default();
        let mut icons = Icons::new();
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("a.rs"), "").unwrap();
        let entry = &ferret_core::entry::list_dir(tmp.path(), false).unwrap()[0];
        let alive = || ctx.tex_manager().read().allocated().count();
        let before = alive();
        for size in 16..116 {
            assert!(super::file_icon(&mut icons, &ctx, entry, false, size as f32).is_some());
        }
        assert!(alive() - before <= super::ICON_SIZES, "{}", alive() - before);
    }

    #[test]
    fn crumbs() {
        let c = breadcrumbs(Path::new("/usr/share/doc"));
        let labels: Vec<_> = c.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["/", "usr", "share", "doc"]);
        assert_eq!(c[2].1, PathBuf::from("/usr/share"));
        if let Some(home) = dirs::home_dir() {
            let c = breadcrumbs(&home.join("x"));
            assert_eq!(c[0].0, "Home");
            assert_eq!(c.len(), 2);
        }
    }
}
