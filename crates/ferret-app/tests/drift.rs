//! Positions and heights of what is on screen, at each density, compared with
//! `tests/drift/*.txt`. A change of look that was not meant fails here; for one that was:
//! `UPDATE_DRIFT=1 cargo test -p ferret-app --test drift`.
//!
//! Widths are left out: they follow the fonts of each computer.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::tab::Location;
use ferret_core::places::{DriveKind, Volume};
use ferret_core::settings::ViewMode;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..10 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn note(out: &mut String, h: &Harness<'_, App>, labels: &[&str]) {
    for label in labels {
        let mut found: Vec<(i32, i32)> = h
            .query_all_by_label(label)
            .map(|n| (n.rect().top().round() as i32, n.rect().height().round() as i32))
            .collect();
        found.sort_unstable();
        writeln!(out, "  {label}: {found:?}").unwrap();
    }
}

fn check(name: &str, now: &str) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/drift").join(name);
    if std::env::var_os("UPDATE_DRIFT").is_some() {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, now).unwrap();
        return;
    }
    let before = fs::read_to_string(&file).unwrap_or_default().replace("\r\n", "\n");
    assert_eq!(
        before, now,
        "{name}: the layout changed (see the top of tests/drift.rs)"
    );
}

/// As [`check`], with every number up to `slack` pixels away: the letters of each system
/// are not exactly as high.
fn check_near(name: &str, now: &str, slack: i32) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/drift").join(name);
    let before = fs::read_to_string(&file).unwrap_or_default().replace("\r\n", "\n");
    let numbers = |text: &str| -> Vec<i32> {
        text.split(|c: char| !c.is_ascii_digit() && c != '-')
            .filter_map(|n| n.parse().ok())
            .collect()
    };
    let words = |text: &str| text.replace(|c: char| c.is_ascii_digit() || c == '-', "");
    let near = numbers(&before)
        .iter()
        .zip(numbers(now))
        .all(|(a, b)| (a - b).abs() <= slack);
    if words(&before) != words(now) || !near {
        check(name, now);
    }
}

fn app(tmp: &Path) -> Harness<'static, App> {
    let root = tmp.join("files");
    for d in ["alpha", "beta"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    for f in ["one.txt", "two.txt"] {
        fs::write(root.join(f), f).unwrap();
    }
    let cfg = tmp.join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    h.state_mut().settings.show_preview = false;
    h.state_mut().volumes = Vec::new();
    settle(&mut h);
    h
}

#[test]
fn views_at_each_density() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = app(tmp.path());
    let ctx = h.ctx.clone();
    let mut out = String::new();
    for density in ["compact", "default", "comfortable"] {
        h.state_mut().settings.density = density.into();
        h.state_mut().apply_appearance(&ctx);
        for view in [ViewMode::List, ViewMode::Grid, ViewMode::Columns] {
            h.state_mut().tab_mut().view = view;
            settle(&mut h);
            writeln!(out, "{density} {view:?}").unwrap();
            let rows = ["Home", "Back (Alt+Left)", "alpha", "beta", "one.txt", "two.txt"];
            note(&mut out, &h, &rows);
        }
    }
    check("views.txt", &out);
}

#[test]
fn my_pc_with_each_kind_of_drive() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = app(tmp.path());
    let kinds = [
        DriveKind::Nvme,
        DriveKind::Ssd,
        DriveKind::Hdd,
        DriveKind::Usb,
        DriveKind::Network,
    ];
    h.state_mut().volumes = kinds
        .into_iter()
        .map(|kind| Volume {
            label: format!("{kind:?}"),
            mount: format!("/drift/{kind:?}").into(),
            fs_type: "ext4".into(),
            total: 1 << 40,
            free: 1 << 39,
            is_removable: kind == DriveKind::Usb,
            kind,
            ..Default::default()
        })
        .collect();
    h.state_mut().navigate(Location::MyPc);
    h.state_mut().settings.sidebar_open = false;
    settle(&mut h);
    // The sidebar and the page, each from its first bar down: what is above depends on
    // the folders of each computer.
    let rects = |label: &str| h.get_all_by_label(label).map(|n| n.rect()).collect::<Vec<_>>();
    let bars = rects("50% used");
    let wide = |r: &egui::Rect| r.height() > 9.0;
    let sidebar = bars.iter().filter(|r| !wide(r)).map(|r| r.right()).fold(0.0, f32::max);
    let mut out = String::new();
    for (part, in_page) in [("sidebar", false), ("page", true)] {
        let here = |r: &egui::Rect| (r.left() > sidebar) == in_page;
        let top = bars
            .iter()
            .filter(|r| here(r))
            .map(|r| r.top())
            .fold(f32::MAX, f32::min);
        for (name, label) in [
            ("bars", "50% used"),
            ("eject usb", "Eject /drift/Usb"),
            ("eject network", "Eject /drift/Network"),
        ] {
            let all: Vec<_> = rects(label)
                .iter()
                .filter(|r| here(r))
                .map(|r| ((r.top() - top).round() as i32, r.height().round() as i32))
                .collect();
            writeln!(out, "{part} {name}: {all:?}").unwrap();
        }
    }
    check_near("my-pc.txt", &out, 3);
}
