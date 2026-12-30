//! Folders that are kept the same, from the window to the files.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_core::pairs::{Act, Pair};

fn until(h: &mut Harness<'_, App>, what: &str, mut so: impl FnMut(&App) -> bool) {
    let begun = Instant::now();
    while !so(h.state()) {
        assert!(begun.elapsed() < Duration::from_secs(20), "never: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(3));
    }
    h.run_steps(3);
}

fn put(path: &Path, text: &str, minutes: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(minutes * 60))
        .unwrap();
}

fn compare(h: &mut Harness<'_, App>) -> Vec<(PathBuf, Act, bool)> {
    let ctx = h.ctx.clone();
    until(h, "the end of the last one", |a| !a.pairs.is_busy());
    h.state_mut().handle(&ctx, Command::SyncPairs);
    h.run_steps(3);
    h.get_by_label("Compare").click();
    until(h, "the plan", |a| a.pairs.plan().is_some());
    let plan = h.state().pairs.plan().unwrap().iter();
    plan.map(|(s, on)| (s.path.clone(), s.act, *on)).collect()
}

fn synchronize(h: &mut Harness<'_, App>) {
    h.get_by_label("Synchronize").click();
    h.run_steps(3);
    until(h, "the end", |a| !a.pairs.is_busy());
}

#[test]
fn both_sides_end_the_same() {
    let tmp = tempfile::tempdir().unwrap();
    let (left, right) = (tmp.path().join("laptop"), tmp.path().join("stick"));
    put(&left.join("a.txt"), "a", 5);
    put(&left.join("new/deep/b.txt"), "b", 5);
    put(&left.join("clash.txt"), "mine", 5);
    put(&right.join("clash.txt"), "yours!", 5);
    put(&right.join("theirs.txt"), "t", 5);
    let (dir, cfg) = (left.clone(), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 820.0))
        .with_step_dt(0.02)
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    h.state_mut().settings.sync_pairs.push(Pair {
        left: left.clone(),
        right: right.clone(),
        both_ways: true,
        ..Default::default()
    });
    h.run_steps(3);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::SyncPairs);
    h.run_steps(3);
    let shot = |h: &mut Harness<'_, App>, name: &str| {
        if let Ok(dir) = std::env::var("FERRET_SHOTS") {
            h.run_steps(10);
            h.render().unwrap().save(Path::new(&dir).join(name)).unwrap();
        }
    };
    shot(&mut h, "pairs-edit.png");
    let plan = compare(&mut h);
    let of = |path: &str, act, on| (PathBuf::from(path), act, on);
    assert_eq!(
        plan,
        [
            of("a.txt", Act::ToRight, true),
            of("clash.txt", Act::Leave, false),
            of("new", Act::ToRight, true),
            of("theirs.txt", Act::ToLeft, true),
        ]
    );
    shot(&mut h, "pairs-plan.png");
    assert!(!right.join("a.txt").exists(), "it was only a look");
    h.get_by_label("a.txt, To the right").click();
    h.run_steps(2);
    synchronize(&mut h);
    assert!(!right.join("a.txt").exists(), "that one was not marked");
    assert_eq!(fs::read_to_string(right.join("new/deep/b.txt")).unwrap(), "b");
    assert_eq!(fs::read_to_string(left.join("theirs.txt")).unwrap(), "t");
    assert_eq!(fs::read_to_string(left.join("clash.txt")).unwrap(), "mine");

    // Now it knows what both had: one that is changed goes, and what is left is told again.
    put(&left.join("theirs.txt"), "changed here", 0);
    let plan = compare(&mut h);
    assert_eq!(
        plan,
        [
            of("a.txt", Act::ToRight, true),
            of("clash.txt", Act::Leave, false),
            of("theirs.txt", Act::ToRight, true),
        ]
    );
    synchronize(&mut h);
    assert_eq!(fs::read_to_string(right.join("theirs.txt")).unwrap(), "changed here");
    assert_eq!(compare(&mut h).len(), 1, "only the one that changed on both");
}

#[test]
fn a_pair_begins_with_the_folder_in_front_and_can_be_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("files");
    fs::create_dir_all(&dir).unwrap();
    let (start, cfg) = (dir.clone(), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 820.0))
        .with_step_dt(0.02)
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg)));
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::SyncPairs);
    h.run_steps(3);
    assert_eq!(h.state().settings.sync_pairs[0].left, dir);
    assert!(h.query_by_label_contains("Write the two folders").is_some());
    h.get_by_label("Remove This Pair").click();
    h.run_steps(3);
    assert!(h.state().settings.sync_pairs.is_empty() && !h.state().pairs.open);
}
