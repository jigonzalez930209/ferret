//! The menu of the filter, what is in a folder under the mouse, where a new tab opens and
//! what My PC offers.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::tab::Location;
use ferret_core::settings::{NewTab, Settings};

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

fn open(tmp: &Path, change: impl FnOnce(&mut Settings)) -> Harness<'static, App> {
    let work = tmp.join("work");
    fs::create_dir_all(work.join("trip/inner")).unwrap();
    for i in 0..12 {
        fs::write(work.join(format!("trip/day {i}.txt")), "x").unwrap();
    }
    for name in ["a.png", "b.png", "notes.txt"] {
        fs::write(work.join(name), "x").unwrap();
    }
    let config = tmp.join("config");
    let mut settings = Settings {
        show_preview: false,
        welcomed: true,
        ..Default::default()
    };
    change(&mut settings);
    ferret_core::settings::save_to(&settings, &config.join("settings.toml")).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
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
fn the_menu_writes_the_filter() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path(), |s| s.sidebar_open = false);
    h.get_by_label("Filter by kind, date, size…").click();
    settle(&mut h);
    h.get_by_label("Pictures").click();
    settle(&mut h);
    assert_eq!(h.state().tab().filter, "kind:image");
    assert_eq!(names(h.state()), ["a.png", "b.png"]);
    h.get_by_label("txt").click();
    settle(&mut h);
    assert_eq!(h.state().tab().filter, "kind:image ext:txt");
    // The same again takes it out, and the menu stays open meanwhile.
    h.get_by_label("Pictures").click();
    settle(&mut h);
    assert_eq!(names(h.state()), ["notes.txt"]);
    h.get_by_label("Clear").click();
    settle(&mut h);
    assert_eq!(names(h.state()).len(), 4);
}

/// Rests the mouse on a file for so long.
fn rest(h: &mut Harness<'_, App>, name: &str, time: Duration) {
    let at = h.get_all_by_label(name).last().unwrap().rect().left_center() + egui::vec2(40.0, 0.0);
    h.hover_at(at);
    let start = Instant::now();
    while start.elapsed() < time {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_folder_shows_what_it_has_when_the_mouse_rests() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path(), |_| {});
    rest(&mut h, "trip", Duration::from_millis(300));
    assert!(h.query_by_label("trip: 13 items").is_none(), "not while passing by");
    rest(&mut h, "trip", Duration::from_millis(1300));
    assert!(h.query_by_label("trip: 13 items").is_some());
    assert!(h.query_by_label("and 5 more").is_some());
    rest(&mut h, "notes.txt", Duration::from_millis(200));
    assert!(h.query_by_label("trip: 13 items").is_none());

    h.state_mut().settings.peek_folders = false;
    rest(&mut h, "trip", Duration::from_millis(1200));
    assert!(h.query_by_label("trip: 13 items").is_none(), "switched off");
}

#[test]
fn a_new_tab_opens_where_it_is_told() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path(), |_| {});
    let work = Location::Dir(tmp.path().join("work"));
    run(&mut h, Command::NewTab);
    assert_eq!(h.state().tab().location, work);
    h.state_mut().settings.new_tab = NewTab::MyPc;
    run(&mut h, Command::NewTab);
    assert_eq!(h.state().tab().location, Location::MyPc);
    h.state_mut().settings.new_tab = NewTab::Home;
    run(&mut h, Command::NewTab);
    assert_eq!(h.state().tab().location, Location::Dir(dirs::home_dir().unwrap()));
}

#[test]
fn my_pc_has_what_was_starred_and_saved() {
    let tmp = tempfile::tempdir().unwrap();
    let trip = tmp.path().join("work/trip");
    let mut h = open(tmp.path(), |s| {
        s.sidebar_open = false;
        s.favorites = vec![trip.clone()];
        let group = ferret_core::settings::TabGroup::of(s, "Photos of June");
        s.tab_groups.push(group);
    });
    run(&mut h, Command::Go(Location::MyPc));
    assert!(h.query_by_label("Photos of June").is_some());
    h.get_by_label("trip").click();
    settle(&mut h);
    assert_eq!(h.state().tab().location, Location::Dir(trip));
    h.state_mut().settings.home_extras = false;
    run(&mut h, Command::Go(Location::MyPc));
    assert!(h.query_by_label("Photos of June").is_none());
}

#[test]
fn the_family_of_icons_is_chosen_and_kept() {
    use ferret_core::settings::IconSet;
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path(), |s| s.plain_icons = true);
    for set in [IconSet::Neon, IconSet::Classic, IconSet::Material] {
        run(&mut h, Command::UseIcons(set));
        let kept = ferret_core::settings::load_from(&tmp.path().join("config/settings.toml"));
        assert_eq!(kept.icon_set, set);
        // Choosing a family asks for color.
        assert!(!kept.plain_icons);
    }
}

#[test]
fn only_a_window_made_for_it_is_seen_through() {
    use crisol::eframe::App as _;
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path(), |s| s.window_opacity = 60);
    let visuals = egui::Visuals::dark();
    assert!(h.state().clear_color(&visuals)[3] > 0.99, "it would be black behind");
    h.state_mut().see_through = true;
    settle(&mut h);
    assert_eq!(h.state().clear_color(&visuals), [0.0; 4]);
}
