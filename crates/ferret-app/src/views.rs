//! The central area: toolbar (history, breadcrumbs, filter, view switch) and the
//! list, grid and column views. Painting reads only the listing already in memory.
mod grid;
mod list;
mod marquee;
mod menus;
mod photos;
mod toolbar;

use std::path::{Path, PathBuf};

use crisol::egui::{self, Align, Color32, Layout, Rect, Sense, TextureHandle, Vec2, pos2, vec2};
use crisol::{Icons, theme};
use ferret_core::entry::Entry;
use ferret_core::format;
use ferret_core::i18n::tr;
use ferret_core::settings::ViewMode;
use ferret_core::trf;

use crate::app::App;
use crate::commands::Command;
use crate::dnd::{DropAction, PRIORITY_BACKGROUND};
use crate::tab::Location;

pub use marquee::Marquee;
pub use photos::PhotoState;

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
/// The most columns of the plugins at once.
pub const MAX_EXTRA: usize = 8;
/// The name column never gets narrower than this.
const MIN_NAME: f32 = 120.0;

/// Where the list's columns are: Name grows with the window, Size and Modified have
/// the widths the user set (shrunk proportionally when the window is too narrow).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListColumns {
    pub left: f32,
    pub name_end: f32,
    /// Where the columns of the plugins end, one after another.
    pub extra_ends: [f32; MAX_EXTRA],
    pub extras: usize,
    pub size_end: f32,
    pub date_end: f32,
}

impl ListColumns {
    /// Those of `extra` that have no room are left out.
    pub fn fit(left: f32, width: f32, [size, modified]: [f32; 2], extra: &[f32]) -> Self {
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
        let size_start = size_end - size;
        let mut spare = size_start - left - MIN_NAME;
        let fits = extra.iter().take(MAX_EXTRA).take_while(|w| {
            spare -= **w;
            spare >= 0.0
        });
        let extras = fits.count();
        let name_end = size_start - extra[..extras].iter().sum::<f32>();
        let mut extra_ends = [size_start; MAX_EXTRA];
        let mut end = name_end;
        for (at, width) in extra_ends.iter_mut().zip(&extra[..extras]) {
            end += width;
            *at = end;
        }
        Self {
            extra_ends,
            extras,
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
        Rect::from_x_y_ranges(self.size_start()..=self.size_end, rect.y_range())
    }

    pub fn size_start(&self) -> f32 {
        self.extra_ends
            .get(self.extras.wrapping_sub(1))
            .copied()
            .unwrap_or(self.name_end)
    }

    /// The cell of the column number `i` of the plugins.
    pub fn extra(&self, i: usize, rect: Rect) -> Rect {
        let start = i.checked_sub(1).map_or(self.name_end, |before| self.extra_ends[before]);
        Rect::from_x_y_ranges(start..=self.extra_ends[i], rect.y_range())
    }

    pub fn modified(&self, rect: Rect) -> Rect {
        Rect::from_x_y_ranges(self.size_end..=self.date_end, rect.y_range())
    }
}

/// After this without a single file, a folder says that it does not answer.
const SLOW: std::time::Duration = std::time::Duration::from_secs(6);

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
    pub set: crate::icon_sets::IconSet,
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
    Some((
        color_icon(icons, ctx, &entry.path, entry.is_dir(), light, size)?,
        Color32::WHITE,
    ))
}

/// The color icon of a path, of the family chosen in the settings.
pub(crate) fn color_icon(
    icons: &mut Icons,
    ctx: &egui::Context,
    path: &Path,
    folder: bool,
    light: bool,
    size: f32,
) -> Option<TextureHandle> {
    let look = ctx.data(|d| d.get_temp::<std::sync::Arc<IconLook>>(icon_look_id()));
    forget_old_sizes(icons, ctx, size);
    let set = look.map_or_else(Default::default, |l| l.set);
    crate::icon_sets::icon_in(icons, ctx, set, path, folder, light, size)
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
        self.central_rect = ui.available_rect_before_wrap();
        if self.other.is_none() {
            return self.ui_focused_pane(ui);
        }
        self.ui_panes(ui)
    }

    /// One side of the split. Both sides use the same list, grid and toolbar.
    /// Clicks on the side that does not have the keyboard are applied to that side
    /// before the panes are swapped back.
    pub(crate) fn show_split_pane(&mut self, ui: &mut egui::Ui, focused: bool) -> Vec<Command> {
        let mut commands = Vec::new();
        let (slot, title) = match &self.other {
            Some(side) if !focused => (side.slot, side.tab().location.label()),
            _ => (self.slot, self.tab().location.label()),
        };
        ui.scope(|ui| {
            commands.extend(self.pane_heading(ui, slot, &title, focused));
            if focused {
                commands.extend(self.pane_with_own_preview(ui));
                return;
            }
            // Any click inside the side without the keyboard gives it the keyboard, so
            // sidebar clicks and shortcuts that follow act on the pane the user is in.
            let pane_rect = ui.available_rect_before_wrap();
            if crate::panes::pressed_in(ui, pane_rect) {
                commands.push(Command::FocusPane(slot));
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
    pub(crate) fn pane_heading(
        &mut self,
        ui: &mut egui::Ui,
        slot: usize,
        title: &str,
        focused: bool,
    ) -> Option<Command> {
        let t = theme::current(ui.ctx());
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Tab, true, focused, trf!("Side: {name}", name = title))
        });
        if response.has_focus() {
            crate::states::paint_focus_ring(ui, rect, 2);
        }
        if focused {
            ui.painter()
                .rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, t.accent);
        }
        let color = if focused { t.text } else { t.text_muted };
        let font = crate::fonts::proportional(ui.ctx(), 12.5);
        let galley = crate::fonts::one_line(ui, title, font, color, rect.width() - 40.0);
        ui.painter().galley(
            pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
        let cross = Rect::from_center_size(pos2(rect.right() - 14.0, rect.center().y), Vec2::splat(20.0));
        let close = ui.interact(cross, response.id.with("close"), Sense::click());
        close.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, trf!("Close the side: {name}", name = title))
        });
        let shown = if close.hovered() || close.has_focus() {
            t.text
        } else {
            t.text_muted
        };
        self.icons.paint(ui, "x", cross.center(), 12.0, shown);
        if close.on_hover_text(tr("Close this side of the split")).clicked() {
            return Some(Command::ClosePane(Some(slot)));
        }
        (!focused && response.clicked()).then_some(Command::FocusPane(slot))
    }

    /// The files of the pane. In a split they are known by their place, with a previewer beside
    /// them or not: a click goes on when the pane becomes the one in front.
    pub(crate) fn ui_focused_pane(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        if self.other.is_none() {
            return self.pane_files(ui);
        }
        let place = egui::Id::unique(("ferret-pane", self.slot));
        let builder = egui::UiBuilder::new().scope_id(place);
        ui.scope_builder(builder, |ui| self.pane_files(ui)).inner
    }

    fn pane_files(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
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
            // Something that takes this long is waiting for somebody.
            let slow = tab.so_far == 0 && tab.since.elapsed() > SLOW;
            if slow {
                let color = theme::current(ui.ctx()).text_muted;
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(tr("This place does not answer yet.")).color(color));
                    if ui.button(tr("Try Again")).clicked() {
                        commands.push(Command::Refresh);
                    }
                    if ui.button(tr("Back")).clicked() {
                        commands.push(Command::Back);
                    }
                });
            }
            crate::states::skeleton_rows(ui, list_row(ui.ctx()));
            return commands;
        }
        let view = tab.view;
        // The photos view says by itself that there are none, and shows the folders.
        let photos = view == ViewMode::Photos && !tab.shown().is_empty();
        let empty =
            !photos && tab.visible.is_empty() && tab.loading.is_none() && tab.search.as_ref().is_none_or(|s| s.done);
        if empty {
            let lacks_tool = |s: &crate::tab::Search| {
                ferret_core::query::Query::parse(&s.query).needs_ffprobe() && !ferret_core::media::has_tool("ffprobe")
            };
            let (icon, msg, hint) = if tab.search.as_ref().is_some_and(lacks_tool) {
                (
                    "search-x",
                    tr("No matches"),
                    tr("To know how long sounds and videos are, install FFmpeg (ffprobe)."),
                )
            } else if tab.search.is_some() {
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
            ViewMode::Photos => self.photos_view(ui, &mut commands),
        }
        if view != ViewMode::Map {
            self.selection_chip_ui(ui, area);
        }
        commands
    }

    /// The click/right-click target behind a view's rows: the whole remaining area.
    fn background_area(&mut self, ui: &mut egui::Ui, id: &str, label: &str) -> egui::Response {
        let rect = ui.available_rect_before_wrap();
        let bg = ui.interact(rect, ui.scope_id().with(id), Sense::click_and_drag());
        crate::app::suppress_pointing_hand(ui.ctx(), bg.id);
        bg.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        // One more click that misses does not lose what was being gathered.
        if bg.clicked() && ui.input(|i| i.modifiers.is_none()) {
            self.tab_mut().selected.clear();
        }
        if bg.drag_started_by(egui::PointerButton::Primary) {
            self.start_marquee(ui);
        }
        bg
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
        // Of a right click that opens no menu: what the row under the pointer made of it.
        let at = ui.input(|i| {
            let released = i.pointer.button_released(egui::PointerButton::Secondary);
            i.pointer.latest_pos().filter(|_| released)
        });
        if let Some(at) = at.filter(|at| response.rect.contains(*at)) {
            log::debug!(
                target: "ferret_app::dnd",
                "right click on row {row}: hovered {}, clicked {}, uncovered {}, enabled {}, on top {:?}, row in {:?}, popup {}",
                response.hovered(),
                response.secondary_clicked(),
                ui.rect_contains_pointer(response.rect),
                response.enabled(),
                ui.ctx().layer_id_at(at),
                ui.layer_id(),
                egui::Popup::is_any_open(ui.ctx()),
            );
        }
        if response.clicked() {
            self.tab_mut().click(row, mods.command, mods.shift || mods.alt);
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
        if response.drag_started_by(egui::PointerButton::Primary) && self.marquee.is_none() {
            self.start_item_drag(ui.ctx(), &entry.path, false);
        }
        if response.drag_started_by(egui::PointerButton::Secondary) && self.marquee.is_none() {
            self.start_item_drag(ui.ctx(), &entry.path, true);
        }
        self.item_menu(response, entry, commands);
        if entry.is_dir() && response.hovered() {
            self.peek_over(ui, &entry.path);
        }
    }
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
            // Alone it is not the drive, but the folder last used in it.
            std::path::Component::Prefix(_) => continue,
            std::path::Component::RootDir => ferret_core::places::folder_name(&acc),
            other => other.as_os_str().to_string_lossy().into_owned(),
        };
        out.push((label, acc.clone()));
    }
    out
}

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

/// Tells a screen reader of a file, or of another row. That it is selected, and not that it is checked, which is
/// what egui says of all that can be on or off.
pub(crate) fn tell_item(response: &egui::Response, selected: bool, name: &str) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, name));
    response
        .ctx
        .accesskit_node_builder(response.id, |node| node.set_selected(selected));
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

    #[cfg(windows)]
    #[test]
    fn a_drive_is_one_crumb() {
        let crumbs = breadcrumbs(Path::new(r"C:\Windows\Fonts"));
        let labels: Vec<_> = crumbs.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["C:", "Windows", "Fonts"]);
        assert_eq!(crumbs[0].1, PathBuf::from(r"C:\"));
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
