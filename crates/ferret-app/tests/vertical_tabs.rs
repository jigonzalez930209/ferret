//! The tabs in the sidebar, with the mouse.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;

use crisol::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;

fn names(app: &App) -> Vec<String> {
    app.tabs.iter().map(|t| t.location.label()).collect()
}

fn tab(h: &Harness<'_, App>, name: &str) -> egui::Rect {
    h.get_by_role_and_label(Role::Tab, &format!("Tab: {name}")).rect()
}

#[test]
fn they_are_chosen_moved_and_closed_in_the_sidebar() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    for d in ["one", "two", "three"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    let (cfg, start) = (tmp.path().join("cfg"), root.join("one"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 900.0))
        .with_step_dt(0.02)
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg)));
    let ctx = h.ctx.clone();
    for d in ["two", "three"] {
        h.state_mut().handle(&ctx, Command::OpenInNewTab(root.join(d)));
    }
    h.state_mut().handle(&ctx, Command::ToggleVerticalTabs);
    h.run_steps(3);
    assert_eq!(names(h.state()), ["one", "two", "three"]);
    let (one, two, three) = (tab(&h, "one"), tab(&h, "two"), tab(&h, "three"));
    assert!(one.bottom() <= two.top() && two.bottom() <= three.top() && one.right() < 300.0);
    if let Some(folder) = std::env::var_os("FERRET_SHOTS") {
        h.render()
            .unwrap()
            .save(Path::new(&folder).join("vertical.png"))
            .unwrap();
    }
    h.get_by_role_and_label(Role::Tab, "Tab: two").click();
    h.run_steps(2);
    assert_eq!(h.state().active, 1);

    // The last one, dragged above the first.
    h.hover_at(three.center());
    h.step();
    h.drag_at(three.center());
    h.step();
    for y in [three.top() - 10.0, two.center().y, one.top() + 2.0] {
        h.hover_at(egui::pos2(three.center().x, y));
        h.step();
    }
    h.drop_at(egui::pos2(three.center().x, one.top() + 2.0));
    h.run_steps(3);
    assert_eq!(names(h.state()), ["three", "one", "two"]);

    h.get_by_label("Close tab: one").click();
    h.run_steps(2);
    assert_eq!(names(h.state()), ["three", "two"]);
    h.query_all_by_label("New tab (Ctrl+T)").next().unwrap().click();
    h.run_steps(2);
    assert_eq!(h.state().tabs.len(), 3);
    // Without the sidebar they are above the files, as always.
    h.state_mut().handle(&ctx, Command::ToggleSidebar);
    h.run_steps(3);
    assert!(tab(&h, "two").top() < 70.0);
}
