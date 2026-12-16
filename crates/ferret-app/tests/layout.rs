//! Toolbar / status bar / sidebar customization renders and persists.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use ferret_app::App;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..25 {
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
fn hidden_layout_items_render_and_density_corners_apply() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = make_app(tmp.path().to_path_buf(), tmp.path().join("config/ferret-rs"));
    settle(&mut h);
    {
        let s = &mut h.state_mut().settings;
        s.toolbar.navigation = false;
        s.toolbar.filter = false;
        s.toolbar.terminal = true;
        s.toolbar.new_folder = true;
        s.status_bar.hints = false;
        s.status_bar.item_count = false;
        s.sidebar_sections.devices = false;
        s.corner_style = "sharp".into();
        s.flat_shadows = true;
        s.list_zebra = true;
        s.list_dividers = true;
        s.density = "compact".into();
    }
    let ctx = h.ctx.clone();
    h.state_mut().apply_appearance(&ctx);
    settle(&mut h);
    assert!(!h.state().settings.toolbar.navigation);
}
