//! The frame of the help windows: a top bar with an icon, a title and a line under it, the
//! content, and a strip with the buttons at the bottom.
use crisol::egui::{self, Color32, CornerRadius, Margin, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use crisol::theme::{self, Theme};
use ferret_core::i18n::tr;

use crate::app::App;

pub(crate) struct Sheet<'a> {
    id: &'a str,
    icon: &'a str,
    title: &'a str,
    subtitle: &'a str,
    color: Option<Color32>,
    width: f32,
}

impl<'a> Sheet<'a> {
    pub fn new(id: &'a str, icon: &'a str, title: &'a str) -> Self {
        Self {
            id,
            icon,
            title,
            subtitle: "",
            color: None,
            width: 520.0,
        }
    }

    pub fn subtitle(mut self, subtitle: &'a str) -> Self {
        self.subtitle = subtitle;
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
}

/// How much larger than normal the letters are.
pub(crate) fn scale(ctx: &egui::Context) -> f32 {
    crisol::style::get(ctx).text_scale().max(1.0)
}

/// Height left for the content of a sheet, up to `most`.
pub(crate) fn room(ctx: &egui::Context, most: f32) -> f32 {
    (ctx.content_rect().height() - 190.0 * scale(ctx)).clamp(120.0, most * scale(ctx))
}

/// A color as a soft background.
pub(crate) fn tint(color: Color32, amount: f32) -> Color32 {
    color.gamma_multiply(amount)
}

/// An icon in a rounded square of its color.
pub(crate) fn tile(app: &mut App, ui: &Ui, rect: Rect, icon: &str, color: Color32) {
    ui.painter().rect_filled(rect, rect.width() * 0.26, tint(color, 0.18));
    app.icons.paint(ui, icon, rect.center(), rect.width() * 0.56, color);
}

/// Small gray text that wraps.
pub(crate) fn note(ui: &mut Ui, text: &str) {
    let muted = theme::current(ui.ctx()).text_muted;
    let size = crate::fonts::size(ui.ctx(), 12.0);
    ui.add(egui::Label::new(RichText::new(text).color(muted).size(size)).wrap());
}

/// Some options of which one is chosen, side by side in a sunken strip.
pub(crate) fn choices<T: PartialEq + Copy>(ui: &mut Ui, now: Option<T>, options: &[(T, &str)]) -> Option<T> {
    let t = theme::current(ui.ctx());
    let mut chosen = None;
    egui::Frame::new()
        .fill(t.sunken)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(crisol::style::get(ui.ctx()).container())
        .inner_margin(3)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (value, name) in options {
                    if ui.selectable_label(now == Some(*value), *name).clicked() {
                        chosen = Some(*value);
                    }
                }
            });
        });
    chosen
}

/// The keys of a shortcut as keycaps. Screen readers get `keys` whole.
pub(crate) fn keycaps(ui: &mut Ui, keys: &str, color: Color32) -> egui::Response {
    let t = theme::current(ui.ctx());
    let font = crate::fonts::proportional(ui.ctx(), 11.5);
    let parts: Vec<_> = split_keys(keys)
        .into_iter()
        .map(|k| ui.painter().layout_no_wrap(shown_key(&k), font.clone(), color))
        .collect();
    let height = font.size + 7.0;
    let width = |g: &std::sync::Arc<egui::Galley>| (g.size().x + 10.0).max(height);
    let total = parts.iter().map(width).sum::<f32>() + 3.0 * parts.len().saturating_sub(1) as f32;
    let (rect, response) = ui.allocate_exact_size(vec2(total, height), Sense::hover());
    let mut x = rect.left();
    for galley in parts {
        let w = width(&galley);
        let cap = Rect::from_min_size(pos2(x, rect.top()), vec2(w, height));
        ui.painter().rect_filled(cap, 4.0, t.border);
        let face = Rect::from_min_max(cap.min + vec2(1.0, 1.0), cap.max - vec2(1.0, 2.5));
        ui.painter().rect_filled(face, 3.0, t.surface_raised);
        ui.painter().galley(face.center() - galley.size() / 2.0, galley, color);
        x += w + 3.0;
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, keys));
    response
}

/// `Ctrl++` is Ctrl and the plus key; `g h` is one key after the other.
fn split_keys(keys: &str) -> Vec<String> {
    if keys.chars().count() == 1 {
        return vec![keys.to_owned()];
    }
    // `Page Up` is one key.
    if keys.contains(' ') && keys.split(' ').any(|k| k.chars().count() > 1) && !keys.contains('+') {
        return vec![keys.to_owned()];
    }
    let (body, plus) = match keys.strip_suffix("++") {
        Some(body) => (body, true),
        None => (keys, false),
    };
    let mut all: Vec<String> = body
        .split(['+', ' '])
        .filter(|k| !k.is_empty())
        .map(String::from)
        .collect();
    if plus {
        all.push("+".into());
    }
    all
}

fn shown_key(key: &str) -> String {
    match key {
        "Left" | "ArrowLeft" => "←",
        "Right" | "ArrowRight" => "→",
        "Up" | "ArrowUp" => "↑",
        "Down" | "ArrowDown" => "↓",
        "Comma" => ",",
        "Equals" => "=",
        "Minus" => "-",
        "Plus" => "+",
        other => other,
    }
    .to_owned()
}

/// The strip at the bottom of a sheet, with a line over it. Call it last.
pub(crate) fn footer<R>(ui: &mut Ui, body: impl FnOnce(&mut Ui) -> R) -> R {
    let t = theme::current(ui.ctx());
    ui.add_space(12.0);
    let back = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().top();
    ui.add_space(12.0);
    let inner = ui.horizontal(body);
    // The margins of the content are inside the strip.
    let edges = ui.max_rect().x_range();
    let rect = Rect::from_x_y_ranges(
        (edges.min - MARGIN.0)..=(edges.max + MARGIN.0),
        top..=(inner.response.rect.bottom() + MARGIN.1),
    );
    let r = crisol::style::get(ui.ctx()).dialog();
    let radius = CornerRadius { nw: 0, ne: 0, ..r };
    ui.painter().set(
        back,
        egui::Shape::Vec(vec![
            egui::Shape::rect_filled(rect.shrink2(vec2(1.0, 1.0)), radius, bar_color(&t)),
            egui::Shape::hline(rect.x_range(), top, Stroke::new(1.0, t.border)),
        ]),
    );
    inner.inner
}

const MARGIN: (f32, f32) = (18.0, 12.0);

fn bar_color(t: &Theme) -> Color32 {
    t.background.lerp_to_gamma(t.surface, 0.35)
}

impl App {
    /// Shows a sheet while `open` is true; the close mark, Escape and a click outside close it.
    pub(crate) fn sheet<R>(
        &mut self,
        ctx: &egui::Context,
        sheet: Sheet<'_>,
        open: &mut bool,
        body: impl FnOnce(&mut App, &mut Ui) -> R,
    ) -> R {
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique(sheet.id))
            .frame(crisol::dialog_frame(ctx).inner_margin(0))
            .show(ctx, |ui| {
                let width = (sheet.width * scale(ctx)).min((ctx.content_rect().width() - 32.0).max(200.0));
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                close = self.sheet_bar(ui, &sheet);
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(MARGIN.0 as i8, MARGIN.1 as i8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 6.0;
                        body(self, ui)
                    })
                    .inner
            });
        if close || modal.backdrop_response.clicked() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            *open = false;
        }
        modal.inner
    }

    fn sheet_bar(&mut self, ui: &mut Ui, sheet: &Sheet<'_>) -> bool {
        let t = theme::current(ui.ctx());
        let s = scale(ui.ctx());
        let color = sheet.color.unwrap_or(t.accent);
        let (rect, bar) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0 * s), Sense::hover());
        bar.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, sheet.title));
        let r = crisol::style::get(ui.ctx()).dialog();
        let radius = CornerRadius { sw: 0, se: 0, ..r };
        ui.painter()
            .rect_filled(rect.shrink2(vec2(1.0, 1.0)), radius, bar_color(&t));
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, t.border));
        let side = 32.0 * s;
        let icon = Rect::from_center_size(pos2(rect.left() + 16.0 + side / 2.0, rect.center().y), vec2(side, side));
        if sheet.icon == "logo" {
            self.icons.paint(ui, "logo", icon.center(), side, Color32::WHITE);
        } else {
            tile(self, ui, icon, sheet.icon, color);
        }
        let left = icon.right() + 12.0;
        let room = rect.right() - 52.0 - left;
        let title = crate::fonts::one_line(
            ui,
            sheet.title,
            crate::fonts::proportional(ui.ctx(), 15.0),
            t.text,
            room,
        );
        let small = crate::fonts::proportional(ui.ctx(), 11.5);
        let sub = crate::fonts::one_line(ui, sheet.subtitle, small, t.text_muted, room);
        let gap = 2.0;
        let sub_height = if sheet.subtitle.is_empty() {
            0.0
        } else {
            sub.size().y + gap
        };
        let top = rect.center().y - (title.size().y + sub_height) / 2.0;
        let under = top + title.size().y + gap;
        ui.painter().galley(pos2(left, top), title, t.text);
        if sub_height > 0.0 {
            ui.painter().galley(pos2(left, under), sub, t.text_muted);
        }
        let mark = Rect::from_center_size(pos2(rect.right() - 27.0, rect.center().y), vec2(22.0, 22.0));
        // A child of its own, so that the content starts under the bar.
        let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(mark));
        crisol::close_glyph(&mut corner, 14.0, tr("Close"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shortcuts_split_into_keys() {
        assert_eq!(super::split_keys("Ctrl+Shift+T"), ["Ctrl", "Shift", "T"]);
        assert_eq!(super::split_keys("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(super::split_keys("g h"), ["g", "h"]);
        assert_eq!(super::split_keys("+"), ["+"]);
        assert_eq!(super::split_keys("Page Up"), ["Page Up"]);
    }
}
