//! What a first day shows, and that nobody else's screen changes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_core::settings::ViewMode;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..12 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

fn shown(h: &Harness<'_, App>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

#[test]
fn a_first_day_is_simple_and_one_click_shows_the_rest() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, config) = (tmp.path().to_path_buf(), tmp.path().join("config/ferret-rs"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)));
    settle(&mut h);
    let all = ["Columns (Ctrl+3)", "Disk usage map (Ctrl+4)", "Photos (Ctrl+5)"];
    assert!(all.iter().all(|l| shown(&h, l)), "as it always was");

    h.state_mut().first_day();
    settle(&mut h);
    assert!(shown(&h, "List (Ctrl+1)") && shown(&h, "Grid (Ctrl+2)"));
    assert!(all.iter().all(|l| !shown(&h, l)));

    // What is in use is in sight, to see which one it is.
    run(&mut h, Command::SetView(ViewMode::Columns));
    assert!(shown(&h, "Columns (Ctrl+3)") && !shown(&h, "Photos (Ctrl+5)"));

    run(&mut h, Command::ToggleSimple);
    assert!(all.iter().all(|l| shown(&h, l)));
}
