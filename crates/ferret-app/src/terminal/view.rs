//! The screen of a shell, drawn cell by cell, and what the pointer and the keys do on it.
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use crisol::egui::text::{LayoutJob, TextFormat};
use crisol::egui::{self, Color32, Event, Key, Pos2, Rect, Sense, pos2, vec2};
use crisol::theme::{self, Theme};
use ferret_core::i18n::tr;

use super::keys;
use super::session::{Session, Size};

/// What the screen asks of the panel around it.
pub enum Asked {
    Find,
    NewTab,
    CloseTab,
    Bigger(i8),
    PasteSelected,
}

/// The one widget that has the keys of the shell.
pub fn id() -> egui::Id {
    egui::Id::unique("ferret-terminal-screen")
}

const DARK: [u32; 16] = [
    0x1d1f21, 0xcc6666, 0xa5c261, 0xe5b567, 0x6c99bb, 0xb294bb, 0x6ac1c1, 0xc5c8c6, 0x767a7e, 0xf07178, 0xc3e88d,
    0xffcb6b, 0x82aaff, 0xc792ea, 0x89ddff, 0xffffff,
];
const LIGHT: [u32; 16] = [
    0x24292e, 0xc4262e, 0x22722c, 0x8a5a00, 0x0a5fc4, 0x7b3fb8, 0x0b7285, 0x6a737d, 0x586069, 0xd73a49, 0x2f8a3a,
    0xa66d00, 0x2872e0, 0x8a4fd0, 0x0f8a9e, 0x2f363d,
];

struct Palette {
    basic: [u32; 16],
    text: Color32,
    back: Color32,
}

fn hex(v: u32) -> Color32 {
    let [_, r, g, b] = v.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

impl Palette {
    fn of(t: &Theme, dark: bool) -> Self {
        Self {
            basic: if dark { DARK } else { LIGHT },
            text: t.text,
            back: t.sunken,
        }
    }

    /// The 256 of the terminals: 16 named, a cube of 216 and 24 grays.
    fn indexed(&self, i: u8) -> Color32 {
        match i {
            0..16 => hex(self.basic.get(usize::from(i)).copied().unwrap_or_default()),
            16..232 => {
                let n = i - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Color32::from_rgb(level(n / 36), level(n / 6 % 6), level(n % 6))
            }
            _ => Color32::from_gray(8 + (i - 232) * 10),
        }
    }

    fn color(&self, color: Color, bold: bool) -> Color32 {
        match color {
            Color::Spec(c) => rgb(c),
            Color::Indexed(i) => self.indexed(if bold && i < 8 { i + 8 } else { i }),
            Color::Named(name) => match name {
                NamedColor::Foreground | NamedColor::BrightForeground => self.text,
                NamedColor::Background => self.back,
                NamedColor::DimForeground => self.text.gamma_multiply(0.7),
                other => match u8::try_from(other as usize) {
                    Ok(i) if i < 16 => self.indexed(if bold && i < 8 { i + 8 } else { i }),
                    _ => self.text,
                },
            },
        }
    }
}

/// The size of a cell of a font of that size.
pub fn cell(ctx: &egui::Context, font: f32) -> (egui::FontId, egui::Vec2) {
    let id = crate::fonts::monospace(ctx, font);
    let size = ctx.fonts_mut(|f| vec2(f.glyph_width(&id, 'M'), f.row_height(&id)));
    (id, size.max(vec2(4.0, 8.0)))
}

struct Run {
    column: usize,
    row: usize,
    cells: usize,
    text: String,
    color: Color32,
    underline: bool,
    strike: bool,
    italic: bool,
}

/// Draws the screen in what is left of `ui` and handles the pointer and the keys on it.
pub fn show(ui: &mut egui::Ui, session: &mut Session, font_size: f32, dark: bool) -> Vec<Asked> {
    let t = theme::current(ui.ctx());
    let (font, cell) = cell(ui.ctx(), font_size);
    let outer = ui.available_rect_before_wrap();
    let response = ui.interact(outer, id(), Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Terminal, true, tr("Terminal")));
    let palette = Palette::of(&t, dark);
    ui.painter().rect_filled(outer, 0.0, palette.back);
    let area = outer.shrink2(vec2(6.0, 2.0));
    let fits = |room: f32, one: f32| (room / one).floor().clamp(2.0, 1000.0) as u16;
    session.resize(Size {
        columns: fits(area.width(), cell.x),
        lines: fits(area.height(), cell.y),
    });
    if response.clicked() || response.drag_started() || response.secondary_clicked() {
        response.request_focus();
    }
    let mut asked = Vec::new();
    pointer(ui, session, &response, area, cell, &mut asked);
    let focused = response.has_focus();
    if focused {
        let all = egui::EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id(), all));
        keyboard(ui, session, &mut asked);
    }
    draw(ui, session, &palette, &font, cell, area, focused);
    asked
}

fn draw(
    ui: &egui::Ui,
    session: &Session,
    palette: &Palette,
    font: &egui::FontId,
    cell: egui::Vec2,
    area: Rect,
    focused: bool,
) {
    let t = theme::current(ui.ctx());
    let painter = ui.painter_at(area.expand(2.0));
    let at = |column: usize, row: usize| area.min + vec2(column as f32 * cell.x, row as f32 * cell.y);
    let block = |column: usize, row: usize, cells: usize| {
        Rect::from_min_size(at(column, row), vec2(cells as f32 * cell.x, cell.y))
    };
    let mut runs: Vec<Run> = Vec::new();
    let mut backs: Vec<(usize, usize, usize, Color32)> = Vec::new();
    let (cursor, offset, history, lines) = {
        let term = session.term.lock();
        let content = term.renderable_content();
        let offset = content.display_offset as i32;
        for indexed in content.display_iter {
            let flags = indexed.cell.flags;
            if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let Ok(row) = usize::try_from(indexed.point.line.0 + offset) else {
                continue;
            };
            let column = indexed.point.column.0;
            let cells = if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
            let bold = flags.intersects(Flags::BOLD);
            let mut color = palette.color(indexed.cell.fg, bold);
            let mut back = palette.color(indexed.cell.bg, false);
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut color, &mut back);
            }
            if flags.contains(Flags::DIM) {
                color = color.gamma_multiply(0.7);
            }
            if content.selection.is_some_and(|s| s.contains(indexed.point)) {
                back = t.accent.gamma_multiply(0.45);
            }
            if back != palette.back {
                match backs.last_mut() {
                    Some((c, r, n, b)) if *r == row && *c + *n == column && *b == back => *n += cells,
                    _ => backs.push((column, row, cells, back)),
                }
            }
            let shown = if flags.contains(Flags::HIDDEN) {
                ' '
            } else {
                indexed.cell.c
            };
            let underline = flags.intersects(Flags::ALL_UNDERLINES);
            let strike = flags.contains(Flags::STRIKEOUT);
            let italic = flags.contains(Flags::ITALIC);
            if shown == ' ' && !underline && !strike {
                continue;
            }
            // Letters of the same look that follow each other are laid out at once. What the
            // font may not draw as wide as a cell is put in its own place.
            let plain = shown.is_ascii() && cells == 1;
            match runs.last_mut() {
                Some(run)
                    if plain
                        && run.row == row
                        && run.column + run.cells == column
                        && run.text.is_ascii()
                        && (run.color, run.underline, run.strike, run.italic) == (color, underline, strike, italic) =>
                {
                    run.text.push(shown);
                    run.cells += 1;
                }
                _ => {
                    let mut text = String::from(shown);
                    text.extend(indexed.cell.zerowidth().into_iter().flatten());
                    runs.push(Run {
                        column,
                        row,
                        cells,
                        text,
                        color,
                        underline,
                        strike,
                        italic,
                    });
                }
            }
        }
        let cursor = (content.cursor.shape != CursorShape::Hidden).then(|| {
            let row = usize::try_from(content.cursor.point.line.0 + offset).ok();
            row.map(|row| (content.cursor.point.column.0, row, content.cursor.shape))
        });
        (
            cursor.flatten(),
            offset,
            term.grid().history_size(),
            term.screen_lines(),
        )
    };
    for (column, row, cells, color) in backs {
        painter.rect_filled(block(column, row, cells), 0.0, color);
    }
    if let Some((column, row, shape)) = cursor {
        let place = block(column, row, 1);
        let ink = t.accent;
        match shape {
            _ if !focused => {
                painter.rect_stroke(place, 0.0, egui::Stroke::new(1.0, ink), egui::StrokeKind::Inside);
            }
            CursorShape::Beam => {
                painter.rect_filled(Rect::from_min_size(place.min, vec2(2.0, cell.y)), 0.0, ink);
            }
            CursorShape::Underline => {
                let foot = Rect::from_min_max(pos2(place.left(), place.bottom() - 2.0), place.max);
                painter.rect_filled(foot, 0.0, ink);
            }
            _ => {
                painter.rect_filled(place, 0.0, ink.gamma_multiply(0.6));
            }
        }
    }
    for run in runs {
        let line = |on: bool| {
            if on {
                egui::Stroke::new(1.0, run.color)
            } else {
                egui::Stroke::NONE
            }
        };
        let format = TextFormat {
            font_id: font.clone(),
            color: run.color,
            underline: line(run.underline),
            strikethrough: line(run.strike),
            italics: run.italic,
            ..Default::default()
        };
        let galley = painter.layout_job(LayoutJob::single_section(run.text, format));
        painter.galley(at(run.column, run.row), galley, run.color);
    }
    // Where the view is in what has gone by.
    if offset > 0 && history > 0 {
        let total = (history + lines) as f32;
        let top = area.top() + area.height() * (history as f32 - offset as f32) / total;
        let tall = (area.height() * lines as f32 / total).max(18.0);
        let bar = Rect::from_min_size(pos2(area.right() - 3.0, top), vec2(4.0, tall));
        painter.rect_filled(bar, 2.0, t.text_muted.gamma_multiply(0.6));
    }
}

/// The cell under the pointer, as a place of the grid, and the half it is in.
fn point_at(session: &Session, pos: Pos2, area: Rect, cell: egui::Vec2) -> (Point, Side, usize, usize) {
    let inside = pos - area.min;
    let column = (inside.x / cell.x).floor().max(0.0) as usize;
    let column = column.min(usize::from(session.size.columns).saturating_sub(1));
    let row = (inside.y / cell.y).floor().max(0.0) as usize;
    let row = row.min(usize::from(session.size.lines).saturating_sub(1));
    let side = if (inside.x / cell.x).fract() < 0.5 {
        Side::Left
    } else {
        Side::Right
    };
    let offset = session.term.lock().grid().display_offset() as i32;
    let point = Point::new(Line(row as i32 - offset), Column(column));
    (point, side, column, row)
}

fn pointer(
    ui: &mut egui::Ui,
    session: &mut Session,
    response: &egui::Response,
    area: Rect,
    cell: egui::Vec2,
    asked: &mut Vec<Asked>,
) {
    let mode = *session.term.lock().mode();
    let mods = ui.input(|i| i.modifiers);
    // A program that wants the pointer has it, unless Shift takes it back.
    let taken = mode.intersects(TermMode::MOUSE_MODE) && !mods.shift;
    let report = |session: &mut Session, button: u8, column: usize, row: usize, down: bool| {
        let (x, y) = (column + 1, row + 1);
        let bytes = if mode.contains(TermMode::SGR_MOUSE) {
            let end = if down { 'M' } else { 'm' };
            format!("\x1b[<{button};{x};{y}{end}").into_bytes()
        } else {
            let code = if down { button } else { 3 };
            let byte = |v: usize| 32 + v.min(223) as u8;
            vec![0x1b, b'[', b'M', 32 + code, byte(x), byte(y)]
        };
        session.write(bytes);
    };

    if response.hovered() {
        let scrolled = ui.input(|i| i.smooth_scroll_delta().y);
        let id = self::id().with("scrolled");
        let mut rest: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0) + scrolled;
        let lines = (rest / cell.y).trunc() as i32;
        rest -= lines as f32 * cell.y;
        ui.data_mut(|d| d.insert_temp(id, rest));
        if lines != 0 {
            let at = ui.input(|i| i.pointer.latest_pos()).unwrap_or(area.min);
            let (_, _, column, row) = point_at(session, at, area, cell);
            if taken {
                for _ in 0..lines.unsigned_abs() {
                    report(session, if lines > 0 { 64 } else { 65 }, column, row, true);
                }
            } else if mode.contains(TermMode::ALT_SCREEN) {
                // Pagers and editors have no history: the wheel moves in them.
                let key = if lines > 0 { Key::ArrowUp } else { Key::ArrowDown };
                let one = keys::bytes_of(key, egui::Modifiers::NONE, mode).unwrap_or_default();
                session.write(one.repeat(lines.unsigned_abs() as usize));
            } else {
                session.term.lock().scroll_display(Scroll::Delta(lines));
            }
        }
    }

    let Some(pos) = response.interact_pointer_pos() else {
        return;
    };
    let (point, side, column, row) = point_at(session, pos, area, cell);
    if taken {
        if response.clicked() {
            report(session, 0, column, row, true);
            report(session, 0, column, row, false);
        }
        return;
    }
    let select = |session: &Session, kind: SelectionType| {
        session.term.lock().selection = Some(Selection::new(kind, point, side));
    };
    if response.triple_clicked() {
        select(session, SelectionType::Lines);
    } else if response.double_clicked() {
        select(session, SelectionType::Semantic);
    } else if response.drag_started_by(egui::PointerButton::Primary) {
        // From where the button went down, not from where it was noticed.
        let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
        let (start, start_side, ..) = point_at(session, from, area, cell);
        session.term.lock().selection = Some(Selection::new(SelectionType::Simple, start, start_side));
    } else if response.dragged_by(egui::PointerButton::Primary) {
        if let Some(selection) = &mut session.term.lock().selection {
            selection.update(point, side);
        }
    } else if response.clicked() {
        if mods.command
            && let Some(link) = link_at(session, point)
        {
            let _ = open::that_detached(link);
        }
        session.term.lock().selection = None;
    }

    let selected = session.term.lock().selection_to_string().filter(|s| !s.is_empty());
    response.context_menu(|ui| {
        if ui
            .add_enabled(selected.is_some(), egui::Button::new(tr("Copy")))
            .clicked()
        {
            ui.ctx().copy_text(selected.clone().unwrap_or_default());
            ui.close();
        }
        if ui.button(tr("Paste")).clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            response.request_focus();
            ui.close();
        }
        if ui.button(tr("Write the selected files")).clicked() {
            asked.push(Asked::PasteSelected);
            ui.close();
        }
        ui.separator();
        if ui.button(tr("Search…")).clicked() {
            asked.push(Asked::Find);
            ui.close();
        }
        if ui.button(tr("New Tab")).clicked() {
            asked.push(Asked::NewTab);
            ui.close();
        }
        if ui.button(tr("Close Tab")).clicked() {
            asked.push(Asked::CloseTab);
            ui.close();
        }
    });
}

/// The web address written where the pointer is.
fn link_at(session: &Session, point: Point) -> Option<String> {
    let line = {
        let term = session.term.lock();
        let last = Column(term.columns().saturating_sub(1));
        term.bounds_to_string(Point::new(point.line, Column(0)), Point::new(point.line, last))
    };
    address_at(&line, point.column.0)
}

fn address_at(line: &str, column: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let part = |c: &char| !c.is_whitespace() && !"\"'<>`|".contains(*c);
    if !chars.get(column).is_some_and(part) {
        return None;
    }
    let start = chars.get(..column)?.iter().rposition(|c| !part(c)).map_or(0, |i| i + 1);
    let word: String = chars.get(start..)?.iter().take_while(|c| part(c)).collect();
    let at = word.find("https://").or_else(|| word.find("http://"))?;
    Some(
        word.get(at..)?
            .trim_end_matches(['.', ',', ';', ':', ')', ']'])
            .to_owned(),
    )
}

fn keyboard(ui: &mut egui::Ui, session: &mut Session, asked: &mut Vec<Asked>) {
    let (events, now) = ui.input(|i| (i.events.clone(), i.modifiers));
    let mode = *session.term.lock().mode();
    let selected = session.term.lock().selection_to_string().filter(|s| !s.is_empty());
    for event in events {
        match event {
            Event::Text(text) | Event::Ime(egui::ImeEvent::Commit(text)) => {
                // With Ctrl or Alt the key has said it already.
                if !now.ctrl && !now.alt {
                    session.write(text.into_bytes());
                }
            }
            // egui takes Ctrl+C, X and V for itself: here they are keys, unless with Shift.
            Event::Copy | Event::Cut if now.shift => {
                if let Some(text) = &selected {
                    ui.ctx().copy_text(text.clone());
                }
            }
            Event::Copy => session.write(vec![3]),
            Event::Cut => session.write(vec![24]),
            Event::Paste(text) => {
                let text = text.replace("\r\n", "\r").replace('\n', "\r");
                let bytes = if mode.contains(TermMode::BRACKETED_PASTE) {
                    // What is pasted cannot end the paste by itself.
                    format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).into_bytes()
                } else {
                    text.into_bytes()
                };
                session.write(bytes);
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let ctrl = modifiers.ctrl || modifiers.command;
                if ctrl && modifiers.shift && key == Key::F {
                    asked.push(Asked::Find);
                } else if ctrl && modifiers.shift && key == Key::T {
                    asked.push(Asked::NewTab);
                } else if ctrl && modifiers.shift && key == Key::W {
                    asked.push(Asked::CloseTab);
                } else if ctrl && modifiers.shift && key == Key::Enter {
                    asked.push(Asked::PasteSelected);
                } else if ctrl && matches!(key, Key::Plus | Key::Equals) {
                    asked.push(Asked::Bigger(1));
                } else if ctrl && key == Key::Minus {
                    asked.push(Asked::Bigger(-1));
                } else if modifiers.shift && matches!(key, Key::PageUp | Key::PageDown) {
                    let way = if key == Key::PageUp {
                        Scroll::PageUp
                    } else {
                        Scroll::PageDown
                    };
                    session.term.lock().scroll_display(way);
                } else if let Some(bytes) = keys::bytes_of(key, modifiers, mode) {
                    session.write(bytes);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::address_at;

    #[test]
    fn an_address_is_taken_whole() {
        let line = "see (https://example.com/a?b=1). ok";
        assert_eq!(address_at(line, 10).as_deref(), Some("https://example.com/a?b=1"));
        assert_eq!(address_at(line, 1), None);
        assert_eq!(address_at(line, 90), None);
    }
}
