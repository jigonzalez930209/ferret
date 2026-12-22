//! The keys of a split window, and tabs dragged from one half to the other or offered to
//! another window.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::tab::Location;
use ferret_core::cloud::State;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..25 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn key(h: &mut Harness<'_, App>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

fn setup() -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    for dir in ["left", "right", "third"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(root.join("left/a.txt"), "a").unwrap();
    fs::write(root.join("left/b.txt"), "b").unwrap();
    let (start, config) = (root.join("left"), tmp.path().join("config"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(config)));
    settle(&mut h);
    (tmp, root, h)
}

fn here(h: &Harness<'_, App>) -> PathBuf {
    h.state().tab().location.dir().unwrap().to_path_buf()
}

fn folders(tabs: &[ferret_app::tab::Tab]) -> Vec<String> {
    let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
    tabs.iter().filter_map(|t| t.location.dir().map(name)).collect()
}

#[test]
fn keys_open_switch_and_close_the_halves() {
    let (_tmp, root, mut h) = setup();
    key(&mut h, Modifiers::NONE, Key::F3);
    assert!(h.state().other.is_some());
    key(&mut h, Modifiers::NONE, Key::F8);
    h.state_mut().navigate(Location::Dir(root.join("right")));
    settle(&mut h);
    assert_eq!(here(&h), root.join("right"));
    key(&mut h, Modifiers::NONE, Key::F8);
    assert_eq!(here(&h), root.join("left"), "each half keeps its folder");

    // F5 and F6 offer the folder of the other half.
    for (k, file) in [(Key::F5, "a.txt"), (Key::F6, "b.txt")] {
        h.state_mut().tab_mut().selected = [root.join("left").join(file)].into();
        key(&mut h, Modifiers::NONE, k);
        let offered = h.state().prompt.as_ref().map(|p| PathBuf::from(&p.text));
        assert_eq!(offered, Some(root.join("right")), "{k:?}");
        h.state_mut().prompt = None;
        settle(&mut h);
    }

    key(&mut h, Modifiers::NONE, Key::F3);
    assert!(h.state().other.is_none());
}

#[test]
fn a_tab_is_dragged_to_the_other_half() {
    let (_tmp, root, mut h) = setup();
    key(&mut h, Modifiers::COMMAND, Key::T);
    h.state_mut().navigate(Location::Dir(root.join("third")));
    settle(&mut h);
    key(&mut h, Modifiers::NONE, Key::F3);
    assert_eq!(folders(&h.state().tabs), ["left", "third"]);

    let tabs: Vec<_> = h.get_all_by_label("Tab: left").map(|n| n.rect().center()).collect();
    let from = tabs.into_iter().min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    let to = egui::pos2(1150.0, 500.0);
    let button = |pressed, pos| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(button(true, from));
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        h.step();
    }
    h.event(button(false, to));
    settle(&mut h);
    assert_eq!(folders(&h.state().tabs), ["third"]);
    let other = h.state().other.as_ref().unwrap();
    assert!(
        folders(&other.tabs).contains(&"left".to_owned()),
        "{:?}",
        folders(&other.tabs)
    );
}

#[test]
fn a_tab_offered_by_another_window_is_taken() {
    let (tmp, root, mut h) = setup();
    let bus = tmp.path().join("config/dnd");
    fs::create_dir_all(&bus).unwrap();
    h.event(egui::Event::PointerGone);
    settle(&mut h);
    let offer = bus.join("tab-1.offer");
    fs::write(&offer, root.join("third").to_str().unwrap()).unwrap();
    h.event(egui::Event::PointerMoved(egui::pos2(600.0, 400.0)));
    settle(&mut h);
    assert!(!offer.exists(), "nobody else can take it");
    assert_eq!(here(&h), root.join("third"));
    assert_eq!(h.state().tabs.len(), 2);
}

#[test]
fn files_of_a_cloud_service_say_where_they_are() {
    let (_tmp, _root, mut h) = setup();
    for (i, state) in [State::Online, State::Conflict].into_iter().enumerate() {
        h.state_mut().tab_mut().entries[i].cloud = Some(state);
    }
    h.state_mut().tab_mut().refilter();
    settle(&mut h);
    let row = h.get_by_label("a.txt").rect();
    // The badge follows the name: some point after it explains itself.
    let mut explained = false;
    for x in (0..200).step_by(6) {
        h.event(egui::Event::PointerMoved(egui::pos2(
            row.left() + 30.0 + x as f32,
            row.center().y,
        )));
        settle(&mut h);
        explained |= h.query_by_label_contains("only online").is_some();
        if explained {
            break;
        }
    }
    assert!(explained);
    for view in [
        ferret_core::settings::ViewMode::Grid,
        ferret_core::settings::ViewMode::List,
    ] {
        h.state_mut().tab_mut().view = view;
        settle(&mut h);
        assert!(h.render().is_ok());
    }
}
