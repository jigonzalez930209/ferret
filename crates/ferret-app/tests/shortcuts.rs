//! Every shortcut, the clipboard keys, the mouse side buttons and the size of every
//! menu, driven through the real input path (key events, pointer events, clicks).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui::{self, Event, Key, Modifiers, PointerButton};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_core::settings::ViewMode;

fn fixture(root: &Path) -> PathBuf {
    let dir = root.join("work");
    fs::create_dir_all(dir.join("inbox")).unwrap();
    fs::create_dir_all(dir.join("dest")).unwrap();
    fs::write(dir.join("alpha.txt"), "alpha\n").unwrap();
    fs::write(dir.join("beta.txt"), "beta\n").unwrap();
    dir
}

fn harness(tmp: &Path, start: PathBuf) -> Harness<'static, App> {
    let config = tmp.join("config");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(config)));
    settle(&mut h);
    h
}

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..30 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn key(h: &mut Harness<'_, App>, modifiers: Modifiers, k: Key) {
    h.key_press_modifiers(modifiers, k);
    settle(h);
}

fn select(h: &mut Harness<'_, App>, name: &str) {
    h.get_by_label(name).click();
    settle(h);
}

fn names(h: &Harness<'_, App>) -> Vec<String> {
    let tab = h.state().tab();
    (0..tab.visible.len())
        .filter_map(|i| tab.visible_entry(i).map(|e| e.name.clone()))
        .collect()
}

fn dir(h: &Harness<'_, App>) -> PathBuf {
    h.state().tab().location.dir().unwrap().to_path_buf()
}

/// Waits for background copies to finish and the listing to reload.
fn wait_for(what: &str, h: &mut Harness<'_, App>, mut done: impl FnMut(&Harness<'_, App>) -> bool) {
    for _ in 0..200 {
        if done(h) {
            return;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    panic!("{what}: not reached");
}

#[test]
fn keyboard_shortcuts() {
    let tmp = tempfile::tempdir().unwrap();
    let work = fixture(tmp.path());
    let mut h = harness(tmp.path(), work.clone());
    let ctrl = Modifiers::COMMAND;
    let alt = Modifiers::ALT;

    // Views.
    for (k, v) in [
        (Key::Num2, ViewMode::Grid),
        (Key::Num3, ViewMode::Columns),
        (Key::Num1, ViewMode::List),
    ] {
        key(&mut h, ctrl, k);
        assert_eq!(h.state().tab().view, v);
    }
    // Hidden files, sidebar, previewer.
    let hidden = h.state().settings.show_hidden;
    key(&mut h, ctrl, Key::H);
    assert_ne!(h.state().settings.show_hidden, hidden);
    key(&mut h, ctrl, Key::H);
    let sidebar = h.state().sidebar;
    key(&mut h, Modifiers::NONE, Key::F9);
    assert_ne!(h.state().sidebar, sidebar);
    key(&mut h, Modifiers::NONE, Key::F9);
    let preview = h.state().settings.show_preview;
    key(&mut h, Modifiers::NONE, Key::Space);
    assert_ne!(h.state().settings.show_preview, preview);
    key(&mut h, Modifiers::NONE, Key::Space);

    // Tabs.
    key(&mut h, ctrl, Key::T);
    assert_eq!(h.state().tabs.len(), 2);
    key(&mut h, alt, Key::Num1);
    assert_eq!(h.state().active, 0);
    key(&mut h, alt, Key::Num2);
    assert_eq!(h.state().active, 1);
    key(&mut h, ctrl, Key::W);
    assert_eq!(h.state().tabs.len(), 1);

    // Navigation: Enter opens, Alt+Up / Backspace go up, Alt+Left / Alt+Right history.
    select(&mut h, "inbox");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(dir(&h), work.join("inbox"));
    key(&mut h, alt, Key::ArrowUp);
    assert_eq!(dir(&h), work);
    key(&mut h, alt, Key::ArrowLeft);
    assert_eq!(dir(&h), work.join("inbox"));
    key(&mut h, alt, Key::ArrowRight);
    assert_eq!(dir(&h), work);
    key(&mut h, alt, Key::ArrowLeft);
    key(&mut h, Modifiers::NONE, Key::Backspace);
    assert_eq!(dir(&h), work);

    // Arrow keys move the cursor and selection.
    key(&mut h, Modifiers::NONE, Key::Home);
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(h.state().tab().cursor, Some(1));
    key(&mut h, Modifiers::NONE, Key::End);
    assert_eq!(h.state().tab().cursor, Some(names(&h).len() - 1));

    // Select all.
    key(&mut h, ctrl, Key::A);
    assert_eq!(h.state().tab().selected.len(), names(&h).len());

    // Dialogs: new folder, new file, rename, details, settings, location, find.
    key(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::N);
    assert!(h.state().prompt.is_some(), "Ctrl+Shift+N asks for a folder name");
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.state().prompt.is_none(), "Escape closes the prompt");
    key(&mut h, Modifiers::COMMAND | Modifiers::ALT, Key::N);
    assert!(h.state().prompt.is_some(), "Ctrl+Alt+N asks for a file name");
    key(&mut h, Modifiers::NONE, Key::Escape);
    select(&mut h, "alpha.txt");
    key(&mut h, Modifiers::NONE, Key::F2);
    assert!(h.state().tab().rename.is_some(), "F2 renames inline");
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.state().tab().rename.is_none());
    key(&mut h, alt, Key::Enter);
    assert!(h.state().details.is_some(), "Alt+Enter opens details");
    h.state_mut().details = None;
    settle(&mut h);
    key(&mut h, ctrl, Key::Comma);
    assert!(h.state().settings_open, "Ctrl+, opens settings");
    h.state_mut().settings_open = false;
    settle(&mut h);
    key(&mut h, ctrl, Key::L);
    assert!(h.state().path_edit.is_some(), "Ctrl+L edits the path");
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.state().path_edit.is_none());
    key(&mut h, ctrl, Key::F);
    settle(&mut h);
    assert!(
        h.state().focus_filter || h.ctx.memory(|m| m.focused().is_some()),
        "Ctrl+F focuses the filter"
    );
    key(&mut h, Modifiers::NONE, Key::Escape);

    // Delete asks before deleting permanently; Delete moves to trash (not run here,
    // the trash belongs to the user).
    select(&mut h, "beta.txt");
    key(&mut h, Modifiers::SHIFT, Key::Delete);
    assert!(h.state().confirm_delete.is_some(), "Shift+Delete asks for confirmation");
    h.state_mut().confirm_delete = None;
    settle(&mut h);

    // Ctrl+R reloads and picks up external changes.
    fs::write(work.join("gamma.txt"), "g").unwrap();
    key(&mut h, ctrl, Key::R);
    assert!(names(&h).contains(&"gamma.txt".to_owned()));
}

#[test]
fn clipboard_copy_cut_paste() {
    let tmp = tempfile::tempdir().unwrap();
    let work = fixture(tmp.path());
    let mut h = harness(tmp.path(), work.clone());

    // egui-winit delivers Ctrl+C / Ctrl+V as Copy / Paste events, not key presses.
    select(&mut h, "alpha.txt");
    h.event(Event::Copy);
    settle(&mut h);
    let clip = h.state().clipboard.clone().expect("Ctrl+C fills the clipboard");
    assert!(!clip.cut);
    let text = clip.paths[0].to_string_lossy().into_owned();
    select(&mut h, "dest");
    key(&mut h, Modifiers::NONE, Key::Enter);
    h.event(Event::Paste(text));
    settle(&mut h);
    wait_for("copy", &mut h, |h| names(h).contains(&"alpha.txt".to_owned()));
    assert!(work.join("dest/alpha.txt").exists());
    assert!(work.join("alpha.txt").exists(), "copy keeps the source");

    // Cut + paste moves. (Close the finished copier window: it sits over the list.)
    h.state_mut().copies.clear();
    key(&mut h, Modifiers::ALT, Key::ArrowUp);
    select(&mut h, "beta.txt");
    h.event(Event::Cut);
    settle(&mut h);
    assert!(h.state().clipboard.as_ref().unwrap().cut);
    select(&mut h, "inbox");
    key(&mut h, Modifiers::NONE, Key::Enter);
    h.event(Event::Paste(work.join("beta.txt").to_string_lossy().into_owned()));
    wait_for("move", &mut h, |_| {
        work.join("inbox/beta.txt").exists() && !work.join("beta.txt").exists()
    });

    // Files copied in another file manager (GNOME format) paste here too.
    let outside = tmp.path().join("outside.txt");
    fs::write(&outside, "x").unwrap();
    h.event(Event::Paste(format!(
        "x-special/gnome-copied-files\ncopy\nfile://{}",
        outside.display()
    )));
    wait_for("gnome", &mut h, |_| work.join("inbox/outside.txt").exists());
    assert!(outside.exists());
}

#[test]
fn mouse_side_buttons_navigate() {
    let tmp = tempfile::tempdir().unwrap();
    let work = fixture(tmp.path());
    let mut h = harness(tmp.path(), work.clone());
    select(&mut h, "inbox");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(dir(&h), work.join("inbox"));
    let pos = egui::pos2(600.0, 400.0);
    for (button, expect) in [
        (PointerButton::Extra1, work.clone()),
        (PointerButton::Extra2, work.join("inbox")),
    ] {
        h.event(Event::PointerMoved(pos));
        h.event(Event::PointerButton {
            pos,
            button,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.event(Event::PointerButton {
            pos,
            button,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        settle(&mut h);
        assert_eq!(dir(&h), expect, "{button:?}");
    }
}

/// Opens every menu and measures it: all rows of a menu share one width, the popup
/// hugs its rows, and every row has an icon (the definitions are checked directly).
#[test]
fn menus_are_measured() {
    let tmp = tempfile::tempdir().unwrap();
    let work = fixture(tmp.path());
    let mut h = harness(tmp.path(), work);
    select(&mut h, "alpha.txt");
    let ctx = h.ctx.clone();
    let alpha = h.state().tab().visible_entry(2).cloned().unwrap();
    let defs = {
        let a = h.state();
        vec![
            ("File", a.file_menu()),
            ("Edit", a.edit_menu()),
            ("View", a.view_menu()),
            ("Go", a.go_menu()),
            ("Help", a.help_menu()),
            ("item", a.item_menu_def(&alpha)),
            ("background", a.background_menu_def()),
        ]
    };
    for (name, menu) in &defs {
        for e in &menu.entries {
            if let ferret_app::menu::Entry::Item { icon, label, .. } = e {
                assert!(!icon.is_empty(), "{name}: {label} has no icon");
            }
        }
        assert_ne!(
            menu.entries.last(),
            Some(&ferret_app::menu::Entry::Separator),
            "{name} ends in a separator"
        );
    }
    for (name, menu) in defs.into_iter().take(5) {
        let expected = ferret_app::menu::expected_size(&menu, &ctx);
        h.get_by_label(name).click();
        settle(&mut h);
        let rows: Vec<egui::Rect> = h.get_all_by_role(Role::MenuItem).map(|n| n.rect()).collect();
        assert_eq!(
            rows.len(),
            menu.entries
                .iter()
                .filter(|e| matches!(e, ferret_app::menu::Entry::Item { .. }))
                .count(),
            "{name} rows"
        );
        for r in &rows {
            assert!(
                (r.width() - expected.x).abs() < 0.5,
                "{name}: row {r:?} vs width {}",
                expected.x
            );
        }
        let top = rows.iter().map(|r| r.top()).fold(f32::MAX, f32::min);
        let bottom = rows.iter().map(|r| r.bottom()).fold(f32::MIN, f32::max);
        assert!(
            (bottom - top - expected.y).abs() < 1.0,
            "{name}: height {} vs {}",
            bottom - top,
            expected.y
        );
        assert!(expected.x < 360.0, "{name}: {} wide", expected.x);
        if let Some(out) = std::env::var_os("FERRET_SCREENSHOTS") {
            let out = PathBuf::from(out);
            fs::create_dir_all(&out).unwrap();
            h.render().unwrap().save(out.join(format!("menu-{name}.png"))).unwrap();
        }
        h.key_press(Key::Escape);
        settle(&mut h);
    }
}

/// Dragging empty title-bar space moves the window; the menus and window buttons are
/// still clickable.
#[test]
fn title_bar_drag_area() {
    let tmp = tempfile::tempdir().unwrap();
    let work = fixture(tmp.path());
    let mut h = harness(tmp.path(), work);
    // Empty space left of the centered title and right of the menus.
    let at = egui::pos2(400.0, 16.0);
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.event(Event::PointerMoved(egui::pos2(420.0, 30.0)));
    h.step();
    let dragging = h.ctx.dragged_id().is_some();
    h.event(Event::PointerButton {
        pos: egui::pos2(420.0, 30.0),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    settle(&mut h);
    assert!(dragging, "empty title bar space starts a window drag");
    // The menus still open.
    h.get_by_label("Edit").click();
    settle(&mut h);
    assert!(h.get_all_by_role(Role::MenuItem).count() > 5);
}

#[test]
fn open_in_terminal_shortcut_and_command() {
    let tmp = tempfile::tempdir().unwrap();
    let work = fixture(tmp.path());
    let sub = work.join("sub");
    let mut h = harness(tmp.path(), work.clone());

    h.key_press_modifiers(Modifiers::SHIFT, Key::F4);
    settle(&mut h);
    assert_eq!(h.state().last_terminal_launch.as_ref(), Some(&work));
    assert!(!h.state().terminal.open);

    let ctx = h.ctx.clone();
    h.state_mut()
        .handle(&ctx, ferret_app::commands::Command::OpenInTerminal(Some(sub.clone())));
    assert_eq!(h.state().last_terminal_launch.as_ref(), Some(&sub));
}
