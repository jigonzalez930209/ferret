//! Welcome, guide, settings search, toolbar, sidebar sections and layouts.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::preferences::{INDEX, offered};
use ferret_app::tab::Location;
use ferret_core::settings::Typing;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..12 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

fn click(h: &mut Harness<'_, App>, label: &str) {
    h.get_by_label(label).click();
    settle(h);
}

fn open(root: &Path, cfg: &Path) -> Harness<'static, App> {
    let (dir, cfg) = (root.to_path_buf(), cfg.to_path_buf());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    h
}

fn setup() -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(root.join("music")).unwrap();
    fs::write(root.join("a.txt"), "a").unwrap();
    let h = open(&root, &tmp.path().join("cfg"));
    (tmp, root, h)
}

#[test]
fn welcome_is_shown_once_and_applies_choices() {
    let (tmp, root, mut h) = setup();
    h.state_mut().greet();
    settle(&mut h);
    click(&mut h, "Next");
    click(&mut h, "Open files and folders with one click");
    click(&mut h, "Next");
    click(&mut h, "Large");
    assert_eq!(h.state().settings.text_size, 125);
    click(&mut h, "Next");
    click(&mut h, "Start");
    assert!(h.state().settings.welcomed && h.state().settings.single_click);
    drop(h);
    let mut h = open(&root, &tmp.path().join("cfg"));
    h.state_mut().greet();
    settle(&mut h);
    assert_eq!(h.state().welcome_step, None);

    // After an update there is a note that leads to the changes.
    h.state_mut().settings.last_version = "0.1.0".into();
    h.state_mut().greet();
    h.step();
    h.step();
    click(&mut h, "What's New");
    assert!(h.state().guide_open.is_some());
}

#[test]
fn every_setting_the_search_knows_is_on_its_page() {
    let (_tmp, _root, mut h) = setup();
    h.state_mut().settings.advanced_settings = true;
    run(&mut h, Command::Settings);
    let mut missing = Vec::new();
    for (page, label, _) in INDEX.into_iter().filter(|(_, label, _)| offered(label)) {
        h.state_mut().settings_page = page;
        h.step();
        h.step();
        if h.query_all_by_label_contains(label).next().is_none() {
            missing.push(label);
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn searching_settings_goes_to_the_control() {
    let (_tmp, _root, mut h) = setup();
    run(&mut h, Command::Settings);
    assert!(!h.state().settings.advanced_settings);
    let field = h
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .last()
        .expect("the search box");
    field.click();
    h.step();
    h.event(egui::Event::Text("row dividers".into()));
    settle(&mut h);
    click(&mut h, "Row dividers in List view");
    assert!(h.state().settings.advanced_settings, "it is one of the advanced ones");
    assert!(!h.state().settings.list_dividers);
    let row = h
        .get_all_by_label("Row dividers in List view")
        .map(|n| n.rect())
        .next()
        .unwrap();
    assert!(h.ctx.content_rect().contains_rect(row), "scrolled into view: {row:?}");
}

#[test]
fn toolbar_sections_and_layouts_follow_the_user() {
    let (_tmp, root, mut h) = setup();
    assert!(h.query_by_label("Refresh (Ctrl+R)").is_none());
    let s = &mut h.state_mut().settings;
    s.set_toolbar_item("refresh", true);
    s.set_toolbar_item("new", false);
    s.toggle_pinned_place(&root.join("music"));
    settle(&mut h);
    assert!(h.query_by_label("Refresh (Ctrl+R)").is_some());
    assert!(h.query_by_label("New").is_none());

    assert!(
        h.query_all_by_label("music").count() >= 2,
        "in the list and in the sidebar"
    );
    click(&mut h, "PLACES");
    assert_eq!(h.query_all_by_label("music").count(), 1, "folded");
    click(&mut h, "PLACES");
    run(&mut h, Command::PlaceIcon(root.join("music")));
    click(&mut h, "Red");
    assert!(
        h.state().settings.place_icons[&*root.join("music").to_string_lossy()]
            .1
            .starts_with('#')
    );
    click(&mut h, "Default Look");
    assert!(h.state().settings.place_icons.is_empty());
    h.state_mut().icon_picker = None;

    let two = ferret_core::settings::Workspace::builtin()[3].clone();
    run(&mut h, Command::ApplyWorkspace(Box::new(two)));
    assert!(h.state().other.is_some() && !h.state().settings.show_preview);
    run(&mut h, Command::SaveWorkspace);
    h.state_mut().prompt.as_mut().unwrap().text = "Mine".into();
    h.state_mut().submit_prompt();
    assert!(h.state().settings.workspaces[0].split);
}

#[test]
fn settings_and_shortcuts_travel_in_a_file() {
    let (tmp, root, mut h) = setup();
    let app = h.state_mut();
    app.settings.single_click = true;
    app.settings.favorites.push(root.join("music"));
    app.settings.keybindings.insert("refresh".into(), "F5".into());
    let file = tmp.path().join("out.toml");
    let send = |h: &mut Harness<'_, App>, command, path: &Path| {
        run(h, command);
        h.state_mut().prompt.as_mut().unwrap().text = path.to_string_lossy().into_owned();
        h.state_mut().submit_prompt();
        settle(h);
    };
    send(&mut h, Command::ExportSettings, &file);
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains("music"), "no personal folders");
    drop(h);

    let mut h = open(&root, &tmp.path().join("other"));
    send(&mut h, Command::ImportSettings, &file);
    assert!(h.state().settings.single_click);
    assert_eq!(h.state().settings.keybindings["refresh"], "F5");

    fs::write(&file, "[keybindings]\nrefresh = \"F6\"\nnothing = \"F7\"\n").unwrap();
    send(&mut h, Command::ImportKeys, &file);
    assert_eq!(h.state().settings.keybindings.len(), 1);
    // A broken file says so and keeps the question open.
    fs::write(&file, "[keybindings").unwrap();
    send(&mut h, Command::ImportKeys, &file);
    assert!(h.state().prompt.as_ref().unwrap().error.is_some());
}

#[test]
fn help_windows_open_and_say_what_they_should() {
    let (_tmp, _root, mut h) = setup();
    h.state_mut().settings.typing = Typing::Vim;
    h.event(egui::Event::Text("?".into()));
    settle(&mut h);
    assert!(h.query_by_label("Ctrl+Shift+T").is_some() && h.query_by_label("g h").is_some());
    h.state_mut().cheat_sheet_open = false;
    run(&mut h, Command::Guide);
    assert!(h.query_by_label("Moving around").is_some());
    h.state_mut().guide_open = None;
    run(&mut h, Command::Diagnostics);
    let report = h.state().diagnostics.clone().unwrap();
    assert!(report.contains(env!("CARGO_PKG_VERSION")) && report.contains("== Plugins =="));
    if let Some(home) = std::env::home_dir() {
        assert!(!report.contains(&*home.to_string_lossy()), "no home folder");
    }
    h.state_mut().diagnostics = None;
    run(&mut h, Command::Feedback);
    assert!(h.query_by_label("Open in Browser").is_some());
    h.state_mut().feedback = None;

    // Hints come once.
    h.state_mut().tips_on = true;
    h.state_mut().settings.show_preview = false;
    let first = h.state().tab().entries[0].path.clone();
    h.state_mut().tab_mut().selected.insert(first);
    settle(&mut h);
    assert!(h.state().settings.seen_tips.contains("preview"));
}

#[test]
fn undo_history_window_and_go_menu() {
    let (_tmp, root, mut h) = setup();
    h.state_mut().tab_mut().selected.insert(root.join("a.txt"));
    run(&mut h, Command::SetLabel(Some("blue".into())));
    run(&mut h, Command::UndoHistory);
    click(&mut h, "Undo Last");
    assert!(h.state().settings.file_labels.is_empty());
    h.state_mut().undo_history_open = false;
    h.key_press_modifiers(Modifiers::NONE, Key::F3);
    settle(&mut h);
    for _ in 0..3 {
        run(&mut h, Command::Go(Location::Dir(root.join("music"))));
        run(&mut h, Command::Up);
    }
    assert!(!h.state().frequent_folders(3).is_empty());
    h.state_mut().settings.sidebar_sections.frequent = true;
    settle(&mut h);
    assert!(h.query_by_label("FREQUENT").is_some());
}

/// The cursor was left where it had been the last time, in any place of the new name.
#[test]
fn a_new_name_is_ready_to_be_typed_over_every_time() {
    let (_tmp, _root, mut h) = setup();
    let text = |h: &Harness<'_, App>| h.state().prompt.as_ref().unwrap().text.clone();
    for (command, typed) in [
        (Command::NewFolder, "kiwi"),
        (Command::NewFolder, "kiwi"),
        (Command::NewFile, "kiwi.txt"),
        (Command::NewFolder, "kiwi"),
    ] {
        run(&mut h, command);
        h.event(egui::Event::Text("kiwi".into()));
        settle(&mut h);
        assert_eq!(text(&h), typed);
        // It goes on from there, and the cursor stays in the middle of the name.
        h.key_press(Key::ArrowLeft);
        h.key_press(Key::ArrowLeft);
        settle(&mut h);
        h.event(egui::Event::Text("-".into()));
        settle(&mut h);
        assert_eq!(text(&h), typed.replace("kiwi", "ki-wi"));
        h.key_press(Key::Escape);
        settle(&mut h);
        assert!(h.state().prompt.is_none());
    }
}
