//! Renders the real app through each v0.4–v0.10 feature and saves screenshots.
//! Run: `TOUR_OUT=/some/dir cargo test -p ferret-app --test visual_tour -- --ignored --nocapture`
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use ferret_app::App;
use ferret_app::app::SettingsPage;
use ferret_app::commands::Command;
use ferret_app::tab::Location;
use ferret_core::places::{DriveKind, Volume};
use ferret_core::settings::ViewMode;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..30 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn shot(h: &mut Harness<'_, App>, out: &std::path::Path, name: &str) {
    settle(h);
    let img = h.render().expect("render");
    img.save(out.join(format!("{name}.png"))).unwrap();
    println!("saved {name}");
}

#[test]
#[ignore = "visual tour; writes PNGs"]
fn tour() {
    let out = PathBuf::from(std::env::var("TOUR_OUT").unwrap());
    fs::create_dir_all(&out).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Documents");
    fs::create_dir_all(root.join("Photos")).unwrap();
    fs::create_dir_all(root.join("Projects")).unwrap();
    for (n, len) in [
        ("report.pdf", 2_400_000),
        ("notes.txt", 1200),
        ("draft notes.txt", 300),
        ("budget.xlsx", 50_000),
        ("song.mp3", 4_000_000),
        ("archive.zip", 900_000),
    ] {
        fs::write(root.join(n), vec![b'x'; len]).unwrap();
    }
    let png = image::RgbaImage::from_fn(64, 40, |x, y| image::Rgba([(x * 4) as u8, (y * 6) as u8, 180, 255]));
    png.save(root.join("sunset.png")).unwrap();
    fs::write(root.join("Photos/a.jpg"), "x").unwrap();
    let cfg = tmp.path().join("config/ferret-rs");
    let dir = root.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().volumes = vec![
        Volume {
            label: "File System".into(),
            mount: "/".into(),
            fs_type: "ext4".into(),
            total: 500 << 30,
            free: 120 << 30,
            is_removable: false,
            kind: DriveKind::Nvme,
            ..Default::default()
        },
        Volume {
            label: "KINGSTON".into(),
            mount: root.join("Projects"),
            fs_type: "vfat".into(),
            total: 32 << 30,
            free: 20 << 30,
            is_removable: true,
            kind: DriveKind::Usb,
            ..Default::default()
        },
        Volume {
            label: "NAS".into(),
            mount: root.join("Photos"),
            fs_type: "nfs4".into(),
            total: 4 << 40,
            free: 1 << 40,
            is_removable: false,
            kind: DriveKind::Network,
            ..Default::default()
        },
    ];

    // v0.4 list: zebra + dividers + selection pill; density.
    h.state_mut().settings.list_zebra = true;
    h.state_mut().settings.list_dividers = true;
    h.state_mut().tab_mut().selected = [root.join("notes.txt")].into_iter().collect();
    shot(&mut h, &out, "04-list-zebra-dividers-pill");
    h.state_mut().settings.density = "compact".into();
    h.state_mut().apply_appearance(&ctx);
    shot(&mut h, &out, "04-density-compact");
    h.state_mut().settings.density = "comfortable".into();
    h.state_mut().apply_appearance(&ctx);
    shot(&mut h, &out, "04-density-spacious");
    h.state_mut().settings.density = "default".into();
    h.state_mut().apply_appearance(&ctx);
    // grid thumbnails + ext badges + labels (v0.10)
    h.state_mut().tab_mut().selected = [root.join("report.pdf"), root.join("sunset.png")].into_iter().collect();
    h.state_mut().handle(&ctx, Command::SetLabel(Some("red".into())));
    h.state_mut().tab_mut().selected.clear();
    h.state_mut().handle(&ctx, Command::SetView(ViewMode::Grid));
    shot(&mut h, &out, "04-grid-thumbs-badges-labels");
    h.state_mut().handle(&ctx, Command::SetView(ViewMode::List));
    // My PC: badges + eject
    h.state_mut().navigate(Location::MyPc);
    shot(&mut h, &out, "04-mypc-badges-eject");
    h.state_mut().navigate(Location::Dir(root.clone()));

    // v0.5 settings: themes page + editor
    h.state_mut().settings_open = true;
    h.state_mut().settings_page = SettingsPage::Appearance;
    shot(&mut h, &out, "05-settings-themes");
    let dark = crisol::theme::current(&ctx);
    h.state_mut().theme_draft = Some(ferret_app::theme_editor::Draft::from_theme("My theme", &dark, None));
    h.state_mut()
        .theme_draft
        .as_mut()
        .unwrap()
        .colors
        .insert("accent".into(), [230, 60, 120]);
    h.state_mut().apply_appearance(&ctx);
    shot(&mut h, &out, "05-theme-editor-live");
    h.state_mut().theme_draft = None;
    h.state_mut().settings.corner_style = "sharp".into();
    h.state_mut().settings.flat_shadows = true;
    h.state_mut().apply_appearance(&ctx);
    h.state_mut().settings_open = false;
    h.state_mut().navigate(Location::MyPc);
    shot(&mut h, &out, "05-sharp-flat-mypc");
    h.state_mut().settings.corner_style = "rounded".into();
    h.state_mut().settings.flat_shadows = false;
    h.state_mut().apply_appearance(&ctx);
    h.state_mut().navigate(Location::Dir(root.clone()));

    // v0.6/v0.7 settings: general page (presets + layout) and shortcuts
    h.state_mut().settings_open = true;
    h.state_mut().settings_page = SettingsPage::General;
    shot(&mut h, &out, "06-07-settings-general");
    h.state_mut().settings_page = SettingsPage::Shortcuts;
    shot(&mut h, &out, "07-settings-shortcuts");
    h.state_mut().settings_open = false;
    // v0.6 layout: terminal + new folder buttons, no hints
    h.state_mut().settings.toolbar.terminal = true;
    h.state_mut().settings.toolbar.new_folder = true;
    h.state_mut().settings.status_bar.hints = false;
    shot(&mut h, &out, "06-toolbar-custom");
    // palette
    h.state_mut().handle(&ctx, Command::CommandPalette);
    shot(&mut h, &out, "06-command-palette");
    h.state_mut().palette_open = false;

    // v0.8 pinned tab
    h.state_mut().handle(&ctx, Command::NewTab);
    h.state_mut().navigate(Location::Dir(root.join("Photos")));
    h.state_mut().handle(&ctx, Command::TogglePinTab);
    shot(&mut h, &out, "08-pinned-tab");
    h.state_mut().handle(&ctx, Command::SelectTab(0));

    // v0.9 batch rename dialog
    h.state_mut().tab_mut().selected = [
        root.join("notes.txt"),
        root.join("draft notes.txt"),
        root.join("budget.xlsx"),
    ]
    .into_iter()
    .collect();
    h.state_mut().handle(&ctx, Command::Rename);
    h.state_mut().batch_rename.as_mut().unwrap().rules.template = "{mtime:YYYY-MM-DD}_{n:02}.{ext}".into();
    shot(&mut h, &out, "09-batch-rename");
    h.state_mut().batch_rename.as_mut().unwrap().rules.template = "same.{ext}".into();
    shot(&mut h, &out, "09-batch-rename-conflicts");
    h.state_mut().batch_rename = None;

    // Tall window: the theme editor, preset preview and shortcut capture fit on screen.
    h.set_size(egui::vec2(1280.0, 1700.0));
    h.state_mut().settings_open = true;
    h.state_mut().settings_page = SettingsPage::Appearance;
    h.state_mut().theme_draft = Some(ferret_app::theme_editor::Draft::from_theme("My theme", &dark, None));
    h.state_mut()
        .theme_draft
        .as_mut()
        .unwrap()
        .colors
        .insert("text_muted".into(), [60, 66, 74]);
    h.state_mut().apply_appearance(&ctx);
    settle(&mut h);
    // Scroll the settings page down to the editor with real wheel events.
    let over = egui::pos2(700.0, 900.0);
    h.event(egui::Event::PointerMoved(over));
    for _ in 0..12 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -120.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    shot(&mut h, &out, "05-theme-editor-panel");
    h.state_mut().theme_draft = None;
    h.state_mut().apply_appearance(&ctx);
    h.state_mut().settings_page = SettingsPage::General;
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("preset-pending"), 3usize));
    shot(&mut h, &out, "07-preset-preview");
    h.state_mut().settings_page = SettingsPage::Shortcuts;
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("shortcut-capture"), "quit".to_owned()));
    shot(&mut h, &out, "07-shortcut-capture");
    h.state_mut().settings_open = false;
    h.set_size(egui::vec2(1280.0, 760.0));
    h.state_mut().settings.density = "compact".into();
    h.state_mut().apply_appearance(&ctx);
    shot(&mut h, &out, "04-density-compact-fixed");
    h.state_mut().settings.density = "default".into();
    h.state_mut().apply_appearance(&ctx);

    // v0.10 filter + collections
    h.state_mut().tab_mut().filter = "ext:txt,pdf size:>1kb".into();
    h.state_mut().tab_mut().refilter();
    h.state_mut().handle(&ctx, Command::SaveFilterAsCollection);
    shot(&mut h, &out, "10-query-filter-collection");
}
