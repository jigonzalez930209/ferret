//! What is drawn over a picture in the whole window: a ruler for distances and areas, and the
//! texts that a plugin has found in it.
use crisol::components::prelude::*;
use crisol::egui::{self, Align2, Color32, Key, Modifiers, Pos2, Rect, Stroke, pos2, vec2};
use ferret_core::i18n::tr;
use ferret_core::trf;
use ferret_plugins::{Overlay, Scale, TextBox};

/// A click this near the first point closes the shape.
const NEAR: f32 = 10.0;
const MAX_POINTS: usize = 500;

/// The points of a line, as parts of the width and the height of the picture.
#[derive(Default)]
pub struct Ruler {
    pub on: bool,
    pub points: Vec<[f64; 2]>,
    /// The last point is joined to the first one.
    pub closed: bool,
    /// No more points: the next click begins another line.
    done: bool,
    /// What the user said a line is.
    pub scale: Option<Scale>,
    /// How long the line is, being written.
    draft: Option<String>,
    wrong: bool,
    /// Where the arrows have it, until the mouse moves.
    aim: Option<[f64; 2]>,
}

/// How long a line is, and what it goes around.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sum {
    pub length: f64,
    pub area: Option<f64>,
}

/// `size` is the width and height of the picture in the unit wanted.
pub fn sum(points: &[[f64; 2]], closed: bool, size: [f64; 2]) -> Sum {
    let at = |p: &[f64; 2]| [p[0] * size[0], p[1] * size[1]];
    let step = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    let mut length: f64 = points.windows(2).map(|w| step(at(&w[0]), at(&w[1]))).sum();
    let mut area = None;
    if let ([first, .., last], true) = (points, closed) {
        length += step(at(last), at(first));
        let around = points.iter().zip(points.iter().cycle().skip(1));
        let twice: f64 = around
            .map(|(a, b)| (at(a), at(b)))
            .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
            .sum();
        area = Some(twice.abs() / 2.0);
    }
    Sum { length, area }
}

/// `12.5 mm`, `3 cm`, or only a number, as `12,5`.
fn parse(text: &str) -> Option<(f64, String)> {
    let text = text.trim();
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(end);
    let number: f64 = number.replace(',', ".").parse().ok()?;
    let unit: String = unit.trim().chars().take(12).collect();
    (number.is_finite() && number > 0.0).then_some((number, unit))
}

impl Ruler {
    /// Another picture: neither its line nor its scale are of this one.
    pub fn forget(&mut self) {
        *self = Self {
            on: self.on,
            ..Self::default()
        };
    }

    fn clear(&mut self) {
        self.points.clear();
        (self.closed, self.done, self.draft, self.wrong) = (false, false, None, false);
    }

    /// Esc: first the line, and then the ruler. False when there was neither.
    pub fn back(&mut self) -> bool {
        if self.draft.take().is_some() {
        } else if !self.points.is_empty() {
            self.clear();
        } else if self.on {
            self.on = false;
        } else {
            return false;
        }
        true
    }

    /// A field has the keyboard.
    pub fn is_writing(&self) -> bool {
        self.draft.is_some()
    }

    /// The width and height of the picture and their unit: what the user said, what the
    /// plugin says, or its pixels.
    fn size(&self, given: Option<&Scale>, pixels: [f64; 2]) -> ([f64; 2], String) {
        let tall = pixels[1] / pixels[0].max(1.0);
        match self.scale.as_ref().or(given) {
            Some(s) => ([s.width, s.width * tall], s.unit.clone()),
            None => (pixels, "px".into()),
        }
    }

    fn click(&mut self, at: [f64; 2], closes: bool) {
        if self.done {
            self.clear();
        }
        if closes && self.points.len() > 2 {
            (self.closed, self.done) = (true, true);
        } else if self.points.len() < MAX_POINTS && self.points.last() != Some(&at) {
            self.points.push(at);
        }
    }

    /// The arrows take the next point, faster with Shift, and Space puts it. True when they
    /// were pressed.
    pub fn keys(&mut self, ctx: &egui::Context) -> bool {
        let mut taken = false;
        for (key, x, y) in [
            (Key::ArrowLeft, -1.0, 0.0),
            (Key::ArrowRight, 1.0, 0.0),
            (Key::ArrowUp, 0.0, -1.0),
            (Key::ArrowDown, 0.0, 1.0),
        ] {
            for (held, step) in [(Modifiers::SHIFT, 0.05), (Modifiers::NONE, 0.005)] {
                let times = ctx.input_mut(|i| i.count_and_consume_key(held, key));
                if times > 0 {
                    let [ax, ay] = self.aim.or(self.points.last().copied()).unwrap_or([0.5, 0.5]);
                    let by = step * times as f64;
                    self.aim = Some([(ax + x * by).clamp(0.0, 1.0), (ay + y * by).clamp(0.0, 1.0)]);
                    taken = true;
                }
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
            let at = *self.aim.get_or_insert([0.5, 0.5]);
            // As with a click: over the first one, it closes the shape.
            let closes = self
                .points
                .first()
                .is_some_and(|f| sum(&[*f, at], false, [1.0, 1.0]).length < 0.004);
            self.click(at, closes);
            taken = true;
        }
        taken
    }

    /// How long the line is, for those who do not see it.
    pub fn told(&self, over: Over<'_>) -> Option<String> {
        if self.points.is_empty() {
            return Some(tr("Arrows and Space put the points of the line, and Enter ends it").to_owned());
        }
        let (size, unit) = self.size(over.scale, over.pixels);
        let mut line = self.points.clone();
        line.extend(self.aim.filter(|_| !self.done));
        Some(told(sum(&line, self.closed, size).length, &unit))
    }

    /// Takes the clicks over a picture of `rect` and draws the line.
    pub fn show(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: Rect, over: Over<'_>) {
        if !self.on || !rect.is_positive() {
            return;
        }
        let place = |p: &[f64; 2]| rect.min + vec2(p[0] as f32, p[1] as f32) * rect.size();
        let part = |p: Pos2| {
            let v = (p - rect.min) / rect.size();
            [f64::from(v.x.clamp(0.0, 1.0)), f64::from(v.y.clamp(0.0, 1.0))]
        };
        if ui.input(|i| i.pointer.is_moving() || i.pointer.any_pressed()) {
            self.aim = None;
        }
        let aim = self.aim.as_ref().map(place);
        let mouse = resp.hover_pos().filter(|p| rect.expand(4.0).contains(*p));
        let mouse = mouse.filter(|_| aim.is_none()).or(aim);
        if mouse.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let near = |p: Pos2, points: &[[f64; 2]]| points.first().is_some_and(|f| place(f).distance(p) < NEAR);
        if resp.double_clicked() {
            // Its first click has put the last point.
            self.done = self.points.len() > 1;
        } else if resp.clicked()
            && let Some(p) = mouse
        {
            self.click(part(p), near(p, &self.points));
        }
        if self.draft.is_none() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.done = self.points.len() > 1;
        }

        let (size, unit) = self.size(over.scale, over.pixels);
        let mut spots: Vec<Pos2> = self.points.iter().map(place).collect();
        let mut line = self.points.clone();
        if let (Some(p), false) = (mouse, self.done || self.points.is_empty()) {
            let p = if spots.len() > 2 && near(p, &self.points) {
                spots[0]
            } else {
                p
            };
            spots.push(p);
            line.push(part(p));
        }
        if self.closed {
            spots.extend(spots.first().copied());
        }
        let painter = ui.painter();
        let accent = Color32::from_rgb(255, 196, 0);
        // Dark under it, to be seen over anything.
        for (width, color) in [(4.0, Color32::from_black_alpha(150)), (1.8, accent)] {
            painter.add(egui::Shape::line(spots.clone(), Stroke::new(width, color)));
        }
        for p in self.points.iter().map(place) {
            painter.circle(p, 3.5, accent, Stroke::new(1.0, Color32::BLACK));
        }
        if let Some(p) = aim {
            let area = Rect::from_center_size(p, vec2(18.0, 18.0));
            for (width, color) in [(3.0, Color32::from_black_alpha(150)), (1.0, accent)] {
                painter.hline(area.x_range(), p.y, Stroke::new(width, color));
                painter.vline(p.x, area.y_range(), Stroke::new(width, color));
            }
        }
        let font = crate::fonts::proportional(ui.ctx(), 12.0);
        let tag = |at: Pos2, text: String| {
            let galley = painter.layout_no_wrap(text, font.clone(), Color32::WHITE);
            let back = Rect::from_center_size(at, galley.size() + vec2(10.0, 4.0));
            painter.rect_filled(back, 5, Color32::from_black_alpha(190));
            painter.galley(back.min + vec2(5.0, 2.0), galley, Color32::WHITE);
        };
        let total = sum(&line, self.closed, size);
        if line.len() > 2 {
            let ends = line
                .iter()
                .zip(line.iter().skip(1).chain(self.closed.then_some(&line[0])));
            for (a, b) in ends.take(40) {
                let long = sum(&[*a, *b], false, size).length;
                let (from, to) = (place(a), place(b));
                if from.distance(to) > 60.0 {
                    tag(from + (to - from) / 2.0, told(long, &unit));
                }
            }
        }
        if let (Some(last), true) = (spots.last(), line.len() > 1) {
            let mut text = told(total.length, &unit);
            if let Some(area) = total.area {
                text = trf!("area {n}", n = format!("{} {unit}²", crate::solid::number(area))) + " · " + &text;
            }
            tag(*last + vec2(0.0, 20.0), text);
        }
    }

    /// The bar of the ruler: what to do, and how long the line is.
    pub fn bar(&mut self, ui: &mut egui::Ui, middle: Pos2, icons: &mut crisol::Icons, over: Over<'_>) {
        if !self.on {
            return;
        }
        let t = crisol::theme::current(ui.ctx());
        let area = Rect::from_center_size(middle, vec2(520.0f32.min(ui.clip_rect().width() - 20.0), 36.0));
        ui.interact(area, ui.scope_id().with("ruler-bar"), crate::states::BEHIND);
        ui.painter().rect_filled(area, 8, t.surface);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let inner = egui::UiBuilder::new()
            .max_rect(area.shrink2(vec2(10.0, 3.0)))
            .layout(layout);
        ui.scope_builder(inner, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let straight = self.points.len() == 2 && self.done;
            if let Some(draft) = &mut self.draft {
                ui.label(tr("This line is"));
                let field = crate::fonts::field(draft)
                    .hint_text(tr("25 mm"))
                    .desired_width(110.0)
                    .id(ui.scope_id().with("ruler-length"));
                let field = ui.add(field);
                field
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("How long the line is")));
                if !field.has_focus() && !field.lost_focus() {
                    field.request_focus();
                }
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if self.wrong {
                    ui.colored_label(t.danger, tr("Write a number and a unit"));
                }
                if (ui.button(tr("Set")).clicked() || enter)
                    && let Some(draft) = self.draft.clone()
                {
                    self.calibrate(&draft, over.pixels);
                }
                return;
            }
            let (_, unit) = self.size(over.scale, over.pixels);
            ui.label(match (self.points.len(), self.done) {
                (0, _) => tr("Click two points for a distance, or go around something for its area"),
                (_, false) => tr("Double click to end · click the first point to close it"),
                _ if unit == "px" => tr("Measured in pixels"),
                _ => tr("Measured with its scale"),
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if IconButton::new("trash-2", tr("Remove the line"))
                    .show(ui, icons)
                    .clicked()
                {
                    self.clear();
                }
                if straight && ui.button(tr("Set the scale…")).clicked() {
                    self.draft = Some(String::new());
                }
            });
        });
    }

    /// From now on the line is as long as `text` says, and everything is measured with it.
    pub fn calibrate(&mut self, text: &str, pixels: [f64; 2]) {
        let long = sum(&self.points, false, pixels).length;
        match parse(text).filter(|_| long > 0.0) {
            Some((n, unit)) => {
                self.scale = Some(Scale {
                    width: n / long * pixels[0],
                    unit,
                });
                (self.draft, self.wrong) = (None, false);
            }
            None => self.wrong = true,
        }
    }
}

/// What is known of the picture under the ruler.
#[derive(Clone, Copy)]
pub struct Over<'a> {
    pub scale: Option<&'a Scale>,
    pub pixels: [f64; 2],
}

fn told(n: f64, unit: &str) -> String {
    let number = crate::solid::number(n);
    if unit.is_empty() {
        number
    } else {
        format!("{number} {unit}")
    }
}

/// The texts of a picture that are selected, in the order they are read.
#[derive(Default)]
pub struct Texts {
    pub overlay: Option<Overlay>,
    pub selected: Vec<bool>,
    /// What the plugin that found them offers to do: a title and the call.
    pub offers: Vec<(String, crate::plugin_v3::Pending)>,
    /// Where the hand began to select.
    from: Option<Pos2>,
    /// The one the keys are on, until the mouse moves.
    at: Option<usize>,
}

/// Where a text is, in a picture of `rect`.
fn on_screen(b: &TextBox, rect: Rect) -> Rect {
    let [x, y, w, h] = b.area;
    Rect::from_min_size(rect.min + vec2(x, y) * rect.size(), vec2(w, h) * rect.size())
}

fn under(boxes: &[TextBox], rect: Rect, p: Pos2) -> Option<usize> {
    boxes.iter().position(|b| on_screen(b, rect).expand(2.0).contains(p))
}

/// The texts in a row, and each row in its line.
pub fn joined<'a>(boxes: impl Iterator<Item = &'a TextBox>) -> String {
    let mut out = String::new();
    let mut before: Option<&TextBox> = None;
    for b in boxes {
        if let Some(a) = before {
            // In the same row when the middle of one is inside the other.
            let middle = b.area[1] + b.area[3] / 2.0;
            let same = middle > a.area[1] && middle < a.area[1] + a.area[3] && b.area[0] >= a.area[0];
            out.push(if same { ' ' } else { '\n' });
        }
        out += &b.text;
        before = Some(b);
    }
    out
}

impl Texts {
    pub fn new(overlay: Option<Overlay>) -> Self {
        Self {
            selected: vec![false; overlay.as_ref().map_or(0, |o| o.boxes.len())],
            overlay,
            offers: Vec::new(),
            from: None,
            at: None,
        }
    }

    /// The hand is selecting: it does not move the picture.
    pub fn is_selecting(&self) -> bool {
        self.from.is_some()
    }

    /// The pointer is on one of them, in a picture of `rect`.
    pub fn is_over(&self, ui: &egui::Ui, rect: Rect) -> bool {
        let mouse = ui.input(|i| i.pointer.latest_pos());
        let boxes = self.overlay.as_ref().map(|o| o.boxes.as_slice()).unwrap_or_default();
        mouse.is_some_and(|p| under(boxes, rect, p).is_some())
    }

    pub fn has_boxes(&self) -> bool {
        self.overlay.as_ref().is_some_and(|o| !o.boxes.is_empty())
    }

    /// Shift and the arrows go from one text to another, and Shift+Space selects it. True when
    /// they were pressed.
    pub fn keys(&mut self, ctx: &egui::Context) -> bool {
        if !self.has_boxes() {
            return false;
        }
        let times = |k: Key| ctx.input_mut(|i| i.count_and_consume_key(Modifiers::SHIFT, k));
        let on = times(Key::ArrowRight) + times(Key::ArrowDown);
        let back = times(Key::ArrowLeft) + times(Key::ArrowUp);
        if on + back > 0 {
            let last = self.selected.len() - 1;
            self.at = Some(match self.at {
                Some(at) => (at + on).saturating_sub(back).min(last),
                None => 0,
            });
            return true;
        }
        if times(Key::Space) > 0 {
            let at = *self.at.get_or_insert(0);
            if let Some(s) = self.selected.get_mut(at) {
                *s = !*s;
            }
            return true;
        }
        false
    }

    /// The text the keys are on, for those who do not see it.
    pub fn told(&self) -> Option<String> {
        let boxes = &self.overlay.as_ref()?.boxes;
        let Some(at) = self.at else {
            let help = tr("Shift and the arrows go from one to another, and Shift+Space selects it");
            return (!boxes.is_empty()).then(|| trf!("{n} texts", n = boxes.len()) + ". " + help);
        };
        let selected = self.selected.get(at).is_some_and(|s| *s);
        let text = boxes.get(at)?.text.clone();
        Some(if selected {
            trf!("{name}, selected", name = text)
        } else {
            text
        })
    }

    pub fn select_all(&mut self) {
        self.selected.fill(true);
    }

    /// What is selected, or all of it when nothing is.
    pub fn text(&self) -> String {
        let Some(overlay) = &self.overlay else {
            return String::new();
        };
        let all = !self.selected.contains(&true);
        let wanted = overlay.boxes.iter().zip(&self.selected).filter(|(_, s)| all || **s);
        joined(wanted.map(|(b, _)| b))
    }

    /// Draws them over a picture of `rect`.
    pub fn show(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: Rect) {
        let Some(overlay) = &self.overlay else { return };
        let place = |b: &TextBox| on_screen(b, rect);
        let mouse = ui.input(|i| i.pointer.latest_pos());
        let under = |p: Pos2| under(&overlay.boxes, rect, p);
        let more = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        if resp.drag_started_by(egui::PointerButton::Primary) {
            // From a text it selects, and from anywhere else it moves the picture.
            self.from = ui.input(|i| i.pointer.press_origin()).filter(|p| under(*p).is_some());
            if self.from.is_some() && !more {
                self.selected.fill(false);
            }
        }
        if resp.clicked()
            && let Some(p) = mouse
        {
            let hit = under(p);
            if !more {
                self.selected.fill(false);
            }
            if let Some(i) = hit {
                self.selected[i] = !self.selected[i];
            }
        }
        let area = self.from.zip(mouse).map(|(a, b)| Rect::from_two_pos(a, b));
        if let Some(area) = area {
            for (b, s) in overlay.boxes.iter().zip(&mut self.selected) {
                *s |= place(b).intersects(area);
            }
        }
        let accent = crisol::theme::current(ui.ctx()).accent;
        if ui.input(|i| i.pointer.is_moving() || i.pointer.any_pressed()) {
            self.at = None;
        }
        let hovered = self.at.or_else(|| resp.hover_pos().and_then(under));
        let seen = ui.clip_rect();
        for (i, b) in overlay.boxes.iter().enumerate() {
            let r = place(b);
            if !r.intersects(seen) {
                continue;
            }
            let strong = if self.selected[i] { 0.45 } else { 0.18 };
            ui.painter().rect_filled(r, 2, accent.gamma_multiply(strong));
            if hovered == Some(i) {
                let line = Stroke::new(1.5, accent);
                ui.painter().rect_stroke(r, 2, line, egui::StrokeKind::Outside);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                let font = crate::fonts::proportional(ui.ctx(), 12.0);
                let galley = ui.painter().layout(b.text.clone(), font, Color32::WHITE, 360.0);
                let at = pos2(r.left(), r.top() - galley.size().y - 6.0);
                let back = Rect::from_min_size(at, galley.size()).expand(3.0);
                ui.painter().rect_filled(back, 4, Color32::from_black_alpha(210));
                ui.painter().galley(at, galley, Color32::WHITE);
            }
        }
        if ui.input(|i| i.pointer.primary_released()) {
            self.from = None;
        }
    }

    /// How many are selected and the button to copy them, beside what the plugin offers.
    pub fn bar(&self, ui: &mut egui::Ui, middle: Pos2) -> Option<Asked> {
        let count = self.selected.iter().filter(|s| **s).count();
        let text = if count == 0 {
            tr("Copy all the text").to_owned()
        } else {
            trf!("Copy {n} texts", n = count)
        };
        const WIDTH: f32 = 190.0;
        let count = 1 + self.offers.len();
        let area = Rect::from_center_size(middle, vec2(WIDTH * count as f32, 34.0));
        ui.interact(area, ui.scope_id().with("texts-bar"), crate::states::BEHIND);
        ui.painter()
            .rect_filled(area, 8, crisol::theme::current(ui.ctx()).surface);
        let layout = egui::Layout::centered_and_justified(egui::Direction::LeftToRight);
        let mut asked = None;
        let titles = std::iter::once(&text).chain(self.offers.iter().map(|(title, _)| title));
        for (i, title) in titles.enumerate() {
            let left = area.left_top() + vec2(WIDTH * i as f32, 0.0);
            let place = Rect::from_min_size(left, vec2(WIDTH, area.height())).shrink(3.0);
            let button = crate::button::Button::new(title)
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost);
            let clicked = ui
                .scope_builder(egui::UiBuilder::new().max_rect(place).layout(layout), |ui| {
                    button.show(ui).clicked()
                })
                .inner;
            if clicked {
                asked = Some(match i.checked_sub(1).and_then(|i| self.offers.get(i)) {
                    Some((_, call)) => Asked::Run(Box::new(call.clone())),
                    None => Asked::Copy,
                });
            }
        }
        asked
    }
}

/// A button of the texts of a picture.
pub enum Asked {
    Copy,
    Run(Box<crate::plugin_v3::Pending>),
}

/// Two pictures of the same place, with a curtain between them.
pub fn curtain(ui: &egui::Ui, rect: Rect, both: [egui::TextureId; 2], at: f32) {
    let x = rect.left() + rect.width() * at.clamp(0.0, 1.0);
    let clip = ui.clip_rect();
    for (tex, side) in both.into_iter().zip([clip.left()..=x, x..=clip.right()]) {
        let part = Rect::from_x_y_ranges(side, clip.y_range());
        ui.painter()
            .with_clip_rect(part.intersect(clip))
            .image(tex, rect, crisol::FULL_UV, Color32::WHITE);
    }
    let y = rect.intersect(clip).y_range();
    for (width, color) in [(4.0, Color32::from_black_alpha(140)), (2.0, Color32::WHITE)] {
        ui.painter().vline(x, y, Stroke::new(width, color));
    }
    let middle = pos2(x, y.center());
    ui.painter().circle(
        middle,
        13.0,
        Color32::WHITE,
        Stroke::new(1.0, Color32::from_black_alpha(140)),
    );
    let font = crate::fonts::proportional(ui.ctx(), 13.0);
    ui.painter()
        .text(middle, Align2::CENTER_CENTER, "◂▸", font, Color32::BLACK);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_and_areas() {
        let square = [[0.0, 0.0], [0.5, 0.0], [0.5, 1.0], [0.0, 1.0]];
        let open = sum(&square, false, [200.0, 100.0]);
        assert_eq!((open.length, open.area), (300.0, None));
        let closed = sum(&square, true, [200.0, 100.0]);
        assert_eq!((closed.length, closed.area), (400.0, Some(10_000.0)));
        assert_eq!(sum(&[], true, [1.0; 2]).area, None);
        assert_eq!(sum(&square[..1], false, [9.0; 2]).length, 0.0);
    }

    #[test]
    fn a_line_gives_the_scale() {
        assert_eq!(parse(" 12,5 mm "), Some((12.5, "mm".into())));
        assert_eq!(parse("3"), Some((3.0, String::new())));
        for bad in ["", "mm", "0 mm", "-2 mm", "1.2.3 mm"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        let mut ruler = Ruler::default();
        ruler.click([0.1, 0.5], false);
        ruler.click([0.6, 0.5], false);
        ruler.calibrate("what", [1000.0, 500.0]);
        assert!(ruler.wrong && ruler.scale.is_none());
        ruler.calibrate("25 mm", [1000.0, 500.0]);
        let (size, unit) = ruler.size(None, [1000.0, 500.0]);
        assert_eq!((size, unit.as_str()), ([50.0, 25.0], "mm"));
        // Another picture has another scale.
        ruler.forget();
        assert!(ruler.scale.is_none() && ruler.points.is_empty());
    }

    #[test]
    fn the_first_point_closes_the_shape() {
        let mut ruler = Ruler::default();
        ruler.click([0.0, 0.0], false);
        ruler.click([1.0, 0.0], false);
        // Two points go around nothing.
        ruler.click([0.0, 0.0], true);
        assert!(!ruler.closed);
        ruler.click([0.0, 0.0], true);
        assert!(ruler.closed && ruler.done);
        ruler.click([0.3, 0.3], false);
        assert_eq!(ruler.points, [[0.3, 0.3]]);
        assert!(ruler.back() && ruler.points.is_empty() && !ruler.back());
    }

    #[test]
    fn texts_are_read_in_rows() {
        let at = |x, y, text: &str| TextBox {
            area: [x, y, 0.1, 0.05],
            text: text.into(),
        };
        let boxes = [at(0.0, 0.0, "Hello"), at(0.2, 0.01, "world"), at(0.0, 0.2, "Bye")];
        let mut texts = Texts::new(Some(Overlay {
            scale: None,
            boxes: boxes.to_vec(),
        }));
        assert_eq!(texts.text(), "Hello world\nBye");
        texts.selected[2] = true;
        assert_eq!(texts.text(), "Bye");
        texts.select_all();
        assert_eq!(texts.text(), "Hello world\nBye");
    }
}
