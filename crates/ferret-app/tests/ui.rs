//! Drives the real application headlessly with egui_kittest: listing, selection,
//! preview, view switching, and a rendered screenshot of each screen.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_core::settings::ViewMode;

fn fixture(root: &Path) -> PathBuf {
    let dir = root.join("project");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::write(dir.join("src/main.rs"), "fn main() {\n    println!(\"hello\");\n}\n").unwrap();
    fs::write(
        dir.join("renderer_pipeline.rs"),
        "pub struct Pipeline {\n    device: Device,\n}\n\nimpl Pipeline {\n    pub fn draw(&mut self) {}\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("README.md"),
        "# Project\n\nA *test* fixture.\n\n- one\n- two\n",
    )
    .unwrap();
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    fs::write(dir.join("data.bin"), [0u8, 1, 2, 3, 4, 5]).unwrap();
    image::RgbaImage::from_fn(64, 48, |x, y| image::Rgba([(x * 4) as u8, (y * 5) as u8, 160, 255]))
        .save(dir.join("assets/gradient.png"))
        .unwrap();
    dir
}

/// Steps frames while workers finish.
fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn cmd(h: &mut Harness<'_, App>, c: ferret_app::commands::Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, c);
}

fn save(h: &mut Harness<'_, App>, name: &str) {
    let Some(dir) = std::env::var_os("FERRET_SCREENSHOTS") else {
        return;
    };
    let image = h.render().expect("render");
    let dir = PathBuf::from(dir);
    fs::create_dir_all(&dir).unwrap();
    image.save(dir.join(format!("{name}.png"))).unwrap();
}

#[test]
fn explorer_end_to_end() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = fixture(tmp.path());
    let start = dir.clone();
    // Keep the user's real settings untouched.
    let config = tmp.path().join("config/ferret-rs");
    // FERRET_SIZES="text,scale" (percent) renders the screenshots at those sizes.
    if let Some((text, scale)) = std::env::var("FERRET_SIZES")
        .ok()
        .and_then(|v| v.split_once(',').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())))
    {
        let sizes = ferret_core::settings::Settings {
            text_size: text,
            ui_scale: scale,
            ..Default::default()
        };
        ferret_core::settings::save_to(&sizes, &config.join("settings.toml")).unwrap();
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(config)));
    settle(&mut h);
    assert_eq!(h.state().tab().visible.len(), 6, "listing loaded");
    // Folders first, natural order.
    assert_eq!(h.state().tab().visible_entry(0).unwrap().name, "assets");
    h.get_by_label("renderer_pipeline.rs").click();
    settle(&mut h);
    assert_eq!(h.state().tab().selected.len(), 1);
    assert!(h.state().preview.loaded.is_some(), "preview loaded on a worker");
    save(&mut h, "01-list-preview");

    cmd(&mut h, ferret_app::commands::Command::Details);
    settle(&mut h);
    save(&mut h, "02-details");
    h.state_mut().details = None;

    cmd(&mut h, ferret_app::commands::Command::SetView(ViewMode::Grid));
    cmd(
        &mut h,
        ferret_app::commands::Command::Go(ferret_app::tab::Location::Dir(dir.join("assets"))),
    );
    settle(&mut h);
    save(&mut h, "03-grid");
    cmd(&mut h, ferret_app::commands::Command::Back);
    settle(&mut h);
    assert_eq!(h.state().tab().location, ferret_app::tab::Location::Dir(dir.clone()));

    cmd(&mut h, ferret_app::commands::Command::SetView(ViewMode::Columns));
    settle(&mut h);
    h.get_by_label("src").click();
    settle(&mut h);
    assert_eq!(h.state().tab().columns.len(), 1, "column chain opened");
    save(&mut h, "04-columns");

    h.state_mut().settings_open = true;
    settle(&mut h);
    save(&mut h, "05-settings");
    h.state_mut().settings_page = ferret_app::app::SettingsPage::Plugins;
    settle(&mut h);
    save(&mut h, "06-plugins");
    h.state_mut().settings_open = false;

    // Copy through the engine with the copier window open.
    let dest = tmp.path().join("backup");
    fs::create_dir(&dest).unwrap();
    let src = vec![dir.join("src"), dir.join("README.md")];
    // The harness clock runs fast: keep the finished window for the screenshot.
    h.state_mut().settings.copy.auto_close_secs = 0;
    h.state_mut().start_copy(ferret_copy::Op::Copy, src, dest.clone());
    settle(&mut h);
    assert_eq!(h.state().copies.len(), 1, "the copier window is open");
    save(&mut h, "07-copier");
    assert!(h.state().copies.iter().all(|c| c.finished()));
    assert_eq!(fs::read_to_string(dest.join("src/main.rs")).unwrap().lines().count(), 3);

    // Settings went to the temporary config folder.
    assert!(tmp.path().join("config/ferret-rs/settings.toml").exists());
}
