//! Files under headings, in the list and in the grid.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_core::group::GroupBy;
use ferret_core::settings::ViewMode;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..12 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

fn open(tmp: &tempfile::TempDir) -> Harness<'static, App> {
    let work = tmp.path().join("work");
    fs::create_dir_all(work.join("folder")).unwrap();
    for name in ["a.txt", "b.jpg", "c.txt", "d.jpg", "e.zip"] {
        fs::write(work.join(name), "x").unwrap();
    }
    let config = tmp.path().join("config");
    let mut settings = ferret_core::settings::Settings {
        show_preview: false,
        ..Default::default()
    };
    settings.welcomed = true;
    ferret_core::settings::save_to(&settings, &config.join("settings.toml")).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(work), Some(config)));
    settle(&mut h);
    h
}

fn names(app: &App) -> Vec<String> {
    let tab = app.tab();
    (0..tab.visible.len())
        .map(|row| tab.visible_entry(row).unwrap().name.clone())
        .collect()
}

#[test]
fn headings_go_over_their_files_in_the_list_and_the_grid() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(&tmp);
    run(&mut h, Command::GroupBy(GroupBy::Kind));
    assert_eq!(
        names(h.state()),
        ["folder", "b.jpg", "d.jpg", "a.txt", "c.txt", "e.zip"]
    );
    for view in [ViewMode::List, ViewMode::Grid] {
        run(&mut h, Command::SetView(view));
        let top = |label: &str| h.get_by_label(label).rect().top();
        let order = [
            top("Folders  ·  1 item"),
            top("folder"),
            top("Pictures  ·  2 items"),
            top("d.jpg"),
            top("Documents  ·  2 items"),
            top("a.txt"),
            top("Archives  ·  1 item"),
            top("e.zip"),
        ];
        assert!(order.is_sorted(), "{view:?}: {order:?}");
        h.get_by_label("Pictures  ·  2 items").click();
        settle(&mut h);
        let selected: Vec<_> = h
            .state()
            .tab()
            .selected
            .iter()
            .map(|p| p.file_name().unwrap().to_owned())
            .collect();
        assert_eq!(selected, ["b.jpg", "d.jpg"], "{view:?}");
        // A file is the one that is clicked, with headings before it.
        h.get_by_label("e.zip").click();
        settle(&mut h);
        assert_eq!(h.state().tab().cursor, Some(5), "{view:?}");
    }
    run(&mut h, Command::GroupBy(GroupBy::None));
    assert!(h.query_by_label("Archives  ·  1 item").is_none());
    assert_eq!(names(h.state())[0], "folder");
}

#[test]
fn the_keys_go_from_one_group_to_the_next() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(&tmp);
    run(&mut h, Command::GroupBy(GroupBy::Kind));
    run(&mut h, Command::SetView(ViewMode::Grid));
    let mut seen = Vec::new();
    for _ in 0..5 {
        h.key_press(egui::Key::ArrowDown);
        settle(&mut h);
        seen.push(h.state().tab().cursor.unwrap());
    }
    // One in each group, and below the last there is nothing.
    assert_eq!(seen, [0, 1, 3, 5, 5]);
    for _ in 0..5 {
        h.key_press(egui::Key::ArrowUp);
        settle(&mut h);
    }
    assert_eq!(h.state().tab().cursor, Some(0));
}
