//! The Clean Up window in the real app. Everything runs in a child process whose
//! trash is inside a temporary folder, so the user's own trash is never touched.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::cleanup_ui::{CleanupTab, RuleChoice};
use ferret_app::commands::Command;
use ferret_core::dupes::Resolve;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..30 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn wait(h: &mut Harness<'_, App>, mut done: impl FnMut(&App) -> bool) {
    for _ in 0..400 {
        if done(h.state()) {
            return;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out");
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn cleanup_window() {
    let tmp = tempfile::tempdir().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "cleanup_window_private",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("XDG_DATA_HOME", tmp.path().join("data"))
        .env("FERRET_CLEANUP_TEST", tmp.path())
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
#[ignore]
fn cleanup_window_private() {
    let Some(base) = std::env::var_os("FERRET_CLEANUP_TEST").map(PathBuf::from) else {
        return;
    };
    let root = base.join("home");
    let big = vec![5u8; 200_000];
    write(&root.join("a/report.pdf"), &big);
    write(&root.join("b/report (1).pdf"), &big);
    write(&root.join("b/notes.txt"), b"unique");
    write(&root.join("proj/Cargo.toml"), b"[package]");
    write(&root.join("proj/target/debug/app"), &[1u8; 70_000]);
    fs::create_dir_all(root.join("old/empty")).unwrap();
    let dir = root.clone();
    let cfg = base.join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    let ctx = h.ctx.clone();

    // Duplicates: found, kept by rule, replaced by hard links.
    h.state_mut().handle(&ctx, Command::Cleanup(CleanupTab::Duplicates));
    settle(&mut h);
    h.get_by_label("Find duplicates").click();
    wait(&mut h, |a| a.cleanup.groups.is_some());
    settle(&mut h);
    assert!(h.query_by_label_contains("1 groups").is_some());
    let won = format!("{} can be won back", ferret_core::format::size(200_000));
    assert!(h.query_by_label_contains(&won).is_some(), "{won}");
    h.state_mut().cleanup.rule = RuleChoice::ShortestPath;
    h.state_mut().cleanup.keep_folder.clear();
    settle(&mut h);
    let g = h.state().cleanup.groups.clone().unwrap();
    let kept = &g[0].files[h.state().cleanup.keep[0]].path;
    assert_eq!(kept, &root.join("a/report.pdf"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        h.state_mut().cleanup.resolve = Resolve::HardLink;
        h.state_mut().resolve_duplicates();
        wait(&mut h, |a| a.cleanup.job.is_none());
        let (x, y) = (
            fs::metadata(root.join("a/report.pdf")).unwrap(),
            fs::metadata(root.join("b/report (1).pdf")).unwrap(),
        );
        assert_eq!(x.ino(), y.ino(), "replaced by a hard link");
    }

    // Build files: found and moved to the (private) trash with a size summary.
    h.state_mut().cleanup.home_caches = false;
    h.state_mut().cleanup.tab = CleanupTab::Suggestions;
    h.state_mut().find_suggestions();
    wait(&mut h, |a| a.cleanup.suggestions.is_some());
    let s = h.state().cleanup.suggestions.clone().unwrap();
    assert_eq!(s.len(), 1);
    assert_eq!(s[0].path, root.join("proj/target"));
    assert!(h.state().cleanup.checked.is_empty(), "nothing is chosen beforehand");
    h.state_mut().cleanup.checked.insert(root.join("proj/target"));
    settle(&mut h);
    h.get_by_label_contains(&format!("Move {} to the trash", ferret_core::format::size(70_000)))
        .click();
    wait(&mut h, |a| {
        a.cleanup.job.is_none() && !root.join("proj/target").exists()
    });

    // Empty folders.
    h.state_mut().cleanup.tab = CleanupTab::Leftovers;
    h.state_mut().find_leftovers();
    wait(&mut h, |a| a.cleanup.leftovers.is_some());
    assert_eq!(
        h.state().cleanup.leftovers.as_ref().unwrap().empty_dirs,
        [root.join("old")]
    );

    // Trash: the target folder is there and comes back.
    if ferret_core::cleanup::TRASH_MANAGEMENT {
        h.state_mut().handle(&ctx, Command::Cleanup(CleanupTab::Trash));
        wait(
            &mut h,
            |a| matches!(&a.cleanup.trash, Some(Ok(items)) if !items.is_empty()),
        );
        settle(&mut h);
        h.get_all_by_label("Restore").next().unwrap().click();
        wait(&mut h, |_| root.join("proj/target/debug/app").is_file());
    }

    // Delete -> trash everywhere, with the size in the summary.
    h.state_mut().tab_mut().selected.insert(root.join("b/notes.txt"));
    h.state_mut().handle(&ctx, Command::Trash);
    wait(&mut h, |_| !root.join("b/notes.txt").exists());
}

#[test]
fn reminder_is_opt_in() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    let cfg = tmp.path().join("cfg");
    let h = Harness::builder()
        .with_size(egui::vec2(900.0, 600.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    assert_eq!(h.state().settings.cleanup_reminder_days, 0, "off unless turned on");
}

/// `SHOT_OUT=/dir cargo test --test cleanup -- --ignored cleanup_screens` (finds only, removes nothing).
#[test]
#[ignore]
fn cleanup_screens() {
    let out = PathBuf::from(std::env::var("SHOT_OUT").unwrap_or_else(|_| "/tmp".into()));
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("home");
    let big = vec![5u8; 2_000_000];
    write(&root.join("Downloads/holiday.mp4"), &big);
    write(&root.join("Videos/holiday.mp4"), &big);
    write(&root.join("Backup/2024/holiday.mp4"), &big);
    write(&root.join("Documents/report.pdf"), &[3u8; 300_000]);
    write(&root.join("Desktop/report final.pdf"), &[3u8; 300_000]);
    let dir = root.clone();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Cleanup(CleanupTab::Duplicates));
    h.state_mut().find_duplicates();
    wait(&mut h, |a| a.cleanup.groups.is_some());
    settle(&mut h);
    h.render().unwrap().save(out.join("cleanup-dupes.png")).unwrap();
}
