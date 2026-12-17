//! Headless checks that Windows and macOS CI can run: a first folder, settings,
//! a split with one preview per side, and how long the window state takes to build.
//! A second OS window is not spawned here; the command only records the folder.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..16 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn make_app(dir: PathBuf, config: PathBuf) -> Harness<'static, App> {
    Harness::builder()
        .with_size(egui::vec2(1200.0, 720.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)))
}

#[test]
fn a_first_folder_settings_and_split_previews_stay_within_the_startup_budget() {
    let tmp = tempfile::tempdir().unwrap();
    let folder = tmp.path().join("Documents");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("notes.txt"), "hello").unwrap();

    let started = Instant::now();
    let mut h = make_app(folder.clone(), tmp.path().join("config"));
    settle(&mut h);
    let booted = started.elapsed();
    assert!(booted < Duration::from_secs(8), "window state took {booted:?}");

    let ctx = h.ctx.clone();
    assert_eq!(h.state().tab().location.dir(), Some(folder.as_path()));

    h.state_mut().handle(&ctx, Command::Settings);
    settle(&mut h);
    assert!(h.state().settings_open);
    h.state_mut().settings_open = false;

    h.state_mut().settings.show_preview = true;
    h.state_mut().handle(&ctx, Command::ToggleSplit);
    settle(&mut h);
    assert!(h.state().other.is_some());
    assert!(!h.state().other_show_preview);

    let mut buttons: Vec<_> = h.get_all_by_label("Previewer (Space)").collect();
    assert_eq!(buttons.len(), 2, "each half of the split has its own preview button");
    buttons.pop().unwrap().click();
    settle(&mut h);
    assert!(h.state().other_show_preview);
    assert!(h.state().settings.show_preview);

    h.state_mut().handle(&ctx, Command::OpenInNewWindow(folder.clone()));
    assert_eq!(h.state().last_window_launch.as_deref(), Some(folder.as_path()));
}
