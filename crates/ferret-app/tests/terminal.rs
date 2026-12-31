//! The terminal inside Ferret, with a real shell.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::tab::Location;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..12 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn until(h: &mut Harness<'_, App>, what: &str, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "never: {what}\n{}",
            h.state().terminal.screen_text()
        );
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn open(tmp: &Path, dir: &Path) -> Harness<'static, App> {
    let (dir, config) = (dir.to_path_buf(), tmp.join("config/ferret-rs"));
    let mut settings = ferret_core::settings::load_from(&config.join("settings.toml"));
    settings.welcomed = true;
    ferret_core::settings::save_to(&settings, &config.join("settings.toml")).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)));
    settle(&mut h);
    h
}

fn write(h: &mut Harness<'_, App>, text: &str) {
    h.event(egui::Event::Text(text.into()));
    h.key_press(Key::Enter);
    settle(h);
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

#[test]
fn a_shell_runs_in_the_folder_and_follows_it() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let dir = root.join("work");
    let other = dir.join("it's other");
    fs::create_dir_all(&other).unwrap();
    let mut h = open(&root, &dir);

    h.key_press(Key::F4);
    settle(&mut h);
    assert!(h.state().terminal.open);
    let wanted = dir.clone();
    until(&mut h, "in the folder", |a| a.terminal.folder() == Some(wanted.clone()));
    write(&mut h, "echo sum-$((6*7)) > made.txt; cat made.txt");
    until(&mut h, "the answer", |a| a.terminal.screen_text().contains("sum-42"));
    assert!(dir.join("made.txt").is_file());

    run(&mut h, Command::Go(Location::Dir(other.clone())));
    let wanted = other.clone();
    until(&mut h, "followed", |a| a.terminal.folder() == Some(wanted.clone()));

    // With something half written it stays where it is.
    let size = h.state().tabs.len();
    h.event(egui::Event::Text("echo half".into()));
    settle(&mut h);
    run(&mut h, Command::Go(Location::Dir(dir.clone())));
    assert_eq!(h.state().terminal.folder(), Some(other));
    // The keys of Ferret are the shell's while it has them.
    h.key_press_modifiers(Modifiers::CTRL, Key::T);
    h.key_press_modifiers(Modifiers::CTRL, Key::C);
    settle(&mut h);
    assert_eq!(h.state().tabs.len(), size);
    until(&mut h, "at rest again, so it follows", |a| {
        a.terminal.folder() == Some(dir.clone())
    });

    h.key_press(Key::F4);
    settle(&mut h);
    assert!(!h.state().terminal.open);
}

#[test]
fn several_shells_and_one_that_ends() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let mut h = open(&dir, &dir);
    run(&mut h, Command::ToggleTerminal);
    write(&mut h, "echo first-one");
    until(&mut h, "first", |a| a.terminal.screen_text().contains("first-one"));
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::T);
    settle(&mut h);
    assert_eq!(h.state().terminal.tabs(), 2);
    assert!(!h.state().terminal.screen_text().contains("first-one"));
    write(&mut h, "exit");
    until(&mut h, "one left", |a| a.terminal.tabs() == 1);
    assert!(h.state().terminal.screen_text().contains("first-one"));
    write(&mut h, "exit");
    until(&mut h, "none left", |a| a.terminal.tabs() == 0 && !a.terminal.open);
}

#[test]
fn much_output_does_not_hold_the_window() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let mut h = open(&dir, &dir);
    run(&mut h, Command::ToggleTerminal);
    let start = Instant::now();
    write(&mut h, "seq 1 2000000; echo all-done");
    let mut slowest = Duration::ZERO;
    while !h.state().terminal.screen_text().contains("all-done\n") {
        assert!(start.elapsed() < Duration::from_secs(60), "never done");
        let one = Instant::now();
        h.step();
        slowest = slowest.max(one.elapsed());
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("2e6 lines in {:?}, slowest picture {slowest:?}", start.elapsed());
    assert!(slowest < Duration::from_millis(500), "{slowest:?}");
}

#[test]
fn search_reaches_what_went_by_and_paste_goes_to_the_shell() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    fs::write(dir.join("a file.txt"), "x").unwrap();
    let mut h = open(&dir, &dir);
    run(&mut h, Command::ToggleTerminal);
    write(&mut h, "echo nee'd'le; seq 1 500; echo the-end");
    until(&mut h, "done", |a| a.terminal.screen_text().contains("the-end\n"));
    assert!(!h.state().terminal.screen_text().contains("needle"));
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::F);
    settle(&mut h);
    h.event(egui::Event::Text("needle".into()));
    settle(&mut h);
    until(&mut h, "found", |a| a.terminal.screen_text().contains("needle\n"));

    // Back in the shell, Ctrl+V of the system is text for it and no file is copied.
    h.key_press(Key::Escape);
    settle(&mut h);
    h.event(egui::Event::Paste("echo pas'ted'-$((1+1))".into()));
    settle(&mut h);
    h.key_press(Key::Enter);
    until(&mut h, "pasted", |a| a.terminal.screen_text().contains("pasted-2"));
    // The file and the settings of the test: nothing was pasted as a file.
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
}
