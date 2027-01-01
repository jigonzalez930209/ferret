//! The photos view: whole pictures in rows, by the date they were taken.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_core::photos::Period;
use ferret_core::settings::ViewMode;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..25 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

/// A picture of this size, changed so many days after the first of January of 2024.
fn picture(path: &Path, (w, h): (u32, u32), day: u64) {
    image::RgbImage::from_pixel(w, h, image::Rgb([90, 120, 200]))
        .save(path)
        .unwrap();
    // At noon, so that it is the same day anywhere.
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_704_110_400 + day * 86_400);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(at)
        .unwrap();
}

fn open(tmp: &Path) -> Harness<'static, App> {
    let work = tmp.join("work");
    fs::create_dir_all(work.join("trip")).unwrap();
    fs::write(work.join("notes.txt"), "x").unwrap();
    picture(&work.join("wide.png"), (300, 100), 40);
    picture(&work.join("tall.png"), (100, 200), 41);
    picture(&work.join("old.png"), (120, 120), 3);
    let config = tmp.join("config");
    let settings = ferret_core::settings::Settings {
        show_preview: false,
        welcomed: true,
        ..Default::default()
    };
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
fn photos_are_whole_and_by_date() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path());
    run(&mut h, Command::SetView(ViewMode::Photos));
    assert_eq!(
        names(h.state()),
        ["tall.png", "wide.png", "old.png"],
        "the newest first"
    );
    let shape = |name: &str| {
        let r = h.get_by_label(name).rect();
        r.width() / r.height()
    };
    assert!((shape("wide.png") - 3.0).abs() < 0.05);
    assert!((shape("tall.png") - 0.5).abs() < 0.05);
    let top = |label: &str| h.get_by_label(label).rect().top();
    assert!(top("February 2024  ·  2 items") < top("tall.png"));
    assert!(top("tall.png") < top("January 2024  ·  1 item"));
    assert!(top("January 2024  ·  1 item") < top("old.png"));
    run(&mut h, Command::PhotosBy(Period::Year));
    assert!(h.query_by_label("2024  ·  3 items").is_some());

    // The rest of the files are there again in another view.
    run(&mut h, Command::SetView(ViewMode::List));
    assert_eq!(
        names(h.state()),
        ["trip", "notes.txt", "old.png", "tall.png", "wide.png"]
    );
}

#[test]
fn chosen_with_the_mouse_and_the_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path());
    run(&mut h, Command::SetView(ViewMode::Photos));
    h.get_by_label("wide.png").click();
    settle(&mut h);
    let selected = |h: &Harness<'_, App>| {
        let all = h.state().tab().selected_paths();
        all.iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(selected(&h), ["wide.png"]);
    h.key_press(egui::Key::ArrowDown);
    settle(&mut h);
    assert_eq!(selected(&h), ["old.png"], "the one below, in the month before");
    h.key_press(egui::Key::ArrowUp);
    settle(&mut h);
    assert_eq!(selected(&h).len(), 1);
    assert_ne!(selected(&h), ["old.png"]);
    h.get_by_label("February 2024  ·  2 items").click();
    settle(&mut h);
    assert_eq!(selected(&h), ["tall.png", "wide.png"]);
}

#[test]
fn a_folder_without_pictures_says_so_and_leads_to_the_others() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path());
    for name in ["wide.png", "tall.png", "old.png"] {
        fs::remove_file(tmp.path().join("work").join(name)).unwrap();
    }
    run(&mut h, Command::Refresh);
    run(&mut h, Command::SetView(ViewMode::Photos));
    assert!(h.query_by_label_contains("No pictures or videos here").is_some());
    h.get_by_label("trip").click();
    settle(&mut h);
    assert_eq!(h.state().tab().location.label(), "trip");
}

#[test]
fn a_folder_is_a_card_with_a_cover_and_opens_in_the_same_view() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path());
    picture(&tmp.path().join("work/trip/beach.png"), (200, 100), 10);
    run(&mut h, Command::SetView(ViewMode::Photos));
    let card = h.get_by_label("trip").rect();
    assert!(card.width() > 100.0 && card.height() > 90.0, "{card:?}");
    if let Ok(out) = std::env::var("FERRET_SHOTS") {
        settle(&mut h);
        settle(&mut h);
        let _ = h.render().map(|i| i.save(format!("{out}/folders.png")));
    }
    h.get_by_label("trip").click();
    settle(&mut h);
    assert_eq!(names(h.state()), ["beach.png"]);
}
