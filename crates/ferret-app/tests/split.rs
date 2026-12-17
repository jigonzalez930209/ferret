//! Two folders side by side: each pane keeps its own location.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::tab::Location;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn make_app(dir: PathBuf, config: PathBuf) -> Harness<'static, App> {
    Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)))
}

#[test]
fn split_keeps_a_different_folder_on_each_side() {
    let tmp = tempfile::tempdir().unwrap();
    let (left, right) = (tmp.path().join("left"), tmp.path().join("right"));
    fs::create_dir_all(left.join("Photos")).unwrap();
    fs::create_dir_all(left.join("Documents")).unwrap();
    fs::create_dir_all(right.join("Music")).unwrap();
    fs::create_dir_all(right.join("Projects")).unwrap();
    fs::write(left.join("from-left.txt"), "a").unwrap();
    fs::write(right.join("from-right.txt"), "b").unwrap();

    let mut h = make_app(left.clone(), tmp.path().join("config"));
    settle(&mut h);
    let ctx = h.ctx.clone();

    h.state_mut().handle(&ctx, Command::ToggleSplit);
    assert!(h.state().other.is_some(), "F3 opens a second pane");
    assert_eq!(h.state().tab().location.dir(), Some(left.as_path()));

    h.state_mut().handle(&ctx, Command::FocusOtherPane);
    h.state_mut().navigate(Location::Dir(right.clone()));
    settle(&mut h);
    assert_eq!(h.state().tab().location.dir(), Some(right.as_path()));
    let other = h.state().other.as_ref().unwrap().tabs[0]
        .location
        .dir()
        .map(PathBuf::from);
    assert_eq!(
        other.as_deref(),
        Some(left.as_path()),
        "the first pane stayed on its folder"
    );

    settle(&mut h);
    h.state_mut().sidebar = false;
    h.state_mut().settings.show_preview = true;
    h.state_mut().other_show_preview = false;
    settle(&mut h);
    // Each half has its own preview button. The second one is the pane without the keyboard.
    let mut buttons: Vec<_> = h.get_all_by_label("Previewer (Space)").collect();
    assert_eq!(buttons.len(), 2, "each split pane has its own preview button");
    // The keyboard is on the right pane, painted second. The first button is the other side.
    buttons.remove(0).click();
    settle(&mut h);
    assert!(
        h.state().other_show_preview,
        "the other pane's preview is independent"
    );
    assert!(h.state().settings.show_preview, "the focused pane stayed open");
    h.state_mut().settings.show_preview = false;
    h.state_mut().other_show_preview = false;
    settle(&mut h);
    // The temp dir exists on every CI runner; /tmp does not on Windows.
    let shot = tmp.path().join("ferret-split.png");
    h.render().unwrap().save(&shot).unwrap();
    assert!(shot.is_file(), "the split view rendered");
}
