//! Tab power features: pinning, bulk close, reordering, folder compare.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::tab::Location;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..30 {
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
fn pin_close_others_move_and_compare() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::write(a.join("only_a.txt"), "x").unwrap();
    fs::write(a.join("both.txt"), "same").unwrap();
    fs::write(b.join("both.txt"), "same").unwrap();
    fs::write(b.join("only_b.txt"), "y").unwrap();

    let mut h = make_app(tmp.path().to_path_buf(), tmp.path().join("config/ferret-rs"));
    settle(&mut h);
    let ctx = h.ctx.clone();

    h.state_mut().handle(&ctx, Command::NewTab);
    h.state_mut().navigate(Location::Dir(a.clone()));
    h.state_mut().handle(&ctx, Command::NewTab);
    h.state_mut().navigate(Location::Dir(b.clone()));
    settle(&mut h);
    assert_eq!(h.state().tabs.len(), 3);

    // Compare tab a with the next tab (b): only_a.txt is only here.
    h.state_mut().handle(&ctx, Command::SelectTab(1));
    settle(&mut h);
    h.state_mut().handle(&ctx, Command::CompareWithNextTab);
    let selected: Vec<_> = h.state().tab().selected.iter().cloned().collect();
    assert_eq!(selected, vec![a.join("only_a.txt")]);

    // A pinned tab refuses to close and survives "close others".
    h.state_mut().handle(&ctx, Command::TogglePinTab);
    assert!(h.state().tab().pinned);
    assert_eq!(
        h.state().active,
        0,
        "a pinned tab moves to the pinned group at the left"
    );
    h.state_mut().handle(&ctx, Command::CloseTab(0));
    assert_eq!(h.state().tabs.len(), 3, "pinned tab is not closed");
    h.state_mut().handle(&ctx, Command::SelectTab(2));
    h.state_mut().handle(&ctx, Command::CloseOtherTabs);
    assert_eq!(h.state().tabs.len(), 2, "kept: the active tab and the pinned one");
    assert!(h.state().tabs.iter().any(|t| t.pinned));

    // Moving swaps tab positions and follows the active tab.
    let before = h.state().active;
    h.state_mut().handle(&ctx, Command::MoveTabLeft);
    if before > 0 {
        assert_eq!(h.state().active, before - 1);
    }
}

#[test]
fn tearing_a_tab_off_asks_for_a_new_window_on_its_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a");
    fs::create_dir_all(&a).unwrap();
    let mut h = make_app(tmp.path().to_path_buf(), tmp.path().join("config/ferret-rs"));
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::NewTab);
    h.state_mut().navigate(Location::Dir(a.clone()));
    settle(&mut h);
    h.state_mut().handle(&ctx, Command::TearOffTab(1));
    assert_eq!(h.state().last_window_launch, Some(a));
}
