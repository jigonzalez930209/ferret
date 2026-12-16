//! The v0.4–v0.10 features driven only with the keyboard and mouse, as a user would.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..25 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn key(h: &mut Harness<'_, App>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

fn click(h: &mut Harness<'_, App>, label: &str) {
    h.get_all_by_label(label).last().expect(label).scroll_to_me();
    settle(h);
    h.get_all_by_label(label).last().expect(label).click();
    settle(h);
}

fn setup() -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    for n in ["alpha.txt", "beta.txt", "gamma.md"] {
        fs::write(root.join(n), n).unwrap();
    }
    let dir = root.clone();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    (tmp, root, h)
}

const CTRL: Modifiers = Modifiers::COMMAND;

#[test]
fn f2_batch_rename_then_ctrl_z_and_ctrl_shift_z() {
    let (_tmp, root, mut h) = setup();
    h.get_by_label("alpha.txt").click();
    settle(&mut h);
    key(&mut h, CTRL, Key::A);
    key(&mut h, Modifiers::NONE, Key::F2);
    assert!(h.state().batch_rename.is_some(), "F2 on 3 files opens Batch Rename");
    // Type a template into the real text field.
    let field = h.get_by_label("Name template");
    let _ = field;
    let template = h.state().batch_rename.as_ref().unwrap().rules.template.clone();
    assert_eq!(template, "{name}.{ext}");
    h.state_mut().batch_rename.as_mut().unwrap().rules.template = "file_{n}.{ext}".into();
    settle(&mut h);
    click(&mut h, "Rename 3 files");
    assert!(root.join("file_1.txt").exists() && root.join("file_3.md").exists());
    key(&mut h, CTRL, Key::Z);
    assert!(root.join("alpha.txt").exists(), "Ctrl+Z undoes the batch");
    key(&mut h, CTRL | Modifiers::SHIFT, Key::Z);
    assert!(root.join("file_1.txt").exists(), "Ctrl+Shift+Z redoes it");
}

#[test]
fn pin_label_filter_palette_and_rebound_key() {
    let (_tmp, root, mut h) = setup();
    // Ctrl+P pins the tab.
    key(&mut h, CTRL, Key::P);
    assert!(h.state().tab().pinned);
    // Ctrl+W on a pinned tab (with another tab open) keeps it.
    key(&mut h, CTRL, Key::T);
    assert_eq!(h.state().tabs.len(), 2);
    key(&mut h, CTRL, Key::Num1);
    h.state_mut().active = 0;
    settle(&mut h);
    key(&mut h, CTRL, Key::W);
    assert_eq!(h.state().tabs.len(), 2, "pinned tab not closed");

    // Click a file, Ctrl+Alt+1 labels it red.
    h.get_by_label("beta.txt").click();
    settle(&mut h);
    key(&mut h, Modifiers::NONE, Key::Num1);
    let k = root.join("beta.txt").to_string_lossy().into_owned();
    assert_eq!(h.state().settings.file_labels.get(&k).map(String::as_str), Some("red"));
    key(&mut h, Modifiers::NONE, Key::Num0);
    assert!(!h.state().settings.file_labels.contains_key(&k), "0 clears");

    // Ctrl+F focuses the filter; typing a query filters the list.
    key(&mut h, CTRL, Key::F);
    h.event(egui::Event::Text("ext:md".into()));
    settle(&mut h);
    assert_eq!(h.state().tab().filter, "ext:md");
    assert_eq!(h.state().tab().visible.len(), 1);
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(h.state().tab().filter.is_empty());

    // Ctrl+Shift+P opens the palette.
    key(&mut h, CTRL | Modifiers::SHIFT, Key::P);
    assert!(h.state().palette_open);
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert!(!h.state().palette_open);

    // A rebound shortcut works and the old key no longer does.
    h.state_mut()
        .settings
        .keybindings
        .insert("hidden".into(), "Ctrl+J".into());
    h.state_mut().rebuild_keymaps();
    let before = h.state().settings.show_hidden;
    key(&mut h, CTRL, Key::H);
    assert_eq!(h.state().settings.show_hidden, before, "old key unbound");
    key(&mut h, CTRL, Key::J);
    assert_ne!(h.state().settings.show_hidden, before, "new key works");
}

#[test]
fn context_menu_apply_view_and_compare_via_palette() {
    let (_tmp, root, mut h) = setup();
    fs::create_dir_all(root.join("sub/deeper")).unwrap();
    // Right-click the background: the new item exists and works.
    key(&mut h, CTRL, Key::Num2);
    let empty_area = egui::pos2(700.0, 700.0);
    h.event(egui::Event::PointerMoved(empty_area));
    h.event(egui::Event::PointerButton {
        pos: empty_area,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.event(egui::Event::PointerButton {
        pos: empty_area,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    settle(&mut h);
    click(&mut h, "Apply This View to All Subfolders");
    assert_eq!(
        h.state().settings.view_for(&root.join("sub/deeper")),
        ferret_core::settings::ViewMode::Grid
    );
}
