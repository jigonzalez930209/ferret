//! Text size, interface scale and the copier's auto-close, driven through the app.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use ferret_app::App;
use ferret_app::commands::Command;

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

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

fn saved(tmp: &Path) -> ferret_core::settings::Settings {
    ferret_core::settings::load_from(&tmp.join("config/settings.toml"))
}

#[test]
fn text_size_scales_only_the_text_and_is_saved() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    let style = crisol::style::get(&h.ctx);
    assert_eq!(style.text_scale(), 1.0, "100 % by default");
    let base = style.font_size(13.0);

    let ctx = h.ctx.clone();
    h.state_mut().set_text_size(&ctx, 125);
    settle(&mut h);
    let style = crisol::style::get(&h.ctx);
    assert_eq!(style.text_scale(), 1.25);
    assert!(style.font_size(13.0) > base * 1.2);
    assert_eq!(h.ctx.zoom_factor(), 1.0, "text size leaves the interface scale alone");
    assert_eq!(ferret_app::fonts::size(&h.ctx, 12.0), style.font_size(12.0));
    // egui's own text styles (status bar, buttons, labels) follow too.
    let small = h.ctx.global_style().text_styles[&egui::TextStyle::Small].size;
    assert!((small - 11.0 * 1.25).abs() < 0.01, "small text is {small}");
    assert_eq!(saved(tmp.path()).text_size, 125);

    // Larger text makes taller menu rows so labels are not clipped.
    assert!(ferret_app::menu::Menu::row_height(&h.ctx) >= ferret_app::fonts::size(&h.ctx, 12.5) * 1.8);
}

#[test]
fn interface_scale_zooms_everything_from_menu_keys_and_settings() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    assert_eq!(h.ctx.zoom_factor(), 1.0);

    run(&mut h, Command::ZoomIn);
    assert_eq!(h.state().settings.ui_scale, 110);
    assert!((h.ctx.zoom_factor() - 1.1).abs() < 1e-6);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Equals);
    settle(&mut h);
    assert_eq!(h.state().settings.ui_scale, 125);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Minus);
    settle(&mut h);
    assert_eq!(h.state().settings.ui_scale, 110);
    assert_eq!(saved(tmp.path()).ui_scale, 110);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    settle(&mut h);
    assert_eq!(h.state().settings.ui_scale, 100);
    assert_eq!(h.ctx.zoom_factor(), 1.0);

    // Held at both ends.
    for _ in 0..12 {
        run(&mut h, Command::ZoomOut);
    }
    assert_eq!(h.state().settings.ui_scale, 75);
    for _ in 0..12 {
        run(&mut h, Command::ZoomIn);
    }
    assert_eq!(h.state().settings.ui_scale, 200);
}

#[test]
fn scales_are_restored_on_the_next_start() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config/settings.toml");
    let settings = ferret_core::settings::Settings {
        text_size: 90,
        ui_scale: 150,
        ..Default::default()
    };
    ferret_core::settings::save_to(&settings, &path).unwrap();
    let h = harness(tmp.path(), tmp.path().to_path_buf());
    assert_eq!(crisol::style::get(&h.ctx).text_scale(), 0.9);
    assert!((h.ctx.zoom_factor() - 1.5).abs() < 1e-6);
}

#[test]
fn step_scale_walks_the_offered_scales() {
    use ferret_app::app::step_scale;
    assert_eq!(step_scale(100, 1), 110);
    assert_eq!(step_scale(100, -1), 90);
    assert_eq!(
        step_scale(105, 1),
        110,
        "an unlisted value moves to the next offered one"
    );
    assert_eq!(step_scale(105, -1), 100);
    assert_eq!(step_scale(200, 1), 200);
    assert_eq!(step_scale(75, -1), 75);
}

fn copy_once(h: &mut Harness<'_, App>, tmp: &Path, name: &str) {
    let src = tmp.join(format!("{name}.txt"));
    fs::write(&src, name).unwrap();
    let dest = tmp.join(format!("{name}-dest"));
    fs::create_dir(&dest).unwrap();
    h.state_mut().start_copy(ferret_copy::Op::Copy, vec![src], dest.clone());
    for _ in 0..200 {
        h.step();
        if h.state().copies.iter().all(|c| c.finished()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(dest.join(format!("{name}.txt")).exists());
}

/// Steps the harness for about `secs` of egui time.
fn wait(h: &mut Harness<'_, App>, secs: f64) {
    let start = h.ctx.input(|i| i.time);
    while h.ctx.input(|i| i.time) - start < secs {
        h.step();
    }
}

#[test]
fn a_clean_copy_closes_its_window_after_the_delay() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    h.state_mut().settings.copy.auto_close_secs = 1;
    copy_once(&mut h, tmp.path(), "clean");
    assert_eq!(h.state().copies.len(), 1, "still shown right after finishing");
    assert!(h.state().copies[0].finished_cleanly());
    wait(&mut h, 0.4);
    assert_eq!(h.state().copies.len(), 1, "not before the delay");
    wait(&mut h, 1.0);
    assert!(h.state().copies.is_empty(), "closed after the delay");
}

#[test]
fn never_keeps_the_copier_window_open() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    h.state_mut().settings.copy.auto_close_secs = 0;
    copy_once(&mut h, tmp.path(), "kept");
    wait(&mut h, 2.0);
    assert_eq!(h.state().copies.len(), 1);
}

#[test]
fn a_copy_with_failures_stays_open() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    h.state_mut().settings.copy.auto_close_secs = 1;
    copy_once(&mut h, tmp.path(), "partly");
    let copy = &mut h.state_mut().copies[0];
    copy.log.push("partly.txt: permission denied".into());
    assert!(!copy.finished_cleanly());
    wait(&mut h, 2.0);
    assert_eq!(h.state().copies.len(), 1, "errors keep the window for reading");
}
