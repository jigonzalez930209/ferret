//! The usage report in the real app, and folders reloading when another program
//! changes them.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::usage_ui::ReportTab;
use ferret_core::settings::ViewMode;
use ferret_core::usage::FileKind;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn wait(h: &mut Harness<'_, App>, mut done: impl FnMut(&App) -> bool) {
    for _ in 0..300 {
        if done(h.state()) {
            return;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out");
}

fn write(path: &std::path::Path, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![1u8; bytes]).unwrap();
}

fn setup() -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("disk");
    write(&root.join("code/app.rs"), 20_000);
    write(&root.join("films/movie.mkv"), 900_000);
    write(&root.join("photos/beach.jpg"), 300_000);
    write(&root.join("node_modules/x/index.js"), 500_000);
    write(&root.join("backup.zip"), 400_000);
    let dir = root.clone();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    (tmp, root, h)
}

#[test]
fn report_kinds_largest_export_and_changes() {
    let (tmp, root, mut h) = setup();
    h.state_mut().settings.scan_exclude = vec!["node_modules".into()];
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::UsageReport);
    assert_eq!(h.state().tab().view, ViewMode::Map);
    wait(&mut h, |a| a.usage.report.is_some());
    let r = h.state().usage.report.clone().unwrap();
    assert_eq!(r.files, 4, "node_modules left out");
    assert_eq!(r.kinds[&FileKind::Video].bytes, 900_000);
    settle(&mut h);
    assert!(h.query_by_label_contains("1 excluded").is_some());
    // Untick Video: it leaves the largest list.
    h.state_mut().usage.hidden.insert(FileKind::Video);
    h.state_mut().usage.tab = ReportTab::Largest;
    settle(&mut h);
    assert!(h.query_by_label_contains("movie.mkv").is_none());
    assert!(h.query_by_label_contains("backup.zip").is_some());
    // Export.
    let csv = h.state_mut().export_usage(false).unwrap();
    assert!(fs::read_to_string(&csv).unwrap().contains("largest,"));
    let json = h.state_mut().export_usage(true).unwrap();
    assert!(json.starts_with(tmp.path().join("cfg")));
    // A second report compares with the first.
    write(&root.join("films/second.mkv"), 250_000);
    h.get_by_label("Scan again").click();
    wait(&mut h, |a| {
        a.usage.job.is_none() && a.usage.report.as_ref().is_some_and(|r| r.files == 5)
    });
    let (_, changes) = h.state().usage.changes.clone().unwrap();
    assert_eq!(changes[0].name, "films");
    assert_eq!(changes[0].delta(), 250_000);
    // Reveal a file: back in its folder, selected, List view.
    h.state_mut().usage.tab = ReportTab::Largest;
    h.state_mut().usage.hidden.clear();
    settle(&mut h);
    h.get_all_by_label("Reveal").next().unwrap().click();
    settle(&mut h);
    settle(&mut h);
    assert_eq!(h.state().tab().view, ViewMode::List);
    assert!(h.state().tab().selected.contains(&root.join("films/movie.mkv")));
}

#[test]
fn folder_reloads_when_another_program_changes_it() {
    let (_tmp, root, mut h) = setup();
    assert!(h.query_by_label("late.txt").is_none());
    std::thread::sleep(Duration::from_millis(1100));
    fs::write(root.join("late.txt"), "hi").unwrap();
    wait(&mut h, |a| a.tab().entries.iter().any(|e| e.name == "late.txt"));
}

/// `SHOT_OUT=/dir cargo test --test usage_report -- --ignored`.
#[test]
#[ignore]
fn usage_report_screens() {
    let out = PathBuf::from(std::env::var("SHOT_OUT").unwrap_or_else(|_| "/tmp".into()));
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("disk");
    write(&root.join("code/app.rs"), 20_000);
    write(&root.join("films/movie.mkv"), 900_000);
    write(&root.join("films/trailer.mp4"), 120_000);
    write(&root.join("photos/beach.jpg"), 300_000);
    write(&root.join("music/song.flac"), 200_000);
    write(&root.join("backup.zip"), 400_000);
    write(&root.join("tools/app.exe"), 90_000);
    let dir = root.clone();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::UsageReport);
    wait(&mut h, |a| a.usage.report.is_some());
    settle(&mut h);
    h.render().unwrap().save(out.join("usage-types.png")).unwrap();
    h.state_mut().usage.tab = ReportTab::Largest;
    settle(&mut h);
    h.render().unwrap().save(out.join("usage-largest.png")).unwrap();
}
