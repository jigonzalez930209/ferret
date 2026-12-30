//! Folders that open inside the list, with the mouse and with keys.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_core::settings::ViewMode;

fn until(h: &mut Harness<'_, App>, what: &str, right: impl Fn(&App) -> bool) {
    let since = Instant::now();
    while !right(h.state()) {
        assert!(since.elapsed() < Duration::from_secs(10), "{what}");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What the list shows, each with a dot for every folder it is in.
fn lines(app: &App) -> Vec<String> {
    let tab = app.tab();
    let line = |row| format!("{}{}", ".".repeat(tab.depth(row)), tab.visible_entry(row).unwrap().name);
    (0..tab.visible.len()).map(line).collect()
}

#[test]
fn a_folder_opens_below_its_line() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(root.join("a/inner")).unwrap();
    fs::create_dir_all(root.join("b")).unwrap();
    for f in ["a/two.txt", "a/inner/three.txt", "one.txt"] {
        fs::write(root.join(f), "x").unwrap();
    }
    let (cfg, start) = (tmp.path().join("cfg"), root.clone());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 700.0))
        .with_step_dt(0.02)
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg)));
    h.state_mut().settings.show_preview = false;
    until(&mut h, "listed", |app| lines(app) == ["a", "b", "one.txt"]);
    h.step();
    h.get_by_label("Open a here").click();
    until(&mut h, "opened", |app| {
        lines(app) == ["a", ".inner", ".two.txt", "b", "one.txt"]
    });
    h.step();

    // With keys: down to `inner`, → opens it, → enters, ← goes to its folder and ← closes it.
    let press = |h: &mut Harness<'_, App>, key: Key| {
        h.key_press(key);
        h.step();
    };
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::ArrowRight);
    until(&mut h, "opened inside", |app| {
        lines(app).contains(&"..three.txt".into())
    });
    if let Some(folder) = std::env::var_os("FERRET_SHOTS") {
        h.step();
        h.render().unwrap().save(Path::new(&folder).join("unfold.png")).unwrap();
    }
    press(&mut h, Key::ArrowRight);
    assert!(h.state().tab().selected.contains(&root.join("a/inner/three.txt")));

    // What changes in it is seen, and it stays open.
    fs::write(root.join("a/inner/four.txt"), "x").unwrap();
    until(&mut h, "a new one inside", |app| {
        lines(app).contains(&"..four.txt".into())
    });
    assert!(h.state().tab().selected.contains(&root.join("a/inner/three.txt")));
    // Another view shows only the folder, and coming back they are open as they were.
    let open = lines(h.state());
    h.state_mut().tab_mut().view = ViewMode::Grid;
    until(&mut h, "the grid", |app| lines(app).len() == 3);
    h.state_mut().tab_mut().view = ViewMode::List;
    until(&mut h, "as they were", |app| lines(app) == open);

    h.state_mut().tab_mut().selected = [root.join("a/inner/three.txt")].into();
    let row = h.state().tab().row_of(&root.join("a/inner/three.txt"));
    h.state_mut().tab_mut().cursor = row;
    press(&mut h, Key::ArrowLeft);
    assert!(h.state().tab().selected.contains(&root.join("a/inner")));
    press(&mut h, Key::ArrowLeft);
    assert_eq!(lines(h.state()), ["a", ".inner", ".two.txt", "b", "one.txt"]);

    // Closing hides what was selected in it: it is no longer selected.
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.step();
    assert_eq!(h.state().tab().selected.len(), 5);
    h.get_by_label("Close a").click();
    h.step();
    h.step();
    assert_eq!(lines(h.state()), ["a", "b", "one.txt"]);
    assert_eq!(h.state().tab().selected.len(), 3);
}
