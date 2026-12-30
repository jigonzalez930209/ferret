//! The icons of the desktop in the list, when this computer has a theme.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_core::settings::{IconSet, ViewMode};

#[test]
fn the_list_has_them_soon_and_never_stops() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(root.join("folder")).unwrap();
    for name in [
        "a.txt",
        "b.pdf",
        "c.tar.gz",
        "d.png",
        "e.mp3",
        "f.html",
        "Makefile",
        "g.unknown-kind",
    ] {
        fs::write(root.join(name), "x").unwrap();
    }
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 700.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    h.state_mut().settings.show_preview = false;
    let theme = ferret_core::icon_theme::Theme::load();
    let has = theme.picture(std::path::Path::new("a.txt"), false, 48).is_some();
    let ctx = h.ctx.clone();
    for view in [ViewMode::List, ViewMode::Grid] {
        h.state_mut().tab_mut().view = view;
        let mut pictures = Vec::new();
        for set in [IconSet::Material, IconSet::System] {
            h.state_mut().handle(&ctx, Command::UseIcons(set));
            for _ in 0..60 {
                h.step();
                std::thread::sleep(Duration::from_millis(10));
            }
            let picture = h.render().unwrap();
            if let Some(folder) = std::env::var_os("FERRET_SHOTS") {
                let name = format!("icons-{set:?}-{view:?}.png");
                picture.save(std::path::Path::new(&folder).join(name)).unwrap();
            }
            pictures.push(picture);
        }
        // A computer without a theme goes on with those of Ferret.
        assert_eq!(pictures[0] != pictures[1], has, "{view:?}");
    }
}
