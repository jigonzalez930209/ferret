//! Templates, links and the drag with the right button, as a user does them.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui::{self, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_core::links::Kind;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..25 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn until(h: &mut Harness<'_, App>, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..400 {
        h.step();
        if done(h.state()) {
            return settle(h);
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    panic!("timed out: {what}");
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

fn setup() -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap().join("files");
    fs::create_dir_all(root.join("box")).unwrap();
    fs::write(root.join("alpha.txt"), "alpha").unwrap();
    fs::write(root.join("beta.txt"), "beta").unwrap();
    let (dir, cfg) = (root.clone(), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    h.state_mut().settings.show_preview = false;
    settle(&mut h);
    (tmp, root, h)
}

fn select(h: &mut Harness<'_, App>, path: &Path) {
    h.state_mut().tab_mut().selected = [path.to_path_buf()].into();
}

fn button(h: &mut Harness<'_, App>, pos: Pos2, button: PointerButton, pressed: bool) {
    let modifiers = egui::Modifiers::NONE;
    h.event(egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers,
    });
    h.step();
}

#[test]
fn a_file_starts_from_a_template() {
    let (_tmp, root, mut h) = setup();
    run(&mut h, Command::NewFromTemplate(root.join("alpha.txt")));
    let prompt = h.state_mut().prompt.as_mut().unwrap();
    assert_eq!(prompt.text, "alpha.txt");
    prompt.text = "mine.txt".into();
    h.state_mut().submit_prompt();
    let new = root.join("mine.txt");
    until(&mut h, "the new file", |a| {
        a.tab().entries.iter().any(|e| e.path == new)
    });
    assert_eq!(fs::read_to_string(&new).unwrap(), "alpha");
    assert_eq!(h.state().journal.undo.len(), 1);
}

#[test]
fn links_are_made_followed_and_told_when_broken() {
    let (_tmp, root, mut h) = setup();
    select(&mut h, &root.join("alpha.txt"));
    run(&mut h, Command::Copy);
    run(&mut h, Command::Go(ferret_app::tab::Location::Dir(root.join("box"))));
    run(&mut h, Command::PasteLink);
    let link = root.join("box/alpha.txt");
    until(&mut h, "the link", |a| a.tab().entries.iter().any(|e| e.is_symlink));
    assert_eq!(fs::read_link(&link).unwrap(), root.join("alpha.txt"));

    run(&mut h, Command::FollowLink(link.clone()));
    until(&mut h, "the original", |a| {
        a.tab().location.dir() == Some(&*root) && a.tab().selected.contains(&root.join("alpha.txt"))
    });

    // A link that goes nowhere says so, and stays where it is.
    let ctx = h.ctx.clone();
    fs::remove_file(root.join("alpha.txt")).unwrap();
    h.state_mut().handle(&ctx, Command::FollowLink(link.clone()));
    // It is told for some seconds only.
    for _ in 0..4 {
        h.step();
    }
    assert_eq!(h.state().tab().location.dir(), Some(&*root));
    assert!(h.query_by_label_contains("is not there").is_some());

    select(&mut h, &root.join("beta.txt"));
    run(&mut h, Command::MakeLink(Kind::Hard));
    until(&mut h, "the hard link", |a| {
        a.tab().entries.iter().any(|e| e.name == "beta (2).txt")
    });
}

#[test]
fn the_right_button_asks_what_to_do() {
    for (choice, stays, is_link) in [
        ("Copy Here", true, false),
        ("Move Here", false, false),
        ("Link Here", true, true),
    ] {
        let (_tmp, root, mut h) = setup();
        let at = |h: &Harness<'_, App>, name: &str| h.get_all_by_label_contains(name).next().unwrap().rect().center();
        let (from, to) = (at(&h, "alpha.txt"), at(&h, "box"));
        h.event(egui::Event::PointerMoved(from));
        h.step();
        button(&mut h, from, PointerButton::Secondary, true);
        for i in 1..=8 {
            h.event(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 8.0)));
            h.step();
        }
        button(&mut h, to, PointerButton::Secondary, false);
        settle(&mut h);
        assert!(root.join("alpha.txt").exists() && !root.join("box/alpha.txt").exists());
        h.get_by_label(choice).click();
        let there = root.join("box/alpha.txt");
        until(&mut h, choice, |_| fs::symlink_metadata(&there).is_ok());
        assert_eq!(root.join("alpha.txt").exists(), stays, "{choice}");
        assert_eq!(there.is_symlink(), is_link, "{choice}");
        assert_eq!(fs::read_to_string(&there).unwrap(), "alpha");
    }
}
