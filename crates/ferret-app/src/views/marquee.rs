//! The box drawn by dragging over the empty space: what it touches gets selected.
use std::collections::BTreeSet;
use std::path::PathBuf;

use crisol::egui::{self, Pos2, Rect, Vec2, vec2};
use crisol::theme;

use crate::app::App;
use crate::tab::Location;

/// Nearer than this to the top or the bottom, the files move under the box.
const EDGE: f32 = 18.0;
/// How much they move in a second, for each point the pointer is past that.
const PULL: f32 = 14.0;
const FASTEST: f32 = 2400.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    /// Only what is in the box.
    Only,
    /// That too, with Shift or Alt.
    Add,
    /// With Ctrl, what was selected stops being so.
    Swap,
}

/// A box that is being drawn.
pub struct Marquee {
    /// Where the button was pressed, in the window.
    press: Pos2,
    how: How,
    before: BTreeSet<PathBuf>,
    place: Location,
    /// The side of the window it is in and where it begins among the files, however much
    /// they have been moved since then.
    began: Option<(egui::Id, Pos2)>,
    /// The rows it touches.
    rows: Option<Vec<usize>>,
}

/// How the files are laid out: `per_row` in each row, every one of `item` and a step from the
/// next one.
#[derive(Clone, Debug)]
pub(super) struct Layout {
    pub item: Vec2,
    pub step: Vec2,
    pub per_row: usize,
    /// With headings between them: the top of each line of files, its first one and how many.
    pub lines: Vec<(f32, usize, usize)>,
    /// Each one in its own place, when they are not all the same.
    pub places: Vec<Rect>,
}

impl Layout {
    pub fn rows(width: f32, height: f32) -> Self {
        Self {
            item: vec2(width, height),
            step: vec2(width, height),
            per_row: 1,
            lines: Vec::new(),
            places: Vec::new(),
        }
    }

    /// The files that a box touches, also those that are not in sight.
    fn touched(&self, area: Rect, count: usize) -> Vec<usize> {
        if !self.places.is_empty() {
            let inside = self.places.iter().enumerate().filter(|(_, r)| r.intersects(area));
            return inside.map(|(i, _)| i).filter(|i| *i < count).collect();
        }
        let along = |from: f32, to: f32, item: f32, step: f32, most: usize| {
            let first = ((from - item) / step).ceil().max(0.0) as usize;
            let last = (to / step).floor();
            let end = if last < 0.0 { 0 } else { (last as usize + 1).min(most) };
            first..end
        };
        let across = along(area.left(), area.right(), self.item.x, self.step.x, self.per_row);
        if !self.lines.is_empty() {
            return self
                .lines
                .iter()
                .filter(|(top, ..)| *top <= area.bottom() && top + self.item.y >= area.top())
                .flat_map(|(_, first, n)| across.clone().take_while(move |c| c < n).map(move |c| first + c))
                .filter(|i| *i < count)
                .collect();
        }
        let lines = count.div_ceil(self.per_row.max(1));
        along(area.top(), area.bottom(), self.item.y, self.step.y, lines)
            .flat_map(|line| across.clone().map(move |c| line * self.per_row + c))
            .filter(|i| *i < count)
            .collect()
    }
}

impl App {
    /// The button was pressed over nothing and the pointer has moved.
    pub(super) fn start_marquee(&mut self, ui: &egui::Ui) {
        let touch = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(egui::Id::unique("ferret-touch")))
            .unwrap_or(false);
        let (press, mods) = ui.input(|i| (i.pointer.press_origin(), i.modifiers));
        // With a finger, that moves the files.
        let Some(press) = press.filter(|_| !touch && !self.dnd.is_active()) else {
            return;
        };
        self.marquee = Some(Marquee {
            press,
            how: if mods.command {
                How::Swap
            } else if mods.shift || mods.alt {
                How::Add
            } else {
                How::Only
            },
            before: self.tab().selected.clone(),
            place: self.tab().location.clone(),
            began: None,
            rows: None,
        });
    }

    /// A drag that begins on a file, but neither on its icon nor on its name, draws a box. One
    /// that is selected is taken from anywhere.
    pub(super) fn marquee_from_item(&mut self, ui: &egui::Ui, response: &egui::Response, selected: bool, solid: Rect) {
        if response.drag_started_by(egui::PointerButton::Primary)
            && !selected
            && ui
                .input(|i| i.pointer.press_origin())
                .is_some_and(|p| !solid.contains(p))
        {
            self.start_marquee(ui);
        }
    }

    /// Where the files go when the box is at the edge.
    pub(super) fn marquee_scrolled(&mut self, side: egui::Id, scroll: egui::ScrollArea) -> egui::ScrollArea {
        let here = self
            .marquee
            .as_ref()
            .and_then(|m| m.began)
            .is_some_and(|(began, _)| began == side);
        match self.marquee_scroll.take_if(|_| here) {
            Some(offset) => scroll.vertical_scroll_offset(offset),
            None => scroll,
        }
    }

    /// Follows the pointer: selects, moves the files at the edges and draws the box. Goes after
    /// the files, with the scroll area they are in.
    pub(super) fn follow_marquee<R>(
        &mut self,
        ui: &egui::Ui,
        side: egui::Id,
        layout: Layout,
        output: &egui::scroll_area::ScrollAreaOutput<R>,
    ) {
        let Some(mut m) = self.marquee.take() else {
            return;
        };
        let view = output.inner_rect;
        let origin = view.min - vec2(0.0, output.state.clamped_offset().y);
        let (began_in, from) = *m.began.get_or_insert((side, (m.press - origin).to_pos2()));
        if began_in != side {
            self.marquee = Some(m);
            return;
        }
        let (mouse, down, escape, dt) = ui.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.primary_down(),
                i.key_pressed(egui::Key::Escape),
                i.stable_dt.min(0.1),
            )
        });
        if m.place != self.tab().location {
            return;
        }
        if escape {
            ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            self.tab_mut().selected = m.before;
            return;
        }
        let Some(mouse) = mouse else { return };
        let to = (mouse - origin).to_pos2();
        let area = Rect::from_two_pos(from, to);
        let rows = layout.touched(area, self.tab().visible.len());
        if m.rows.as_ref() != Some(&rows) {
            let tab = self.tab();
            let touched = rows
                .iter()
                .filter_map(|r| tab.visible_entry(*r))
                .map(|e| e.path.clone())
                .collect::<BTreeSet<_>>();
            self.tab_mut().selected = match m.how {
                How::Only => touched,
                How::Add => m.before.union(&touched).cloned().collect(),
                How::Swap => m.before.symmetric_difference(&touched).cloned().collect(),
            };
            m.rows = Some(rows);
            // What was drawn before it has the selection of a moment ago.
            ui.ctx().request_repaint();
        }
        if !down {
            // A range that is asked for afterwards goes from the end where the box began.
            if let Some(rows) = m.rows.filter(|r| !r.is_empty()) {
                let (first, last) = (rows.first().copied(), rows.last().copied());
                let tab = self.tab_mut();
                (tab.anchor, tab.cursor) = if from.y <= to.y { (first, last) } else { (last, first) };
            }
            return;
        }
        let past = (mouse.y - (view.bottom() - EDGE)).max(0.0) - ((view.top() + EDGE) - mouse.y).max(0.0);
        // Not for a short drag that begins and ends at the edge.
        if past != 0.0 && (mouse.y - m.press.y) * past > 0.0 {
            let most = (output.content_size.y - view.height()).max(0.0);
            let offset = output.state.clamped_offset().y;
            let next = (offset + (past * PULL).clamp(-FASTEST, FASTEST) * dt).clamp(0.0, most);
            if next != offset {
                self.marquee_scroll = Some(next);
            }
            ui.ctx().request_repaint();
        }
        let accent = theme::current(ui.ctx()).accent;
        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
        ui.painter().with_clip_rect(view.intersect(ui.clip_rect())).rect(
            area.translate(origin.to_vec2()),
            2,
            accent.gamma_multiply(0.16),
            egui::Stroke::new(1.0, accent.gamma_multiply(0.9)),
            egui::StrokeKind::Inside,
        );
        self.marquee = Some(m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crisol::egui::pos2;

    #[test]
    fn a_box_touches_rows_and_tiles() {
        let of = |x0, y0, x1, y1| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
        let list = Layout::rows(300.0, 20.0);
        assert_eq!(list.touched(of(10.0, 25.0, 50.0, 65.0), 10), [1, 2, 3]);
        assert_eq!(list.touched(of(10.0, 185.0, 50.0, 900.0), 10), [9]);
        assert!(list.touched(of(10.0, 205.0, 50.0, 900.0), 10).is_empty());
        assert!(list.touched(of(10.0, -50.0, 50.0, -5.0), 10).is_empty());
        assert!(list.touched(of(310.0, 25.0, 350.0, 65.0), 10).is_empty());
        let grid = Layout {
            item: vec2(100.0, 100.0),
            step: vec2(110.0, 110.0),
            per_row: 3,
            lines: Vec::new(),
            places: Vec::new(),
        };
        assert_eq!(grid.touched(of(120.0, 50.0, 230.0, 150.0), 8), [1, 2, 4, 5]);
        // Between two tiles there is nothing, and the last row is not full.
        assert!(grid.touched(of(102.0, 10.0, 108.0, 90.0), 8).is_empty());
        assert_eq!(grid.touched(of(0.0, 230.0, 330.0, 300.0), 8), [6, 7]);
    }
}
