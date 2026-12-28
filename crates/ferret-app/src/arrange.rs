//! The pages of a document as small pictures, to put them in order by hand, take some away and
//! turn them. A plugin that offers it (`arrange`, API 4) saves the result.
use std::collections::BTreeSet;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, Key, Modifiers, Rect, Sense, Stroke, Vec2, pos2, vec2};
use ferret_core::i18n::tr;
use ferret_core::trf;

use crate::button::Button;
use crate::lazy_pages::LazyPages;

/// The room of a page, and what goes around it.
const SHEET: Vec2 = vec2(150.0, 200.0);
const CELL: Vec2 = vec2(182.0, 246.0);
/// Changes that can be undone.
const MAX_UNDO: usize = 100;

/// A page of the document, from 0, and how much it is turned to the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sheet {
    page: usize,
    turn: u16,
}

pub struct Arrange {
    sheets: Vec<Sheet>,
    /// Places in the new order.
    pub chosen: BTreeSet<usize>,
    anchor: usize,
    before: Vec<Vec<Sheet>>,
    /// On screen. It is kept while the document is, so that nothing is lost on the way.
    pub open: bool,
}

impl Arrange {
    pub fn new(pages: usize) -> Self {
        Self {
            sheets: (0..pages).map(|page| Sheet { page, turn: 0 }).collect(),
            chosen: BTreeSet::new(),
            anchor: 0,
            before: Vec::new(),
            open: true,
        }
    }

    pub fn len(&self) -> usize {
        self.sheets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sheets.is_empty()
    }

    fn remember(&mut self) {
        if self.before.len() == MAX_UNDO {
            self.before.remove(0);
        }
        self.before.push(self.sheets.clone());
    }

    pub fn undo(&mut self) {
        if let Some(sheets) = self.before.pop() {
            self.sheets = sheets;
            self.chosen.clear();
        }
    }

    /// Takes the chosen ones away. One page has to stay.
    pub fn remove(&mut self) {
        if self.chosen.is_empty() || self.chosen.len() >= self.sheets.len() {
            return;
        }
        self.remember();
        let chosen = std::mem::take(&mut self.chosen);
        let mut place = 0;
        self.sheets.retain(|_| {
            place += 1;
            !chosen.contains(&(place - 1))
        });
        self.anchor = 0;
    }

    pub fn turn(&mut self, degrees: u16) {
        if self.chosen.is_empty() {
            return;
        }
        self.remember();
        for place in &self.chosen {
            if let Some(sheet) = self.sheets.get_mut(*place) {
                sheet.turn = (sheet.turn + degrees) % 360;
            }
        }
    }

    /// Puts the chosen ones together before the page that is now in `at`.
    pub fn move_to(&mut self, at: usize) {
        let (mut taken, mut rest) = (Vec::new(), Vec::new());
        let mut before = 0;
        for (place, sheet) in self.sheets.iter().enumerate() {
            if self.chosen.contains(&place) {
                taken.push(*sheet);
            } else {
                before += usize::from(place < at);
                rest.push(*sheet);
            }
        }
        let count = taken.len();
        rest.splice(before..before, taken);
        if rest != self.sheets {
            self.remember();
            self.sheets = rest;
        }
        self.chosen = (before..before + count).collect();
        self.anchor = before;
    }

    /// The order for the plugin: `3, 1-2@90` is the third page, and the first two turned.
    pub fn order(&self) -> String {
        let mut out: Vec<String> = Vec::new();
        let mut rest = self.sheets.as_slice();
        while let Some(first) = rest.first() {
            let next = |(i, s): &(usize, &Sheet)| s.turn == first.turn && s.page == first.page + i;
            let count = rest.iter().enumerate().take_while(next).count().max(1);
            let mut item = (first.page + 1).to_string();
            if count > 1 {
                item += &format!("-{}", first.page + count);
            }
            if first.turn > 0 {
                item += &format!("@{}", first.turn);
            }
            out.push(item);
            rest = &rest[count..];
        }
        out.join(",")
    }

    fn click(&mut self, place: usize, keys: Modifiers) {
        if keys.shift {
            let (from, to) = (self.anchor.min(place), self.anchor.max(place));
            if !keys.command {
                self.chosen.clear();
            }
            self.chosen.extend(from..=to);
            return;
        }
        if !keys.command {
            self.chosen = [place].into();
        } else if !self.chosen.remove(&place) {
            self.chosen.insert(place);
        }
        self.anchor = place;
    }

    /// The keys, that are all for it while it is on screen.
    pub(crate) fn keys(&mut self, ctx: &egui::Context) {
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(Modifiers::NONE, Key::Escape) {
            if self.chosen.is_empty() {
                self.open = false;
            }
            self.chosen.clear();
        } else if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace) {
            self.remove();
        } else if pressed(Modifiers::COMMAND, Key::A) {
            self.chosen = (0..self.sheets.len()).collect();
        } else if pressed(Modifiers::COMMAND, Key::Z) {
            self.undo();
        }
    }

    /// What can be done, from the right of a bar. True to save it.
    pub(crate) fn bar(&mut self, ui: &mut egui::Ui, icons: &mut crisol::Icons) -> bool {
        let back = Button::new(tr("Back to reading")).size(Size::Sm);
        if back.variant(ButtonVariant::Ghost).show(ui).clicked() {
            self.open = false;
        }
        let changed = !self.before.is_empty();
        let save = Button::new(tr("Save a copy")).size(Size::Sm);
        let save = ui.add_enabled_ui(changed, |ui| save.show(ui).clicked()).inner;
        ui.separator();
        let some = !self.chosen.is_empty();
        let not_all = some && self.chosen.len() < self.sheets.len();
        let mut button = |icon, name, on: bool| {
            let button = IconButton::new(icon, name);
            ui.add_enabled_ui(on, |ui| button.show(ui, icons).clicked()).inner
        };
        if button("undo-2", tr("Undo (Ctrl+Z)"), changed) {
            self.undo();
        }
        if button("trash-2", tr("Take away (Del)"), not_all) {
            self.remove();
        }
        if button("rotate-cw", tr("Turn right"), some) {
            self.turn(90);
        }
        if button("rotate-ccw", tr("Turn left"), some) {
            self.turn(270);
        }
        ui.separator();
        let text = if some {
            trf!("{n} of {total} pages", n = self.chosen.len(), total = self.sheets.len())
        } else {
            tr("Drag the pages to put them in order").to_owned()
        };
        ui.weak(text);
        save
    }

    /// The pages in their new order.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, pages: &mut LazyPages) {
        let scroll = egui::ScrollArea::vertical()
            .id_salt("arrange")
            .auto_shrink([false, false]);
        scroll.show(ui, |ui| {
            let width = ui.available_width();
            let columns = ((width / CELL.x) as usize).max(1);
            let rows = self.sheets.len().div_ceil(columns);
            let (_, area) = ui.allocate_space(vec2(width, rows as f32 * CELL.y + 24.0));
            let origin = pos2(area.center().x - columns as f32 * CELL.x / 2.0, area.top() + 12.0);
            let view = ui.clip_rect();
            // A click where there is no page chooses none.
            let empty = ui.interact(area.union(view), ui.scope_id().with("arrange-none"), Sense::click());
            if empty.clicked() {
                self.chosen.clear();
            }
            let row_at = |y: f32| (((y - origin.y) / CELL.y).max(0.0) as usize).min(rows);
            let seen = row_at(view.top()) * columns..((row_at(view.bottom()) + 1) * columns).min(self.sheets.len());
            let shown: Vec<usize> = self.sheets[seen.clone()].iter().map(|s| s.page).collect();
            pages.small(ui.ctx(), &shown, SHEET.x);

            let accent = crisol::theme::current(ui.ctx()).accent;
            let pointer = ui.ctx().pointer_latest_pos();
            let keys = ui.input(|i| i.modifiers);
            let (mut dragged, mut dropped, mut clicked) = (false, false, None);
            for place in seen {
                let sheet = self.sheets[place];
                let corner = origin + vec2((place % columns) as f32, (place / columns) as f32) * CELL;
                let cell = Rect::from_min_size(corner, CELL).shrink(6.0);
                // The page and not the place: it goes on being the same one when it moves.
                let id = ui.scope_id().with(("sheet", sheet.page));
                let resp = ui.interact(cell, id, Sense::click_and_drag());
                let chosen = self.chosen.contains(&place);
                let name = trf!("Page {x}", x = sheet.page + 1);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &name));
                if resp.clicked() {
                    clicked = Some(place);
                }
                if resp.drag_started() && !chosen {
                    self.chosen = [place].into();
                    self.anchor = place;
                }
                dragged |= resp.dragged();
                dropped |= resp.drag_stopped();
                let painter = ui.painter();
                if chosen || resp.hovered() {
                    painter.rect_filled(cell, 6, accent.gamma_multiply(if chosen { 0.25 } else { 0.08 }));
                }
                let [w, h] = pages.size(sheet.page);
                let size = if sheet.turn.is_multiple_of(180) {
                    vec2(w, h)
                } else {
                    vec2(h, w)
                };
                let size = size * (SHEET.x / size.x).min(SHEET.y / size.y);
                let middle = pos2(cell.center().x, cell.top() + 6.0 + SHEET.y / 2.0);
                let rect = Rect::from_center_size(middle, size);
                let see = if chosen && resp.dragged() { 0.5 } else { 1.0 };
                match pages.picture(sheet.page) {
                    Some(id) => {
                        painter.add(turned(id, rect, sheet.turn, Color32::WHITE.gamma_multiply(see)));
                    }
                    None => {
                        painter.rect_filled(rect, 0, ui.visuals().extreme_bg_color);
                    }
                }
                let line = if chosen {
                    Stroke::new(2.0, accent)
                } else {
                    Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
                };
                painter.rect_stroke(rect, 0, line, egui::StrokeKind::Outside);
                painter.text(
                    pos2(cell.center().x, cell.bottom() - 12.0),
                    egui::Align2::CENTER_CENTER,
                    (sheet.page + 1).to_string(),
                    crate::fonts::proportional(ui.ctx(), 12.0),
                    ui.visuals().text_color(),
                );
            }
            if let Some(place) = clicked {
                self.click(place, keys);
            }
            let Some(pointer) = pointer.filter(|_| dragged || dropped) else {
                return;
            };
            // Between two pages: where they would go.
            let row = row_at(pointer.y).min(rows.saturating_sub(1));
            let column = ((pointer.x - origin.x) / CELL.x + 0.5).clamp(0.0, columns as f32) as usize;
            let at = (row * columns + column).min(self.sheets.len());
            if dropped {
                self.move_to(at);
                return;
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            let x = origin.x + (at - row * columns) as f32 * CELL.x;
            let y = origin.y + row as f32 * CELL.y;
            ui.painter()
                .vline(x, y + 6.0..=y + CELL.y - 6.0, Stroke::new(3.0, accent));
            // At the edge, the rest comes.
            let by = if pointer.y < view.top() + 40.0 {
                14.0
            } else if pointer.y > view.bottom() - 40.0 {
                -14.0
            } else {
                return;
            };
            ui.scroll_with_delta_animation(vec2(0.0, by), egui::style::ScrollAnimation::none());
            ui.ctx().request_repaint();
        });
    }
}

/// A picture turned to the right by quarters.
fn turned(id: egui::TextureId, rect: Rect, turn: u16, tint: Color32) -> egui::Mesh {
    let mut mesh = egui::Mesh::with_texture(id);
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    let whole = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
    let quarters = usize::from(turn / 90);
    for (i, pos) in corners.into_iter().enumerate() {
        let uv = whole[(i + 4 - quarters % 4) % 4];
        mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: tint });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_moved_together_and_it_is_undone() {
        let mut a = Arrange::new(6);
        assert_eq!(a.order(), "1-6");
        a.chosen = [0, 2].into();
        a.move_to(5);
        assert_eq!(a.order(), "2,4-5,1,3,6");
        assert_eq!(a.chosen, [3, 4].into());
        a.turn(270);
        a.turn(180);
        assert_eq!(a.order(), "2,4-5,1@90,3@90,6");
        a.remove();
        assert_eq!(a.order(), "2,4-6");
        // One has to stay.
        a.chosen = (0..4).collect();
        a.remove();
        assert_eq!(a.len(), 4);
        for _ in 0..9 {
            a.undo();
        }
        assert_eq!(a.order(), "1-6");
    }

    #[test]
    fn left_where_they_were_nothing_changes() {
        let mut a = Arrange::new(4);
        a.chosen = [1, 2].into();
        for at in 1..=3 {
            a.move_to(at);
        }
        assert!(a.before.is_empty());
        a.move_to(4);
        assert_eq!(a.order(), "1,4,2-3");
    }

    #[test]
    fn chosen_with_the_keys_as_files_are() {
        let mut a = Arrange::new(9);
        a.click(2, Modifiers::NONE);
        a.click(5, Modifiers::SHIFT);
        a.click(8, Modifiers::COMMAND);
        a.click(3, Modifiers::COMMAND);
        assert_eq!(a.chosen, [2, 4, 5, 8].into());
        a.click(1, Modifiers::NONE);
        assert_eq!(a.chosen, [1].into());
    }
}
