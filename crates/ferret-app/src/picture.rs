//! How a picture is shown wherever Ferret shows one: centered, whole, and with the wheel
//! and the hand to look closer. Pages of a document go one under another.
use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, CursorIcon, Rect, Sense, Stroke, TextureHandle, Vec2, style::ScrollAnimation, vec2};
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::time::Duration;

pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 8.0;
/// Between two pages.
pub(crate) const GAP: f32 = 12.0;

/// How much a picture shrinks to be seen whole in `room`. A small one keeps its size.
pub fn fit(size: Vec2, room: Vec2) -> f32 {
    if size.x <= 0.0 || size.y <= 0.0 {
        return 1.0;
    }
    (room.x / size.x).min(room.y / size.y).clamp(0.0, 1.0)
}

/// The sizes that the buttons and keys go through.
const STEPS: [f32; 16] = [
    0.25, 0.33, 0.5, 0.67, 0.8, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0,
];

/// The next size, larger or smaller.
pub(crate) fn step(zoom: f32, larger: bool) -> f32 {
    if larger {
        let next = STEPS.iter().find(|s| **s > zoom * 1.01);
        next.copied().unwrap_or(MAX_ZOOM)
    } else {
        let next = STEPS.iter().rev().find(|s| **s < zoom * 0.99);
        next.copied().unwrap_or(MIN_ZOOM)
    }
}

/// How the pages were drawn the last time, to change their size without losing the place.
#[derive(Clone, Default)]
pub(crate) struct Stage {
    /// What is seen of them, on screen.
    view: Option<Rect>,
    offset: Vec2,
    zoom: f32,
    /// The widest one.
    pub(crate) wide: f32,
    /// All of them, with what is between them.
    pub(crate) high: f32,
    /// The size of the page being read.
    pub(crate) page: Vec2,
    /// Of every page on screen: where it ends, and how much of what is over it stays as it
    /// is when the pages grow.
    pub(crate) seen: Vec<(f32, f32)>,
    /// The same, of the whole document.
    pub(crate) fixed: f32,
    /// The page that was gone to. It is the one being read until the user moves, also when
    /// it is so small that the next ones are in the middle.
    pub(crate) landed: Option<usize>,
}

impl Stage {
    /// Whether the user has moved from the page that was gone to.
    pub(crate) fn moved(&mut self, ui: &egui::Ui, total: usize) {
        let view = ui.clip_rect();
        let moved = ui.input(|i| {
            let pressed = i.pointer.any_down() && i.pointer.interact_pos().is_some_and(|p| view.contains(p));
            pressed || i.smooth_scroll_delta != Vec2::ZERO || i.zoom_delta() != 1.0
        });
        if moved || self.landed.is_some_and(|page| page >= total) {
            self.landed = None;
        }
    }

    /// How far to scroll so that what is `at` a point of the view stays there with pages `by`
    /// times larger.
    fn anchored(&self, view: Vec2, at: Vec2, by: f32) -> Vec2 {
        let point = self.offset + at;
        let page = self.seen.iter().find(|(end, _)| point.y < *end).or(self.seen.last());
        let fixed = page.map_or(0.0, |(_, fixed)| *fixed).min(point.y);
        let y = fixed + (point.y - fixed) * by;
        // The pages are in the middle of what is wider, they or the view.
        let whole = |by: f32| view.x.max(self.wide * by);
        let x = whole(by) / 2.0 + (point.x - whole(1.0) / 2.0) * by;
        let high = self.fixed + (self.high - self.fixed) * by;
        let most = (vec2(whole(by), high) - view).max(Vec2::ZERO);
        (vec2(x, y) - at).clamp(Vec2::ZERO, most)
    }
}

/// How large the pages are kept when the window changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Width,
    Page,
}

/// Around the pages at full window.
const MARGIN: f32 = 16.0;

/// Leaves a height at the top of the view. At once: an animation would go on moving the pages
/// while they change their size.
pub(crate) fn go_to(ui: &egui::Ui, y: f32) {
    let by = vec2(0.0, ui.clip_rect().top() - y);
    ui.scroll_with_delta_animation(by, ScrollAnimation::none());
}

/// Dragging moves what does not fit. For something of `rect` inside a scroll area.
pub(crate) fn drag(ui: &mut egui::Ui, resp: &egui::Response, rect: Rect) {
    let view = ui.clip_rect();
    if rect.width() > view.width() + 1.0 || rect.height() > view.height() + 1.0 {
        if resp.dragged() {
            ui.scroll_with_delta_animation(resp.drag_delta(), ScrollAnimation::none());
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }
}

/// The squares behind a picture that can be seen through.
fn squares(ui: &egui::Ui, rect: Rect) {
    const SIDE: f32 = 8.0;
    let dark = ui.visuals().dark_mode;
    let (one, other) = if dark { (48, 62) } else { (255, 226) };
    let painter = ui.painter();
    painter.rect_filled(rect, 0, Color32::from_gray(one));
    let seen = rect.intersect(ui.clip_rect());
    if !seen.is_positive() {
        return;
    }
    let first = ((seen.min - rect.min) / SIDE).floor();
    let last = ((seen.max - rect.min) / SIDE).ceil();
    for y in first.y as i32..last.y as i32 {
        for x in (first.x as i32..last.x as i32).filter(|x| (x + y) % 2 == 1) {
            let at = rect.min + vec2(x as f32, y as f32) * SIDE;
            let square = Rect::from_min_size(at, Vec2::splat(SIDE)).intersect(rect);
            painter.rect_filled(square, 0, Color32::from_gray(other));
        }
    }
}

/// One picture in the middle of `room`. The answer says when it is double-clicked.
pub fn show(
    ui: &mut egui::Ui,
    tex: &TextureHandle,
    name: &str,
    room: Vec2,
    zoom: &mut f32,
    clear: bool,
) -> egui::Response {
    let whole = tex.resolution_vec2() * fit(tex.resolution_vec2(), room);
    // The wheel with Ctrl, or two fingers, zooms where the pointer is.
    let (view, start, before) = (ui.clip_rect(), ui.cursor().min, whole * *zoom);
    let pinch = ui.input(egui::InputState::zoom_delta);
    let pointer = ui.ctx().pointer_latest_pos();
    let over = Rect::from_min_size(start, before.max(room)).intersect(view);
    let at = pointer.filter(|at| pinch != 1.0 && over.contains(*at) && ui.rect_contains_pointer(over));
    if at.is_some() {
        *zoom = (*zoom * pinch).clamp(MIN_ZOOM, MAX_ZOOM);
    }
    let size = whole * *zoom;
    let (area, resp) = ui.allocate_exact_size(size.max(room), Sense::click_and_drag());
    let mut rect = Rect::from_center_size(area.center(), size);
    if let Some(at) = at {
        let old = Rect::from_center_size(start + before.max(room) / 2.0, before);
        let point = rect.min + (at - old.min) * (size.x / before.x.max(1.0));
        let scrolled = view.min - start;
        let most = (area.size() - view.size()).max(Vec2::ZERO);
        // It is drawn already where the scroll will leave it.
        let by = scrolled - (scrolled + (point - at)).clamp(Vec2::ZERO, most);
        rect = rect.translate(by);
        ui.scroll_with_delta_animation(by, ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
    if clear {
        squares(ui, rect);
    }
    ui.painter().image(tex.id(), rect, crisol::FULL_UV, Color32::WHITE);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, name));
    drag(ui, &resp, rect);
    if let Some(keys) = crate::states::moves(ui, &resp) {
        *zoom = if keys.home { 1.0 } else { *zoom * keys.zoom }.clamp(MIN_ZOOM, MAX_ZOOM);
        if keys.by != Vec2::ZERO {
            ui.scroll_with_delta_animation(keys.by * -60.0, ScrollAnimation::none());
        }
    }
    resp
}

/// Where a document is being read.
pub struct Pages<'a> {
    /// The page in the middle.
    pub current: &'a mut usize,
    /// Go to this one.
    pub go: &'a mut Option<usize>,
    pub zoom: f32,
    /// As wide as a page is at its size.
    pub room: f32,
    /// Over the first page.
    pub top: f32,
    pub(crate) stage: &'a mut Stage,
    /// All those of the document, when only the first ones are shown.
    pub total: usize,
}

/// The pages of a document, one under another and as wide as they fit. The answer is the
/// one that is double-clicked, if any.
pub fn show_pages(ui: &mut egui::Ui, pages: &[Frame], at: Pages<'_>) -> bool {
    let Pages {
        current,
        go,
        zoom,
        room: base,
        top,
        stage,
        total,
    } = at;
    let room = ui.available_width();
    let origin = ui.cursor().min.y;
    let mut fixed = top;
    let view = ui.clip_rect();
    stage.moved(ui, pages.len());
    let mut opened = false;
    let mut nearest = f32::INFINITY;
    let whole = ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(top);
        for (i, (tex, _, label)) in pages.iter().enumerate() {
            let size = tex.resolution_vec2() * (base / tex.resolution_vec2().x.max(1.0)).min(1.0) * zoom;
            let (area, resp) = ui.allocate_exact_size(vec2(size.x.max(room), size.y), Sense::click_and_drag());
            let rect = Rect::from_center_size(area.center(), size);
            if ui.is_rect_visible(rect) {
                ui.painter().image(tex.id(), rect, crisol::FULL_UV, Color32::WHITE);
                let line = Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
                ui.painter().rect_stroke(rect, 0, line, egui::StrokeKind::Outside);
            }
            let page = trf!("Page {x} of {total}", x = i + 1, total = total);
            let name = label.as_deref().filter(|l| *l != page);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, name.unwrap_or(&page)));
            if resp.has_focus() {
                crate::states::paint_focus_ring(ui, rect, 2);
            }
            opened |= resp.double_clicked();
            stage.wide = stage.wide.max(size.x);
            stage.seen.push((rect.bottom() - origin, fixed));
            if *go == Some(i) {
                go_to(ui, rect.top() - top);
                *current = i;
                stage.page = size;
                stage.landed = Some(i);
            } else if go.is_none() && stage.landed.is_some() {
                if stage.landed == Some(i) {
                    *current = i;
                    stage.page = size;
                }
            } else if go.is_none() {
                // The page being read is the one that crosses the middle.
                let away = (view.center().y - view.center().y.clamp(rect.top(), rect.bottom())).abs();
                if away < nearest {
                    nearest = away;
                    *current = i;
                    stage.page = size;
                }
            }
            if let Some(name) = name {
                ui.add_space(4.0);
                ui.vertical_centered(|ui| ui.weak(name));
            }
            ui.add_space(GAP);
            fixed += ui.cursor().min.y - rect.bottom();
        }
        if total > pages.len() {
            let text = trf!(
                "Only the first {n} of {total} pages are shown.",
                n = pages.len(),
                total = total
            );
            ui.vertical_centered(|ui| ui.weak(text));
        }
    });
    if go.take().is_some() {
        ui.ctx().request_repaint();
    }
    let rect = whole.response.rect;
    stage.high = rect.height();
    stage.fixed = fixed;
    let over = ui.interact(rect, ui.scope_id().with("pages"), Sense::drag());
    drag(ui, &over, rect);
    opened
}

/// A picture, the pages of a document or an animation, as a plugin gives them.
pub type Frame = (TextureHandle, u32, Option<String>);

/// What the previewer shows as pictures and how it is being looked at.
pub struct Shown {
    /// Those among the blocks of a plugin, by their place.
    pub(crate) inline: std::collections::BTreeMap<u32, egui::TextureHandle>,
    pub pictures: Vec<Frame>,
    /// A 3D model, instead of pictures.
    pub solid: Option<crate::solid::Solid>,
    /// A document whose pages are drawn when they are seen, instead of pictures.
    pub lazy: Option<crate::lazy_pages::LazyPages>,
    /// The picture on screen: the page being read, or that of this moment.
    pub current: usize,
    /// The page to go to.
    go: Option<usize>,
    /// The pages of the whole document.
    pub total: usize,
    pub zoom: f32,
    pub paused: bool,
    started: f64,
    stage: Stage,
    /// The pages being put in another order.
    pub arrange: Option<crate::arrange::Arrange>,
    /// The headings of the document, with their pages from 1.
    pub(crate) outline: std::sync::Arc<Vec<ferret_plugins::OutlineItem>>,
    /// The form over the pages.
    pub fill: Option<crate::fill::Filling>,
    /// The pages are at full window, where they have a size of their own.
    full: bool,
    /// The size in the other place.
    other_zoom: f32,
    /// The size follows the window: in which one it was worked out, and what it was.
    fit: Option<(Fit, Vec2, f32)>,
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            pictures: Vec::new(),
            inline: Default::default(),
            solid: None,
            lazy: None,
            current: 0,
            go: None,
            total: 0,
            zoom: 1.0,
            paused: false,
            started: 0.0,
            stage: Stage::default(),
            arrange: None,
            fill: None,
            outline: Default::default(),
            full: false,
            other_zoom: 1.0,
            fit: None,
        }
    }
}

impl Shown {
    pub(crate) fn start(&mut self, pictures: Vec<Frame>, total: Option<u32>, now: f64) {
        self.total = pictures.len().max(total.unwrap_or(0) as usize);
        self.pictures = pictures;
        self.started = now;
    }

    /// The pages of a document: many pictures that do not move.
    pub fn pages(&self) -> usize {
        if let Some(lazy) = &self.lazy {
            return lazy.len();
        }
        let still = self.pictures.iter().all(|(_, delay, _)| *delay == 0);
        if still && self.pictures.len() > 1 {
            self.pictures.len()
        } else {
            0
        }
    }

    pub(crate) fn has_frames(&self) -> bool {
        !self.pictures.is_empty() || self.solid.is_some() || self.lazy.is_some()
    }

    pub(crate) fn is_animated(&self) -> bool {
        self.pictures.len() > 1 && self.pages() == 0
    }

    /// A document that is read page by page.
    pub(crate) fn start_lazy(&mut self, lazy: crate::lazy_pages::LazyPages) {
        self.total = lazy.len();
        self.lazy = Some(lazy);
    }

    /// After a change in its controls: as large as it was, and at the same page when it still
    /// has as many.
    pub(crate) fn go_on_from(&mut self, before: Self) {
        self.zoom = before.zoom;
        self.other_zoom = before.other_zoom;
        self.full = before.full;
        self.fit = before.fit;
        if self.pages() > 0 && self.total == before.total {
            self.turn_to(before.current);
            // Also after a copy is saved, when the folder is read again.
            self.arrange = before.arrange;
            if let (Some(fill), Some(before)) = (&mut self.fill, before.fill) {
                fill.go_on_from(before);
            }
        }
    }

    /// Goes to a page of the document.
    pub fn turn_to(&mut self, page: usize) {
        self.go = Some(page.min(self.pages().saturating_sub(1)));
    }

    /// Before the pages are drawn inside `scroll`, in the panel or at full window: their size,
    /// and where they are. [`Self::end_scroll`] goes after.
    pub(crate) fn begin_scroll(&mut self, ui: &mut egui::Ui, full: bool, scroll: egui::ScrollArea) -> egui::ScrollArea {
        if self.full != full {
            // It goes on at the same page. At the beginning, several small ones are seen and
            // the one in the middle is not the first.
            let page = if self.stage.view.is_some() && self.stage.offset.y <= 0.0 {
                0
            } else {
                self.current
            };
            self.full = full;
            std::mem::swap(&mut self.zoom, &mut self.other_zoom);
            self.stage = Stage::default();
            self.fit = None;
            self.go = self.go.or(Some(page));
        }
        match self.aim(ui) {
            Some(offset) => {
                // The end is that of the pages as they were, and it would bounce there.
                ui.spacing_mut().scroll.kinetic.rubber_band = false;
                scroll.scroll_offset(offset)
            }
            None => scroll,
        }
    }

    pub(crate) fn end_scroll(&mut self, view: Rect, state: egui::scroll_area::State) {
        self.stage.view = Some(view);
        self.stage.offset = state.clamped_offset();
    }

    /// The size of the pages for this frame, and how far to scroll if it has changed.
    fn aim(&mut self, ui: &egui::Ui) -> Option<Vec2> {
        let view = self.stage.view?;
        let mut at = view.size() / 2.0;
        let pinch = ui.input(egui::InputState::zoom_delta);
        if (pinch - 1.0).abs() > f32::EPSILON
            && ui.rect_contains_pointer(view)
            && let Some(pointer) = ui.ctx().pointer_latest_pos()
        {
            self.zoom = (self.zoom * pinch).clamp(MIN_ZOOM, MAX_ZOOM);
            at = pointer - view.min;
        }
        let drawn = self.stage.zoom;
        if let Some((fit, room, zoom)) = self.fit {
            if room == Vec2::ZERO || (room != view.size() && zoom == self.zoom) {
                let margin = if self.full { MARGIN * 2.0 } else { 0.0 };
                let by = vec2(view.width() - margin, view.height() - margin)
                    / vec2(self.stage.wide.max(1.0), self.stage.page.y.max(1.0));
                let by = match fit {
                    Fit::Width => by.x,
                    Fit::Page => by.y.min((view.width() - margin) / self.stage.page.x.max(1.0)),
                };
                self.zoom = (drawn * by).clamp(MIN_ZOOM, MAX_ZOOM);
                self.fit = Some((fit, view.size(), self.zoom));
                if fit == Fit::Page {
                    self.go = self.go.or(Some(self.current));
                }
            } else if zoom != self.zoom {
                self.fit = None;
            }
        }
        if drawn <= 0.0 || self.zoom == drawn {
            return None;
        }
        ui.ctx().request_repaint();
        Some(self.stage.anchored(view.size(), at, self.zoom / drawn))
    }

    /// Makes the pages as large as the window lets.
    pub fn fit_to(&mut self, fit: Fit) {
        self.fit = Some((fit, Vec2::ZERO, self.zoom));
    }

    pub(crate) fn is_wider_than(&self, width: f32) -> bool {
        self.stage.wide > width
    }

    /// What was asked for, while it is so.
    pub fn fitted(&self) -> Option<Fit> {
        self.fit.map(|(fit, ..)| fit)
    }

    /// Down or up with the keys: a part of a page that does not fit, or the next one.
    pub(crate) fn read_on(&mut self, down: bool) -> Option<f32> {
        let view = self.stage.view?;
        if self.stage.page.y > view.height() {
            self.stage.landed = None;
            return Some(if down { -120.0 } else { 120.0 });
        }
        let page = self.current;
        self.turn_to(if down { page + 1 } else { page.saturating_sub(1) });
        None
    }

    /// The pages as [`show_pages`] draws them; true when one is double-clicked.
    fn ui_pages(&mut self, ui: &mut egui::Ui) -> bool {
        // At full window, as wide as a sheet is comfortable to read.
        let (room, top) = if self.full {
            ((ui.available_width() - MARGIN * 2.0).clamp(1.0, 1000.0), MARGIN)
        } else {
            (ui.available_width(), 0.0)
        };
        self.stage = Stage {
            view: self.stage.view,
            offset: self.stage.offset,
            landed: self.stage.landed,
            zoom: self.zoom,
            ..Default::default()
        };
        let at = Pages {
            current: &mut self.current,
            go: &mut self.go,
            zoom: self.zoom,
            room,
            top,
            stage: &mut self.stage,
            total: self.total,
        };
        match &mut self.lazy {
            Some(lazy) => {
                let opened = lazy.show(ui, at);
                if let Some(fill) = self.fill.as_mut().filter(|_| self.full) {
                    fill.show(ui, &lazy.placed);
                }
                opened
            }
            None => show_pages(ui, &self.pictures, at),
        }
    }

    /// The pages are being put in order, on screen.
    pub(crate) fn arranging(&mut self) -> Option<(&mut crate::arrange::Arrange, &mut crate::lazy_pages::LazyPages)> {
        let arrange = self.arrange.as_mut().filter(|a| a.open)?;
        Some((arrange, self.lazy.as_mut()?))
    }

    /// Starts to put them in order, or goes on.
    pub fn start_arranging(&mut self) {
        let pages = self.pages();
        self.arrange
            .get_or_insert_with(|| crate::arrange::Arrange::new(pages))
            .open = true;
    }

    /// The pages at full window. `keys` is how far the keyboard has moved them.
    pub(crate) fn ui_full(&mut self, ui: &mut egui::Ui, keys: Vec2) {
        let scroll = egui::ScrollArea::both()
            .id_salt("lightbox-pages")
            .auto_shrink([false, false]);
        let out = self.begin_scroll(ui, true, scroll).show(ui, |ui| {
            if self.ui_pages(ui) {
                // A double click: all of it, or as wide as it can be.
                let all = self.fitted() == Some(Fit::Page);
                self.fit_to(if all { Fit::Width } else { Fit::Page });
                ui.ctx().request_repaint();
            }
            if keys != Vec2::ZERO {
                ui.scroll_with_delta(keys);
            }
        });
        self.end_scroll(out.inner_rect, out.state);
    }

    /// Larger, the size as it is, and smaller: for a row that goes from the right.
    pub(crate) fn ui_zoom(&mut self, ui: &mut egui::Ui, icons: &mut crisol::Icons) {
        if let Some(zoom) = zoom_buttons(ui, icons, self.zoom) {
            self.zoom = zoom;
        }
    }

    /// As wide as the window, and a whole page in it.
    pub(crate) fn ui_fit(&mut self, ui: &mut egui::Ui, icons: &mut crisol::Icons) {
        for (fit, icon, name) in [
            (Fit::Page, "maximize", tr("Fit the page (F)")),
            (Fit::Width, "move-horizontal", tr("Fit the width (W)")),
        ] {
            let button = IconButton::new(icon, name).active(self.fitted() == Some(fit));
            if button.show(ui, icons).clicked() {
                self.fit_to(fit);
            }
        }
    }

    /// Previous, the page being read, and next.
    pub(crate) fn ui_page_bar(&mut self, ui: &mut egui::Ui, icons: &mut crisol::Icons) {
        let (now, count, total) = (self.current, self.pages(), self.total);
        if IconButton::new("chevron-up", tr("Previous page"))
            .show(ui, icons)
            .clicked()
        {
            self.turn_to(now.saturating_sub(1));
        }
        let whole = trf!("Page {x} of {total}", x = now + 1, total = total);
        let font = egui::TextStyle::Body.resolve(ui.style());
        let long = ui.fonts_mut(|f| f.layout_no_wrap(whole.clone(), font, Color32::WHITE).size().x);
        // Next to it go the next page, the contents and the size.
        let others = if self.outline.is_empty() { 150.0 } else { 186.0 };
        if ui.available_width() < long + others {
            ui.label(format!("{} / {total}", now + 1)).on_hover_text(whole);
        } else {
            ui.label(whole);
        }
        if IconButton::new("chevron-down", tr("Next page"))
            .show(ui, icons)
            .clicked()
            && now + 1 < count
        {
            self.turn_to(now + 1);
        }
        let outline = self.outline.clone();
        if let Some(page) = crate::contents::menu(ui, icons, &outline, Some(now as u32 + 1)) {
            self.turn_to(page as usize - 1);
        }
    }

    /// Moves an animation to the picture of this moment.
    pub(crate) fn animate(&mut self, ctx: &egui::Context, still: bool) {
        if !self.is_animated() || still || self.paused {
            return;
        }
        let long = |t: &Frame| u64::from(t.1.max(16));
        let total: u64 = self.pictures.iter().map(long).sum();
        let elapsed = ((ctx.input(|i| i.time) - self.started).max(0.0) * 1000.0) as u64 % total;
        let mut end = 0;
        for (i, t) in self.pictures.iter().enumerate() {
            end += long(t);
            if elapsed < end {
                self.current = i;
                ctx.request_repaint_after(Duration::from_millis(end - elapsed));
                break;
            }
        }
    }

    /// The picture or pages of a plugin; true when double-clicked. With text under it, it
    /// leaves room for the text.
    pub(crate) fn ui_frames(
        &mut self,
        ui: &mut egui::Ui,
        more: bool,
        still: bool,
        around: crate::solid::Around<'_>,
    ) -> bool {
        if let Some(solid) = &mut self.solid {
            let mut room = ui.available_size();
            if more {
                room.y = (room.y * 0.6).max(160.0).min(room.x);
            } else {
                room.y -= 24.0;
            }
            let opened = solid.show(ui, room, &mut self.zoom, around);
            let hint = tr("Drag to turn · wheel to zoom · right button to move");
            let size = crate::fonts::size(ui.ctx(), 11.0);
            ui.add_space(2.0);
            ui.vertical_centered(|ui| ui.weak(egui::RichText::new(hint).size(size)));
            ui.add_space(6.0);
            return opened;
        }
        if self.pages() > 0 {
            return self.ui_pages(ui);
        }
        self.animate(ui.ctx(), still);
        let index = self.current.min(self.pictures.len().saturating_sub(1));
        let Some((tex, _, label)) = self.pictures.get(index) else {
            return false;
        };
        let mut room = ui.available_size();
        let caption = label.as_deref().filter(|l| !l.is_empty());
        if more {
            room.y = (room.y * 0.6).max(160.0);
            let whole = tex.resolution_vec2() * fit(tex.resolution_vec2(), room);
            room.y = room.y.min(whole.y);
        } else if caption.is_some() {
            room.y -= 24.0;
        }
        let name = caption.unwrap_or(tr("Picture"));
        let opened = show(ui, tex, name, room, &mut self.zoom, false).double_clicked();
        if let Some(text) = caption {
            ui.add_space(4.0);
            ui.vertical_centered(|ui| ui.weak(text));
        }
        if more {
            ui.add_space(8.0);
        }
        opened
    }
}

/// Larger, the size as it is, and smaller, from the right; the answer is the size asked for.
pub(crate) fn zoom_buttons(ui: &mut egui::Ui, icons: &mut crisol::Icons, zoom: f32) -> Option<f32> {
    let mut to = None;
    if IconButton::new("zoom-in", tr("Zoom in")).show(ui, icons).clicked() {
        to = Some(step(zoom, true));
    }
    let now = format!("{}%", (zoom * 100.0).round() as u32);
    let button = Button::new(&now).size(Size::Sm).variant(ButtonVariant::Ghost);
    if button.show(ui).on_hover_text(tr("Back to 100%")).clicked() {
        to = Some(1.0);
    }
    if IconButton::new("zoom-out", tr("Zoom out")).show(ui, icons).clicked() {
        to = Some(step(zoom, false));
    }
    to
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_go_through_round_sizes() {
        assert_eq!(step(1.0, true), 1.25);
        assert_eq!(step(1.1, false), 1.0);
        assert_eq!(step(MAX_ZOOM, true), MAX_ZOOM);
        assert_eq!(step(MIN_ZOOM, false), MIN_ZOOM);
    }

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        // Two pages of 400 x 600, with 16 over the first one and 12 after each.
        let stage = |zoom: f32, offset| Stage {
            offset,
            wide: 400.0 * zoom,
            high: 40.0 + 1200.0 * zoom,
            fixed: 40.0,
            seen: vec![(16.0 + 600.0 * zoom, 16.0), (28.0 + 1200.0 * zoom, 28.0)],
            ..Default::default()
        };
        let view = vec2(1000.0, 500.0);
        // The point of the second page that is at `at`, as a part of the page.
        let part = |zoom: f32, offset: Vec2, at: Vec2| {
            let wide = view.x.max(400.0 * zoom);
            let point = offset + at - vec2(wide / 2.0 - 200.0 * zoom, 28.0 + 600.0 * zoom);
            point / vec2(400.0 * zoom, 600.0 * zoom)
        };
        let (at, first) = (vec2(560.0, 300.0), vec2(0.0, 500.0));
        // From narrower than the view to wider.
        let offset = stage(1.0, first).anchored(view, at, 4.0);
        assert!((part(1.0, first, at) - part(4.0, offset, at)).length() < 0.001);
        let back = stage(4.0, offset).anchored(view, at, 0.25);
        assert!((back - first).length() < 0.1, "{back:?}");
        // At the beginning there is nothing before to show.
        assert_eq!(
            stage(1.0, Vec2::ZERO).anchored(view, vec2(500.0, 400.0), 0.5),
            Vec2::ZERO
        );
    }

    #[test]
    fn whole_and_never_larger() {
        assert_eq!(fit(vec2(400.0, 100.0), vec2(200.0, 200.0)), 0.5);
        assert_eq!(fit(vec2(100.0, 800.0), vec2(200.0, 200.0)), 0.25);
        assert_eq!(fit(vec2(16.0, 16.0), vec2(200.0, 200.0)), 1.0);
        assert_eq!(fit(vec2(0.0, 0.0), vec2(200.0, 200.0)), 1.0);
    }
}
