//! Folder sizes in the list, resizable columns and the disk usage map, driven through
//! the real input path.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui::{self, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_core::entry::SortKey;
use ferret_core::settings::ViewMode;

/// big (3 MB in a nested folder), mid (200 KB), tiny (10 B), a 1 KB file.
fn fixture(root: &Path) -> PathBuf {
    let dir = root.join("data");
    fs::create_dir_all(dir.join("big/inner/deeper")).unwrap();
    fs::create_dir_all(dir.join("mid")).unwrap();
    fs::create_dir_all(dir.join("tiny")).unwrap();
    fs::write(dir.join("big/inner/deeper/blob.bin"), vec![1u8; 2_000_000]).unwrap();
    fs::write(dir.join("big/inner/part.bin"), vec![1u8; 1_000_000]).unwrap();
    fs::write(dir.join("mid/m.bin"), vec![1u8; 200_000]).unwrap();
    fs::write(dir.join("tiny/t.txt"), "0123456789").unwrap();
    fs::write(dir.join("a-file.txt"), vec![b'x'; 1000]).unwrap();
    dir
}

fn harness(tmp: &Path, start: PathBuf) -> Harness<'static, App> {
    let config = tmp.join("config");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        // A real frame time, so two clicks can make a double-click.
        .with_step_dt(1.0 / 60.0)
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(config)));
    settle(&mut h);
    h
}

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn measured(h: &mut Harness<'_, App>) {
    for _ in 0..300 {
        h.step();
        if !h.state().sizes.busy() && h.state().tab().loading.is_none() && h.state().tab().sized {
            settle(h);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("sizes never arrived");
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

/// Two quick clicks at `pos`.
fn double_click(h: &mut Harness<'_, App>, pos: egui::Pos2) {
    h.event(egui::Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(h);
}

fn entry_total(h: &Harness<'_, App>, name: &str) -> Option<u64> {
    h.state()
        .tab()
        .entries
        .iter()
        .find(|e| e.name == name)
        .and_then(|e| e.total)
}

#[test]
fn folders_show_items_and_their_measured_size() {
    let tmp = tempfile::tempdir().unwrap();
    let data = fixture(tmp.path());
    let mut h = harness(tmp.path(), data.clone());
    measured(&mut h);
    assert_eq!(entry_total(&h, "big"), Some(3_000_000));
    assert_eq!(entry_total(&h, "mid"), Some(200_000));
    assert_eq!(entry_total(&h, "tiny"), Some(10));
    let sizes = &h.state().sizes;
    assert_eq!(sizes.totals(&data).unwrap().bytes, 3_201_010);
    assert!(sizes.is_persistent());
    assert!(
        tmp.path().join("config/folder-sizes.redb").exists(),
        "sizes kept in the test's own folder"
    );

    // Sorting by size uses the measured sizes, largest last ascending, folders first.
    run(&mut h, Command::SortBy(SortKey::Size));
    let names: Vec<String> = h.state().tab().entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, ["tiny", "mid", "big", "a-file.txt"]);
    run(&mut h, Command::SortBy(SortKey::Size));
    let names: Vec<String> = h.state().tab().entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names[..3], ["big", "mid", "tiny"]);

    // A change made through Ferret is measured again (the index notices the folder).
    fs::write(data.join("mid/more.bin"), vec![0u8; 50_000]).unwrap();
    run(&mut h, Command::Refresh);
    measured(&mut h);
    assert_eq!(entry_total(&h, "mid"), Some(250_000));
}

#[test]
fn columns_resize_by_dragging_their_dividers_and_reset_on_double_click() {
    let tmp = tempfile::tempdir().unwrap();
    let data = fixture(tmp.path());
    let mut h = harness(tmp.path(), data);
    measured(&mut h);
    let defaults = ferret_core::settings::DEFAULT_LIST_COLUMNS;
    assert_eq!(h.state().settings.list_columns, defaults);

    // The Name | Size divider sits left of the Size title.
    let size_title = h.get_by_label("Size").rect();
    let name_title = h.get_by_label("Name").rect();
    let divider = egui::pos2(name_title.right(), size_title.center().y);
    h.drag_at(divider);
    settle(&mut h);
    h.hover_at(divider - egui::vec2(60.0, 0.0));
    settle(&mut h);
    h.drop_at(divider - egui::vec2(60.0, 0.0));
    settle(&mut h);
    let [size, modified] = h.state().settings.list_columns;
    assert!(size > defaults[0] + 40, "size column grew to {size}");
    assert_eq!(modified, defaults[1]);
    let saved = ferret_core::settings::load_from(&tmp.path().join("config/settings.toml"));
    assert_eq!(saved.list_columns, [size, modified], "saved when the drag ends");

    // Double-click restores the defaults.
    let name_title = h.get_by_label("Name").rect();
    let divider = egui::pos2(name_title.right(), name_title.center().y);
    double_click(&mut h, divider);
    assert_eq!(h.state().settings.list_columns, defaults);
}

#[test]
fn the_disk_usage_map_opens_in_its_own_tab_and_drills_into_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let data = fixture(tmp.path());
    let mut h = harness(tmp.path(), data.clone());
    measured(&mut h);
    run(&mut h, Command::AnalyzeUsage(None));
    assert_eq!(h.state().tabs.len(), 2, "a tab of its own");
    assert_eq!(h.state().tab().view, ViewMode::Map);
    measured(&mut h);
    // Biggest folder first, with its share; its sub-folder drawn inside it.
    h.get_by_label("big 94 %");
    h.get_by_label("mid 6.2 %");
    h.get_by_label("inner");
    // The map is not remembered as the folder's view.
    assert!(h.state().settings.folder_views.is_empty());

    // Double-click a folder: the map of that folder, still a map.
    let rect = h.get_by_label("big 94 %").rect();
    // Away from the sub-folders drawn inside: on the title band.
    double_click(&mut h, egui::pos2(rect.center().x, rect.top() + 6.0));
    assert_eq!(h.state().tab().location.dir(), Some(data.join("big").as_path()));
    assert_eq!(h.state().tab().view, ViewMode::Map);
    measured(&mut h);
    h.get_by_label("inner 100 %");

    // Rescan reads everything again.
    fs::write(data.join("big/inner/part.bin"), vec![1u8; 1_500_000]).unwrap();
    run(&mut h, Command::Rescan);
    measured(&mut h);
    assert_eq!(h.state().sizes.totals(&data.join("big")).unwrap().bytes, 3_500_000);
}

#[test]
fn ctrl_4_switches_the_current_tab_to_the_map_and_back() {
    let tmp = tempfile::tempdir().unwrap();
    let data = fixture(tmp.path());
    let mut h = harness(tmp.path(), data);
    measured(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::Num4);
    settle(&mut h);
    assert_eq!(h.state().tab().view, ViewMode::Map);
    measured(&mut h);
    h.get_by_label("big 94 %");
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::Num1);
    settle(&mut h);
    assert_eq!(h.state().tab().view, ViewMode::List);
}

/// Screenshots of the list and the map (only with FERRET_SCREENSHOTS=<folder>).
#[test]
fn screenshots_of_sizes_and_the_map() {
    let Some(out) = std::env::var_os("FERRET_SCREENSHOTS").map(PathBuf::from) else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Projects");
    let folders = [
        ("photos-2026-summer-trip-to-the-mountains", 9_000_000),
        ("node_modules", 6_000_000),
        ("videos", 4_500_000),
        ("datasets", 2_200_000),
        ("music", 1_400_000),
        ("docs", 600_000),
        ("src", 250_000),
        ("notes", 40_000),
    ];
    for (i, (name, bytes)) in folders.iter().enumerate() {
        for part in 0..3 {
            let sub = dir.join(name).join(format!("part-{part}"));
            fs::create_dir_all(&sub).unwrap();
            fs::write(sub.join("data.bin"), vec![i as u8; bytes / (part + 2)]).unwrap();
        }
    }
    fs::write(
        dir.join("a-very-long-file-name-that-will-not-fit-in-the-name-column-of-the-list.txt"),
        vec![b'x'; 300_000],
    )
    .unwrap();
    let mut h = harness(tmp.path(), dir);
    measured(&mut h);
    fs::create_dir_all(&out).unwrap();
    h.render().unwrap().save(out.join("10-list-sizes.png")).unwrap();
    run(&mut h, Command::AnalyzeUsage(None));
    measured(&mut h);
    h.hover_at(egui::pos2(640.0, 420.0));
    settle(&mut h);
    h.render().unwrap().save(out.join("11-map.png")).unwrap();
}
