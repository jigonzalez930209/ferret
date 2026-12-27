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

/// Ctrl + wheel (or two fingers) zooms where the pointer is, and dragging moves what does
/// not fit. For something of `rect` inside a scroll area.
pub(crate) fn hand(ui: &mut egui::Ui, resp: &egui::Response, rect: Rect, zoom: &mut f32) {
    let pinch = ui.input(egui::InputState::zoom_delta);
    if (pinch - 1.0).abs() > f32::EPSILON
        && let Some(at) = resp.hover_pos()
    {
        let before = *zoom;
        *zoom = (*zoom * pinch).clamp(MIN_ZOOM, MAX_ZOOM);
        let by = *zoom / before - 1.0;
        ui.scroll_with_delta_animation(-(at - rect.min) * by, ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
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
    let size = tex.resolution_vec2() * fit(tex.resolution_vec2(), room) * *zoom;
    let (area, resp) = ui.allocate_exact_size(size.max(room), Sense::click_and_drag());
    let rect = Rect::from_center_size(area.center(), size);
    if clear {
        squares(ui, rect);
    }
    ui.painter().image(tex.id(), rect, crisol::FULL_UV, Color32::WHITE);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, name));
    hand(ui, &resp, rect, zoom);
    resp
}

/// Where a document is being read.
pub struct Pages<'a> {
    /// The page in the middle.
    pub current: &'a mut usize,
    /// Go to this one.
    pub go: &'a mut Option<usize>,
    pub zoom: &'a mut f32,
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
        total,
    } = at;
    let room = ui.available_width();
    let view = ui.clip_rect();
    let mut opened = false;
    let mut nearest = f32::INFINITY;
    let whole = ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, (tex, _, label)) in pages.iter().enumerate() {
            let size = tex.resolution_vec2() * (room / tex.resolution_vec2().x.max(1.0)).min(1.0) * *zoom;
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
            opened |= resp.double_clicked();
            if *go == Some(i) {
                ui.scroll_to_rect(rect, Some(egui::Align::Min));
                *current = i;
            } else if go.is_none() {
                // The page being read is the one that crosses the middle.
                let away = (view.center().y - view.center().y.clamp(rect.top(), rect.bottom())).abs();
                if away < nearest {
                    nearest = away;
                    *current = i;
                }
            }
            if let Some(name) = name {
                ui.add_space(4.0);
                ui.vertical_centered(|ui| ui.weak(name));
            }
            ui.add_space(GAP);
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
    let over = ui.interact(rect, ui.scope_id().with("pages"), Sense::drag());
    hand(ui, &over, rect, zoom);
    opened
}

/// A picture, the pages of a document or an animation, as a plugin gives them.
pub type Frame = (TextureHandle, u32, Option<String>);

/// What the previewer shows as pictures and how it is being looked at.
pub struct Shown {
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
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            pictures: Vec::new(),
            solid: None,
            lazy: None,
            current: 0,
            go: None,
            total: 0,
            zoom: 1.0,
            paused: false,
            started: 0.0,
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
    pub(crate) fn go_on_from(&mut self, before: &Self) {
        self.zoom = before.zoom;
        if self.pages() > 0 && self.total == before.total {
            self.turn_to(before.current);
        }
    }

    /// Goes to a page of the document.
    pub fn turn_to(&mut self, page: usize) {
        self.go = Some(page.min(self.pages().saturating_sub(1)));
    }

    /// The pages as [`show_pages`] draws them; true when one is double-clicked.
    pub(crate) fn ui_pages(&mut self, ui: &mut egui::Ui) -> bool {
        if let Some(lazy) = &mut self.lazy {
            return lazy.show(ui, &mut self.current, &mut self.go, &mut self.zoom);
        }
        let total = self.total;
        let at = Pages {
            current: &mut self.current,
            go: &mut self.go,
            zoom: &mut self.zoom,
            total,
        };
        show_pages(ui, &self.pictures, at)
    }

    /// Larger, the size as it is, and smaller: for a row that goes from the right.
    pub(crate) fn ui_zoom(&mut self, ui: &mut egui::Ui) {
        let now = format!("{}%", (self.zoom * 100.0).round() as u32);
        let to = [("+", self.zoom + 0.25), (now.as_str(), 1.0), ("-", self.zoom - 0.25)];
        for (text, zoom) in to {
            let button = Button::new(text).size(Size::Sm).variant(ButtonVariant::Ghost);
            if button.show(ui).clicked() {
                self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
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
        ui.label(trf!("Page {x} of {total}", x = now + 1, total = total));
        if IconButton::new("chevron-down", tr("Next page"))
            .show(ui, icons)
            .clicked()
            && now + 1 < count
        {
            self.turn_to(now + 1);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_and_never_larger() {
        assert_eq!(fit(vec2(400.0, 100.0), vec2(200.0, 200.0)), 0.5);
        assert_eq!(fit(vec2(100.0, 800.0), vec2(200.0, 200.0)), 0.25);
        assert_eq!(fit(vec2(16.0, 16.0), vec2(200.0, 200.0)), 1.0);
        assert_eq!(fit(vec2(0.0, 0.0), vec2(200.0, 200.0)), 1.0);
    }
}
