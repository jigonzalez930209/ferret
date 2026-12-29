//! The drawings of the help: routes with stations, branches, small windows and a keyboard.
//! They are painted with the colors of the theme and speak the language of the interface.
use std::collections::BTreeMap;
use std::sync::Arc;

use crisol::egui::epaint::CubicBezierShape;
use crisol::egui::text::{LayoutJob, TextFormat};
use crisol::egui::{self, Align2, Color32, Galley, Key, Modifiers, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use crisol::theme::{self, Theme};
use ferret_core::i18n::{later, tr};
use ferret_core::settings::ViewMode;

use crate::app::App;
use crate::commands::{self, Scope};
use crate::sheet::{scale, tile, tint};

/// The colors of the routes, in the order in which they are used.
pub(crate) fn hues(t: &Theme) -> [Color32; 6] {
    let (teal, pink) = if t.is_dark() {
        (Color32::from_rgb(57, 197, 187), Color32::from_rgb(240, 120, 175))
    } else {
        (Color32::from_rgb(18, 122, 116), Color32::from_rgb(180, 45, 110))
    };
    [t.accent, t.success, t.warning, t.done, teal, pink]
}

pub(crate) fn hue(t: &Theme, n: usize) -> Color32 {
    let all = hues(t);
    all.get(n % all.len()).copied().unwrap_or(t.accent)
}

/// Text in several lines around `center.x`, from `center.y` down.
pub(crate) fn centered(ui: &Ui, text: &str, points: f32, color: Color32, width: f32) -> Arc<Galley> {
    let font = crate::fonts::proportional(ui.ctx(), points);
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.halign = egui::Align::Center;
    job.wrap.max_width = width;
    ui.painter().layout_job(job)
}

/// A sunken panel to draw on. `alt` tells screen readers what the drawing says.
fn canvas(ui: &mut Ui, height: f32, alt: &str) -> Rect {
    let t = theme::current(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, alt));
    let radius = crisol::style::get(ui.ctx()).container();
    ui.painter().rect_filled(rect, radius, t.background);
    ui.painter()
        .rect_stroke(rect, radius, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    rect
}

fn head(ui: &Ui, tip: Pos2, direction: egui::Vec2, color: Color32) {
    let d = direction.normalized() * 7.0;
    let side = vec2(-d.y, d.x) * 0.6;
    ui.painter().add(Shape::convex_polygon(
        vec![tip, tip - d + side, tip - d - side],
        color,
        Stroke::NONE,
    ));
}

/// A line that leaves and arrives level, with an arrow at the end.
fn curve(ui: &Ui, from: Pos2, to: Pos2, color: Color32) {
    let middle = (from.x + to.x) / 2.0;
    let end = to - vec2(5.0, 0.0);
    ui.painter().add(CubicBezierShape::from_points_stroke(
        [from, pos2(middle, from.y), pos2(middle, to.y), end],
        false,
        Color32::TRANSPARENT,
        Stroke::new(2.5, color),
    ));
    head(ui, to, vec2(1.0, 0.0), color);
}

/// One stop of a route.
pub(crate) struct Stop<'a> {
    pub icon: &'a str,
    pub name: &'a str,
    pub note: &'a str,
}

pub(crate) const fn stop<'a>(icon: &'a str, name: &'a str, note: &'a str) -> Stop<'a> {
    Stop { icon, name, note }
}

fn alt(stops: &[Stop<'_>], between: &str) -> String {
    let names: Vec<String> = stops
        .iter()
        .map(|s| {
            if s.note.is_empty() {
                s.name.to_owned()
            } else {
                format!("{} ({})", s.name, s.note)
            }
        })
        .collect();
    names.join(between)
}

/// Steps one after the other, along a colored line.
pub(crate) fn flow(app: &mut App, ui: &mut Ui, stops: &[Stop<'_>]) {
    let t = theme::current(ui.ctx());
    let s = scale(ui.ctx());
    let step = ui.available_width() / stops.len().max(1) as f32;
    let side = 38.0 * s;
    let texts: Vec<_> = stops
        .iter()
        .map(|stop| {
            let name = centered(ui, stop.name, 12.0, t.text, step - 10.0);
            (name, centered(ui, stop.note, 11.0, t.text_muted, step - 10.0))
        })
        .collect();
    let tallest = texts.iter().map(|(a, b)| a.size().y + b.size().y).fold(0.0, f32::max);
    let rect = canvas(ui, 16.0 * s + side + 8.0 + tallest + 12.0, &alt(stops, " → "));
    let y = rect.top() + 16.0 * s + side / 2.0;
    for (n, (stop, (name, note))) in stops.iter().zip(texts).enumerate() {
        let color = hue(&t, n);
        let center = pos2(rect.left() + step * (n as f32 + 0.5), y);
        if n + 1 < stops.len() {
            let from = center + vec2(side / 2.0 + 5.0, 0.0);
            let to = center + vec2(step - side / 2.0 - 5.0, 0.0);
            ui.painter()
                .line_segment([from, to - vec2(5.0, 0.0)], Stroke::new(2.5, color));
            head(ui, to, vec2(1.0, 0.0), color);
        }
        tile(
            app,
            ui,
            Rect::from_center_size(center, vec2(side, side)),
            stop.icon,
            color,
        );
        let top = y + side / 2.0 + 7.0;
        let under = top + name.size().y + 1.0;
        ui.painter().galley(pos2(center.x, top), name, t.text);
        ui.painter().galley(pos2(center.x, under), note, t.text_muted);
    }
}

/// One thing that leads to several, each along its own color.
pub(crate) fn branch(app: &mut App, ui: &mut Ui, root: &Stop<'_>, ends: &[Stop<'_>]) {
    let t = theme::current(ui.ctx());
    let s = scale(ui.ctx());
    let row = 42.0 * s;
    let height = (row * ends.len() as f32 + 20.0).max(100.0 * s);
    let rect = canvas(ui, height, &format!("{} → {}", root.name, alt(ends, ", ")));
    let side = 44.0 * s;
    let x = rect.left() + rect.width() * 0.17;
    let center = pos2(x, rect.center().y - 10.0 * s);
    let start = center + vec2(side / 2.0 + 4.0, 0.0);
    let left = rect.left() + rect.width() * 0.42;
    let first = rect.center().y - row * (ends.len() as f32 - 1.0) / 2.0;
    for (n, end) in ends.iter().enumerate() {
        let color = hue(&t, n);
        let y = first + row * n as f32;
        curve(ui, start, pos2(left, y), color);
        let icon = Rect::from_center_size(pos2(left + 4.0 + 14.0 * s, y), vec2(28.0 * s, 28.0 * s));
        tile(app, ui, icon, end.icon, color);
        let at = icon.right() + 10.0;
        let room = rect.right() - at - 10.0;
        let name = crate::fonts::one_line(ui, end.name, crate::fonts::proportional(ui.ctx(), 12.5), t.text, room);
        let small = crate::fonts::proportional(ui.ctx(), 11.0);
        let note = crate::fonts::one_line(ui, end.note, small, t.text_muted, room);
        let both = name.size().y + if end.note.is_empty() { 0.0 } else { note.size().y };
        let top = y - both / 2.0;
        let under = top + name.size().y;
        ui.painter().galley(pos2(at, top), name, t.text);
        if !end.note.is_empty() {
            ui.painter().galley(pos2(at, under), note, t.text_muted);
        }
    }
    tile(
        app,
        ui,
        Rect::from_center_size(center, vec2(side, side)),
        root.icon,
        t.text,
    );
    let name = centered(ui, root.name, 12.5, t.text, rect.width() * 0.3);
    ui.painter().galley(center + vec2(0.0, side / 2.0 + 6.0), name, t.text);
}

/// A small picture of a view.
pub(crate) fn mini_view(ui: &Ui, rect: Rect, view: ViewMode, dense: bool, color: Color32) {
    let t = theme::current(ui.ctx());
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, 5.0, t.surface);
    let r = rect.shrink(7.0);
    let bar = tint(t.text_muted, 0.55);
    match view {
        ViewMode::List => {
            let rows = if dense { 7 } else { 4 };
            let step = r.height() / rows as f32;
            for n in 0..rows {
                let y = r.top() + step * (n as f32 + 0.5);
                if n == 1 {
                    let row = Rect::from_center_size(pos2(r.center().x, y), vec2(r.width() + 6.0, step));
                    p.rect_filled(row, 2.0, tint(color, 0.25));
                }
                p.circle_filled(pos2(r.left() + 3.0, y), 2.4, color);
                let w = r.width() * [0.5, 0.38, 0.45, 0.3][n % 4];
                p.hline(r.left() + 10.0..=r.left() + 10.0 + w, y, Stroke::new(2.0, bar));
                p.hline(r.right() - 14.0..=r.right(), y, Stroke::new(2.0, bar));
            }
        }
        ViewMode::Grid => {
            let (w, h) = (r.width() / 4.0, r.height() / 2.0);
            for n in 0..8 {
                let at = r.min + vec2(w * ((n % 4) as f32 + 0.5), h * ((n / 4) as f32 + 0.42));
                let fill = if n % 3 == 0 { color } else { tint(color, 0.4) };
                p.rect_filled(Rect::from_center_size(at, vec2(w * 0.6, h * 0.5)), 2.0, fill);
                let y = at.y + h * 0.38;
                p.hline(at.x - w * 0.22..=at.x + w * 0.22, y, Stroke::new(1.5, bar));
            }
        }
        ViewMode::Columns => {
            let w = r.width() / 3.0;
            for c in 0..3 {
                let left = r.left() + w * c as f32;
                if c > 0 {
                    p.vline(left, r.y_range(), Stroke::new(1.0, t.border));
                }
                for n in 0..5 - c {
                    let y = r.top() + 5.0 + n as f32 * r.height() / 5.0;
                    let on = n == c;
                    let line = Stroke::new(if on { 4.0 } else { 2.0 }, if on { color } else { bar });
                    p.hline(left + 5.0..=left + w * 0.75, y, line);
                }
            }
        }
        ViewMode::Photos => {
            // Rows of whole pictures, each with its shape.
            let h = r.height() / 2.0;
            for (line, shapes) in [[0.4, 0.22, 0.38], [0.25, 0.45, 0.3]].into_iter().enumerate() {
                let (mut x, y) = (r.left(), r.top() + h * line as f32);
                for (n, share) in shapes.into_iter().enumerate() {
                    let photo = Rect::from_min_size(pos2(x, y), vec2(r.width() * share, h));
                    let fill = if (n + line) % 2 == 0 { color } else { tint(color, 0.4) };
                    p.rect_filled(photo.shrink(1.0), 2.0, fill);
                    x += r.width() * share;
                }
            }
        }
        ViewMode::Map => {
            let cut = r.left() + r.width() * 0.55;
            let mid = r.top() + r.height() * 0.6;
            let last = cut + (r.right() - cut) * 0.55;
            for (n, block) in [
                Rect::from_min_max(r.min, pos2(cut, r.bottom())),
                Rect::from_min_max(pos2(cut, r.top()), pos2(r.right(), mid)),
                Rect::from_min_max(pos2(cut, mid), pos2(last, r.bottom())),
                Rect::from_min_max(pos2(last, mid), r.max),
            ]
            .into_iter()
            .enumerate()
            {
                p.rect_filled(block.shrink(1.0), 2.0, tint(hue(&t, n), 0.75));
            }
        }
    }
}

fn views(ui: &mut Ui) {
    let t = theme::current(ui.ctx());
    let s = scale(ui.ctx());
    let all = [
        (ViewMode::List, tr("List"), "Ctrl+1"),
        (ViewMode::Grid, tr("Grid"), "Ctrl+2"),
        (ViewMode::Columns, tr("Columns"), "Ctrl+3"),
        (ViewMode::Map, tr("Disk usage map"), "Ctrl+4"),
        (ViewMode::Photos, tr("Photos"), "Ctrl+5"),
    ];
    let names: Vec<_> = all.iter().map(|(_, name, keys)| format!("{name} ({keys})")).collect();
    let rect = canvas(ui, 134.0 * s, &names.join(", "));
    let step = rect.width() / all.len() as f32;
    for (n, (view, name, keys)) in all.into_iter().enumerate() {
        let x = rect.left() + step * (n as f32 + 0.5);
        let picture = Rect::from_min_size(
            pos2(x - step / 2.0 + 10.0, rect.top() + 12.0),
            vec2(step - 20.0, 74.0 * s),
        );
        mini_view(ui, picture, view, false, hue(&t, n));
        let name = centered(ui, name, 12.0, t.text, step - 8.0);
        let top = picture.bottom() + 6.0;
        let under = top + name.size().y;
        ui.painter().galley(pos2(x, top), name, t.text);
        let keys = centered(ui, keys, 11.0, t.text_muted, step);
        ui.painter().galley(pos2(x, under), keys, t.text_muted);
    }
}

/// The parts of the window, numbered and named.
fn window(ui: &mut Ui) {
    let t = theme::current(ui.ctx());
    let s = scale(ui.ctx());
    let names = [
        tr("Title bar and menus"),
        tr("Sidebar"),
        tr("Tabs"),
        tr("Toolbar and path"),
        tr("Your files"),
        tr("Previewer"),
        tr("Status bar"),
    ];
    let rect = canvas(ui, 196.0 * s, &names.join(", "));
    let w = Rect::from_min_max(
        rect.min + vec2(14.0, 14.0),
        pos2(rect.left() + rect.width() * 0.66, rect.bottom() - 14.0),
    );
    let line = 22.0 * s;
    let foot = w.bottom() - 18.0 * s;
    let (side, preview) = (w.left() + w.width() * 0.22, w.right() - w.width() * 0.26);
    let parts = [
        Rect::from_min_max(w.min, pos2(w.right(), w.top() + line)),
        Rect::from_min_max(pos2(w.left(), w.top() + line), pos2(side, foot)),
        Rect::from_min_max(pos2(side, w.top() + line), pos2(preview, w.top() + 2.0 * line)),
        Rect::from_min_max(pos2(side, w.top() + 2.0 * line), pos2(preview, w.top() + 3.0 * line)),
        Rect::from_min_max(pos2(side, w.top() + 3.0 * line), pos2(preview, foot)),
        Rect::from_min_max(pos2(preview, w.top() + line), pos2(w.right(), foot)),
        Rect::from_min_max(pos2(w.left(), foot), w.max),
    ];
    let font = crate::fonts::proportional(ui.ctx(), 11.0);
    let step = (rect.height() - 28.0) / names.len() as f32;
    for (n, (part, name)) in parts.into_iter().zip(names).enumerate() {
        let color = if n == 6 { t.text_muted } else { hue(&t, n) };
        let part = part.shrink(1.5);
        ui.painter().rect_filled(part, 3.0, tint(color, 0.16));
        ui.painter()
            .rect_stroke(part, 3.0, Stroke::new(1.0, tint(color, 0.6)), egui::StrokeKind::Inside);
        let y = rect.top() + 14.0 + step * (n as f32 + 0.5);
        let list = pos2(w.right() + 24.0, y);
        for at in [part.center(), list] {
            ui.painter().circle_filled(at, 8.0 * s, t.background);
            ui.painter().circle_stroke(at, 8.0 * s, Stroke::new(1.5, color));
            ui.painter()
                .text(at, Align2::CENTER_CENTER, (n + 1).to_string(), font.clone(), t.text);
        }
        let left = list.x + 8.0 * s + 8.0;
        let text = crate::fonts::one_line(
            ui,
            name,
            crate::fonts::proportional(ui.ctx(), 12.0),
            t.text,
            rect.right() - left - 6.0,
        );
        ui.painter().galley(pos2(left, y - text.size().y / 2.0), text, t.text);
    }
}

/// Folders one inside the other, with the way in over them and the way out under them.
fn folders(app: &mut App, ui: &mut Ui) {
    let t = theme::current(ui.ctx());
    let s = scale(ui.ctx());
    let names = [tr("Home"), tr("Documents"), tr("Holidays")];
    let (enter, leave) = (tr("Enter or double-click"), tr("Alt+↑ goes to the parent"));
    let rect = canvas(ui, 140.0 * s, &format!("{} · {enter} · {leave}", names.join(" → ")));
    let step = rect.width() / 3.0;
    let y = rect.center().y - 6.0;
    let side = 40.0 * s;
    let small = crate::fonts::proportional(ui.ctx(), 11.0);
    for (n, name) in names.into_iter().enumerate() {
        let center = pos2(rect.left() + step * (n as f32 + 0.5), y);
        tile(
            app,
            ui,
            Rect::from_center_size(center, vec2(side, side)),
            "folder",
            hue(&t, 0),
        );
        let name = centered(ui, name, 12.0, t.text, step);
        ui.painter().galley(center + vec2(0.0, side / 2.0 + 4.0), name, t.text);
        if n == 2 {
            continue;
        }
        let (from, to) = (center.x + side / 2.0 + 8.0, center.x + step - side / 2.0 - 8.0);
        let middle = (from + to) / 2.0;
        for (offset, color, text, right) in [(-9.0, t.success, enter, true), (9.0, t.done, leave, false)] {
            let y = y + offset * s;
            let (tip, way) = if right { (to, 1.0) } else { (from, -1.0) };
            let inner = if right { (from, to - 5.0) } else { (from + 5.0, to) };
            ui.painter().hline(inner.0..=inner.1, y, Stroke::new(2.5, color));
            head(ui, pos2(tip, y), vec2(way, 0.0), color);
            let text = centered(ui, text, small.size.min(11.0), t.text_muted, to - from);
            let top = if right { y - 6.0 - text.size().y } else { y + 6.0 };
            ui.painter().galley(pos2(middle, top), text, t.text_muted);
        }
    }
    let note = tr("Alt+← and Alt+→ go back and forward along the way you came");
    let note = centered(ui, note, 11.0, t.text_muted, rect.width() - 20.0);
    let at = pos2(rect.center().x, rect.bottom() - note.size().y - 7.0);
    ui.painter().galley(at, note, t.text_muted);
}

/// The colors in use now.
fn swatches(ui: &mut Ui) {
    let t = theme::current(ui.ctx());
    let s = scale(ui.ctx());
    let all = [
        (tr("Background"), t.background),
        (tr("Surface"), t.surface_raised),
        (tr("Text"), t.text),
        (tr("Accent"), t.accent),
        (tr("Selection"), t.selection),
        (tr("Success"), t.success),
        (tr("Warning"), t.warning),
        (tr("Danger"), t.danger),
    ];
    let names: Vec<_> = all.iter().map(|(name, _)| *name).collect();
    let rect = canvas(ui, 82.0 * s, &names.join(", "));
    let step = rect.width() / all.len() as f32;
    for (n, (name, color)) in all.into_iter().enumerate() {
        let center = pos2(rect.left() + step * (n as f32 + 0.5), rect.top() + 32.0 * s);
        ui.painter().circle_filled(center, 16.0 * s, color);
        ui.painter().circle_stroke(center, 16.0 * s, Stroke::new(1.0, t.border));
        let name = centered(ui, name, 11.0, t.text_muted, step);
        ui.painter().galley(center + vec2(0.0, 22.0 * s), name, t.text_muted);
    }
}

/// The groups of shortcuts, each with its color.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Group {
    Files,
    Going,
    Tabs,
    View,
    Labels,
    Program,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::Files,
        Self::Going,
        Self::Tabs,
        Self::View,
        Self::Program,
        Self::Labels,
    ];

    pub fn of(id: &str) -> Self {
        match id {
            _ if id.starts_with("label") => Self::Labels,
            _ if id.starts_with("view") || id.starts_with("zoom") => Self::View,
            _ if id.contains("tab") => Self::Tabs,
            "back" | "forward" | "up" | "home" | "up_backspace" | "edit_path" | "find" | "refresh" | "open" => {
                Self::Going
            }
            "hidden" | "sidebar" | "split" | "other_pane" | "swap_panes" | "preview" | "lightbox" | "analyze" => {
                Self::View
            }
            "palette" | "palette_alt" | "settings" | "quit" | "terminal" => Self::Program,
            _ => Self::Files,
        }
    }

    pub fn name(self) -> &'static str {
        tr(match self {
            Self::Files => later("Files"),
            Self::Going => later("Moving around"),
            Self::Tabs => later("Tabs"),
            Self::View => later("View"),
            Self::Labels => later("Labels"),
            Self::Program => later("Program"),
        })
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Files => "file",
            Self::Going => "compass",
            Self::Tabs => "app-window",
            Self::View => "layout-grid",
            Self::Labels => "tag",
            Self::Program => "terminal",
        }
    }

    pub fn color(self, t: &Theme) -> Color32 {
        hue(t, Self::ALL.iter().position(|g| *g == self).unwrap_or(0))
    }
}

/// A key of the drawing: how wide it is, what it says, and the key itself.
type Cap = (f32, &'static str, Option<Key>);

const fn cap(name: &'static str, key: Key) -> Cap {
    (1.0, name, Some(key))
}

#[rustfmt::skip]
const KEYBOARD: [&[Cap]; 6] = [
    &[(1.5, "Esc", None), cap("F1", Key::F1), cap("F2", Key::F2), cap("F3", Key::F3), cap("F4", Key::F4),
      cap("F5", Key::F5), cap("F6", Key::F6), cap("F7", Key::F7), cap("F8", Key::F8), cap("F9", Key::F9),
      cap("F10", Key::F10), cap("F11", Key::F11), cap("F12", Key::F12), (1.5, "Del", Some(Key::Delete)),
      (1.5, "Home", Some(Key::Home))],
    &[(1.5, "", None), cap("1", Key::Num1), cap("2", Key::Num2), cap("3", Key::Num3), cap("4", Key::Num4),
      cap("5", Key::Num5), cap("6", Key::Num6), cap("7", Key::Num7), cap("8", Key::Num8), cap("9", Key::Num9),
      cap("0", Key::Num0), cap("-", Key::Minus), cap("=", Key::Equals), (1.5, "⌫", Some(Key::Backspace)),
      (1.5, "PgUp", Some(Key::PageUp))],
    &[(1.5, "Tab", Some(Key::Tab)), cap("Q", Key::Q), cap("W", Key::W), cap("E", Key::E), cap("R", Key::R),
      cap("T", Key::T), cap("Y", Key::Y), cap("U", Key::U), cap("I", Key::I), cap("O", Key::O), cap("P", Key::P),
      cap("[", Key::OpenBracket), cap("]", Key::CloseBracket), (1.5, "\\", Some(Key::Backslash)),
      (1.5, "PgDn", Some(Key::PageDown))],
    &[(2.0, "", None), cap("A", Key::A), cap("S", Key::S), cap("D", Key::D), cap("F", Key::F), cap("G", Key::G),
      cap("H", Key::H), cap("J", Key::J), cap("K", Key::K), cap("L", Key::L), cap(";", Key::Semicolon),
      cap("'", Key::Quote), (2.0, "Enter", Some(Key::Enter)), (1.5, "End", Some(Key::End))],
    &[(2.5, "Shift", None), cap("Z", Key::Z), cap("X", Key::X), cap("C", Key::C), cap("V", Key::V),
      cap("B", Key::B), cap("N", Key::N), cap("M", Key::M), cap(",", Key::Comma), cap(".", Key::Period),
      cap("/", Key::Slash), (1.5, "", None), cap("↑", Key::ArrowUp), (1.5, "", None)],
    &[(1.5, "Ctrl", None), (1.5, "Alt", None), (8.5, "Space", Some(Key::Space)), (1.5, "Alt", None),
      cap("←", Key::ArrowLeft), cap("↓", Key::ArrowDown), cap("→", Key::ArrowRight)],
];

/// The keyboard, with the keys that do something together with `held` in the color of
/// their group. Pointing at one says what it does.
pub(crate) fn keyboard(ui: &mut Ui, held: Modifiers, overrides: &BTreeMap<String, String>) {
    let t = theme::current(ui.ctx());
    let s = scale(ui.ctx());
    let all = commands::bindings();
    let mut used: Vec<(Key, Group, &str)> = Vec::new();
    for b in all
        .iter()
        .filter(|b| !b.alias && matches!(b.scope, Scope::Global | Scope::List))
    {
        let (mods, key) = commands::effective(b, overrides);
        let ctrl = |m: Modifiers| m.command || m.ctrl;
        if ctrl(mods) == ctrl(held) && mods.alt == held.alt && mods.shift == held.shift {
            used.push((key, Group::of(b.id), b.label));
        }
    }
    let row = 25.0 * s;
    let rect = canvas(ui, row * KEYBOARD.len() as f32 + 16.0, tr("Keyboard"));
    let widest = KEYBOARD
        .iter()
        .map(|r| r.iter().map(|c| c.0).sum::<f32>())
        .fold(1.0, f32::max);
    let unit = ((rect.width() - 16.0) / widest).min(row * 1.9);
    let left = rect.center().x - unit * widest / 2.0;
    let font = crate::fonts::proportional(ui.ctx(), 11.0);
    for (r, caps) in KEYBOARD.iter().enumerate() {
        let mut x = left;
        let y = rect.top() + 8.0 + row * r as f32;
        for (width, name, key) in caps.iter() {
            let area = Rect::from_min_size(pos2(x, y), vec2(unit * width, row)).shrink(1.5);
            x += unit * width;
            let what = key.and_then(|k| used.iter().find(|u| u.0 == k));
            let down = (*name == "Ctrl" && (held.command || held.ctrl))
                || (*name == "Alt" && held.alt)
                || (*name == "Shift" && held.shift);
            let (fill, line, text) = match what {
                _ if down => (t.text, t.text, t.background),
                Some((_, group, _)) => {
                    let c = group.color(&t);
                    (tint(c, 0.28), c, t.text)
                }
                None => (t.surface, t.border, t.text_muted.gamma_multiply(0.7)),
            };
            ui.painter().rect_filled(area, 4.0, fill);
            ui.painter()
                .rect_stroke(area, 4.0, Stroke::new(1.0, line), egui::StrokeKind::Inside);
            ui.painter()
                .text(area.center(), Align2::CENTER_CENTER, *name, font.clone(), text);
            if let Some((_, group, label)) = what {
                let id = ui.scope_id().with(("key", r, *name));
                let pointed = ui.interact(area, id, Sense::hover());
                pointed.on_hover_text(format!("{label}  ·  {}", group.name()));
            }
        }
    }
}

/// What a plugin adds, from its manifest.
pub(crate) fn plugin(app: &mut App, ui: &mut Ui, icon: &str, m: &ferret_plugins::Manifest) {
    use ferret_plugins::When;
    let language = ferret_core::i18n::current().code();
    let formats: Vec<String> = m
        .previewers
        .iter()
        .flat_map(|p| p.extensions.iter().map(|e| format!(".{e}")))
        .collect();
    let menu: Vec<&str> = m
        .actions
        .iter()
        .filter(|a| matches!(a.when, When::File | When::Dir | When::Any | When::Background))
        .map(|a| a.title_in(language))
        .collect();
    let widgets: Vec<&str> = m.widgets.iter().map(|w| w.title.as_str()).collect();
    let asked = m.consent_needed();
    let asked: Vec<&str> = asked.into_iter().map(crate::plugin_v2::permission_text).collect();
    let (formats, menu, widgets, asked) = (
        formats.join(", "),
        menu.join(", "),
        widgets.join(", "),
        asked.join(", "),
    );
    let mut ends = Vec::new();
    if !formats.is_empty() {
        ends.push(stop("eye", tr("Previews files"), &formats));
    }
    if m.previewers.iter().any(|p| p.directories) {
        ends.push(stop("folder-open", tr("Previews folders"), ""));
    }
    if !menu.is_empty() {
        ends.push(stop("mouse-pointer-click", tr("In the right-click menu"), &menu));
    }
    if m.marks {
        ends.push(stop("circle-dot", tr("In the list"), tr("The state of each file")));
    }
    if !widgets.is_empty() {
        ends.push(stop("layout-dashboard", tr("Its own cards"), &widgets));
    }
    if !asked.is_empty() {
        ends.push(stop("shield", tr("It asks before it can"), &asked));
    }
    if !ends.is_empty() {
        branch(app, ui, &stop(icon, &m.name, ""), &ends);
    }
}

/// The drawing of a page of the guide, if it has one.
pub(crate) fn page(app: &mut App, ui: &mut Ui, page: usize) {
    match page {
        1 => flow(
            app,
            ui,
            &[
                stop("folder-open", tr("Open"), "Enter"),
                stop("search", tr("Find"), "Ctrl+F"),
                stop("eye", tr("Look inside"), "Space"),
                stop("copy", tr("Copy"), "Ctrl+C, Ctrl+V"),
                stop("layout-grid", tr("Change the view"), "Ctrl+1…4"),
                stop("palette", tr("Make it yours"), "Ctrl+,"),
            ],
        ),
        2 => window(ui),
        3 => folders(app, ui),
        4 => views(ui),
        5 => {
            flow(
                app,
                ui,
                &[
                    stop(
                        "mouse-pointer-click",
                        tr("Select"),
                        tr("Click, Ctrl+click, Shift+click"),
                    ),
                    stop("copy", tr("Copy or cut"), "Ctrl+C / Ctrl+X"),
                    stop("folder-open", tr("Open the target folder"), "Enter"),
                    stop("clipboard-paste", tr("Paste"), "Ctrl+V"),
                ],
            );
            ui.add_space(6.0);
            flow(
                app,
                ui,
                &[
                    stop("file", tr("A file"), ""),
                    stop("trash-2", tr("In the trash"), "Delete"),
                    stop("undo-2", tr("Back in its place"), "Ctrl+Z"),
                ],
            );
        }
        6 => flow(
            app,
            ui,
            &[
                stop("file", tr("Original"), tr("Never changed")),
                stop("file-clock", tr("Hidden part"), ".ferret-part"),
                stop("shield-check", tr("Verified"), tr("If you ask for it")),
                stop("file-check", tr("Finished"), tr("Gets its real name")),
            ],
        ),
        7 => branch(
            app,
            ui,
            &stop("search", tr("The search box"), ""),
            &[
                stop("folder", tr("Type"), tr("Filters this folder at once")),
                stop(
                    "folder-tree",
                    tr("Type and press Enter"),
                    tr("Searches every subfolder"),
                ),
                stop("file-search", "content:\"…\"", tr("Searches inside the files")),
            ],
        ),
        8 => branch(
            app,
            ui,
            &stop("eye", tr("Select and look"), ""),
            &[
                stop(
                    "file-text",
                    tr("Text"),
                    tr("The first 2,000 lines, and more if you ask"),
                ),
                stop("image", tr("Images"), tr("The picture and its size")),
                stop("music", tr("Sound and video"), tr("They play right there")),
                stop("folder", tr("Folders"), tr("What they have inside")),
                stop("puzzle", tr("Plugins"), tr("PDF, Office, Markdown, code…")),
            ],
        ),
        9 => swatches(ui),
        10 => {
            let overrides = app.settings.keybindings.clone();
            keyboard(ui, Modifiers::COMMAND, &overrides);
        }
        11 => branch(
            app,
            ui,
            &stop("settings", tr("Settings"), "Ctrl+,"),
            &[
                stop("palette", tr("Themes & Mode"), tr("Colors, fonts and sizes")),
                stop("mouse-pointer-click", tr("Behavior"), tr("Clicks, typing and search")),
                stop("puzzle", tr("Plugins"), tr("More previews and actions")),
                stop("keyboard", tr("Shortcuts"), tr("Your own keys")),
                stop("zap", tr("Copy Engine"), tr("Verifying and conflicts")),
                stop("settings", tr("General"), tr("Language, toolbar and export")),
            ],
        ),
        12 => flow(
            app,
            ui,
            &[
                stop("store", tr("Marketplace"), tr("Choose one")),
                stop("download", tr("Install"), tr("Checked before use")),
                stop("eye", tr("Switch it on"), tr("In its card")),
                stop("book-open", tr("Read its help"), tr("Here, under Plugins")),
            ],
        ),
        _ => {}
    }
}
