//! Files selected with a box drawn over the empty space, and with Ctrl, Shift and Alt.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::Duration;

use crisol::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_core::settings::ViewMode;

struct Case {
    _tmp: tempfile::TempDir,
    h: Harness<'static, App>,
}

fn open(count: usize, view: ViewMode) -> Case {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    for i in 0..count {
        fs::write(root.join(format!("f{i:03}.txt")), "x").unwrap();
    }
    let config = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(vec2(1100.0, 700.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(config)));
    h.state_mut().tab_mut().view = view;
    let mut case = Case { _tmp: tmp, h };
    case.steps(40);
    case
}

impl Case {
    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            self.h.step();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn place(&self, i: usize) -> Rect {
        self.h.get_by_label(&format!("f{i:03}.txt")).rect()
    }

    fn button(&mut self, pos: Pos2, pressed: bool, modifiers: Modifiers) {
        self.h.event(Event::ModifiersChanged(modifiers));
        self.h.event(Event::PointerMoved(pos));
        self.h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        });
        self.steps(1);
    }

    fn press(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
        self.button(from, true, modifiers);
        for i in 1..=6 {
            self.h.event(Event::PointerMoved(from.lerp(to, i as f32 / 6.0)));
            self.steps(1);
        }
    }

    fn drag(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
        self.press(from, to, modifiers);
        self.button(to, false, modifiers);
        self.h.event(Event::ModifiersChanged(Modifiers::NONE));
        self.steps(2);
    }

    fn click(&mut self, i: usize, modifiers: Modifiers) {
        let at = self.place(i).center();
        self.button(at, true, modifiers);
        self.button(at, false, modifiers);
        self.h.event(Event::ModifiersChanged(Modifiers::NONE));
        // Not half of a double click.
        std::thread::sleep(Duration::from_millis(320));
        self.steps(1);
    }

    fn selected(&self) -> Vec<usize> {
        let number = |p: &Path| p.file_stem().unwrap().to_str().unwrap()[1..].parse().unwrap();
        self.h.state().tab().selected.iter().map(|p| number(p)).collect()
    }

    fn shot(&mut self, name: &str) {
        if let Some(out) = std::env::var_os("SHOT_OUT") {
            self.h.render().unwrap().save(Path::new(&out).join(name)).unwrap();
        }
    }
}

/// On the row, far from the name.
fn beside(row: Rect) -> Pos2 {
    pos2(row.left() + 330.0, row.center().y)
}

#[test]
fn a_box_in_the_list() {
    let mut c = open(8, ViewMode::List);
    // From the empty space below, up to the sixth.
    let below = pos2(c.place(0).left() + 200.0, c.place(7).bottom() + 60.0);
    let to = c.place(5).center();
    c.press(below, to, Modifiers::NONE);
    assert_eq!(c.selected(), [5, 6, 7]);
    c.shot("marquee-list.png");
    // It gets smaller too, and Escape leaves it all as it was.
    let nearer = c.place(7).center();
    c.h.event(Event::PointerMoved(nearer));
    c.steps(1);
    assert_eq!(c.selected(), [7]);
    c.h.key_press(egui::Key::Escape);
    c.steps(2);
    assert!(c.selected().is_empty() && c.h.state().marquee.is_none());
    c.button(nearer, false, Modifiers::NONE);

    // From a row, away from its name.
    let (a, b) = (beside(c.place(1)), beside(c.place(3)));
    c.drag(a, b, Modifiers::NONE);
    assert_eq!(c.selected(), [1, 2, 3]);
    assert!(!c.h.state().dnd.is_active());
    // With Ctrl, those that were selected stop being so.
    let (a, b) = (below, beside(c.place(3)));
    c.drag(a, b, Modifiers::COMMAND);
    assert_eq!(c.selected(), [1, 2, 4, 5, 6, 7]);
    // With Shift and with Alt, they are added.
    let (a, b) = (beside(c.place(0)), beside(c.place(0)) + vec2(40.0, 4.0));
    c.drag(a, b, Modifiers::ALT);
    assert_eq!(c.selected(), [0, 1, 2, 4, 5, 6, 7]);
    // A click that misses with Ctrl loses nothing; without it, all.
    c.button(below, true, Modifiers::COMMAND);
    c.button(below, false, Modifiers::COMMAND);
    assert_eq!(c.selected().len(), 7);
    c.h.event(Event::ModifiersChanged(Modifiers::NONE));
    c.button(below, true, Modifiers::NONE);
    c.button(below, false, Modifiers::NONE);
    assert!(c.selected().is_empty());
}

#[test]
fn a_name_is_dragged_and_not_boxed() {
    let mut c = open(6, ViewMode::List);
    let name = c.place(2).left_center() + vec2(45.0, 0.0);
    c.press(name, name + vec2(60.0, 60.0), Modifiers::NONE);
    assert!(c.h.state().dnd.is_active() && c.h.state().marquee.is_none());
    c.button(name, false, Modifiers::NONE);
    // Those selected are taken from anywhere.
    let (a, b) = (beside(c.place(1)), beside(c.place(3)));
    c.drag(a, b, Modifiers::NONE);
    c.press(a, b + vec2(0.0, 30.0), Modifiers::NONE);
    assert!(c.h.state().dnd.is_active() && c.h.state().marquee.is_none());
    assert_eq!(c.selected(), [1, 2, 3]);
}

#[test]
fn the_files_move_under_the_box() {
    let mut c = open(300, ViewMode::List);
    let from = beside(c.place(2));
    c.press(from, pos2(from.x, 690.0), Modifiers::NONE);
    let start = c.selected().len();
    for _ in 0..400 {
        c.steps(1);
        if c.selected().len() == 298 {
            break;
        }
    }
    // Down to the last one, and also those that went out of sight.
    assert!(start < 40, "{start}");
    assert_eq!(c.selected(), (2..300).collect::<Vec<_>>());
}

#[test]
fn a_box_in_the_grid_and_in_the_columns() {
    let mut c = open(12, ViewMode::Grid);
    // From the gap at the corner of the first one to the middle of the second.
    let from = c.place(0).left_top() + vec2(3.0, 40.0);
    let to = c.place(1).center();
    c.press(from, to, Modifiers::NONE);
    c.shot("marquee-grid.png");
    c.button(to, false, Modifiers::NONE);
    assert_eq!(c.selected(), [0, 1]);

    let mut c = open(6, ViewMode::Columns);
    let from = c.place(5).center() + vec2(40.0, 50.0);
    let to = c.place(4).center();
    c.drag(from, to, Modifiers::NONE);
    assert_eq!(c.selected(), [4, 5]);
}

#[test]
fn one_by_one_and_from_one_to_another() {
    let mut c = open(9, ViewMode::List);
    c.click(1, Modifiers::NONE);
    c.click(4, Modifiers::COMMAND);
    c.click(7, Modifiers::COMMAND);
    assert_eq!(c.selected(), [1, 4, 7]);
    c.click(4, Modifiers::COMMAND);
    assert_eq!(c.selected(), [1, 7]);
    for range in [Modifiers::SHIFT, Modifiers::ALT] {
        c.click(2, Modifiers::NONE);
        c.click(5, range);
        assert_eq!(c.selected(), [2, 3, 4, 5]);
        // The other way, from the same one.
        c.click(0, range);
        assert_eq!(c.selected(), [0, 1, 2]);
    }
    // With both, the range is added to what there was.
    c.click(5, Modifiers::COMMAND);
    c.click(7, Modifiers::COMMAND | Modifiers::ALT);
    assert_eq!(c.selected(), [0, 1, 2, 5, 6, 7]);
}
