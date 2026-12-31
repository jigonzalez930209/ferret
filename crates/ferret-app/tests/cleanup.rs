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
    // Side by side, in the window: choosing there is choosing in the list.
    h.get_by_label("Compare copies").click();
    wait(&mut h, |a| {
        let compare = a.cleanup.compare.as_ref();
        compare.is_some_and(|c| c.copies.iter().all(Option::is_some))
    });
    settle(&mut h);
    assert!(h.query_by_label_contains("The content is identical").is_some());
    let before = h.state().cleanup.keep[0];
    h.get_all_by_label("Keep this copy").nth(1 - before).unwrap().click();
    settle(&mut h);
    assert_eq!(h.state().cleanup.keep[0], 1 - before);
    h.state_mut().cleanup.keep[0] = before;
    h.get_by_label("Hide comparison").click();
    settle(&mut h);
    assert!(h.state().cleanup.compare.is_none());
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
    if ferret_core::trash::CAN_LIST {
        h.state_mut().handle(&ctx, Command::Cleanup(CleanupTab::Trash));
        wait(
            &mut h,
            |a| matches!(&a.cleanup.trash, Some(Ok(items)) if !items.is_empty()),
        );
        settle(&mut h);
        // By date: only a whole one, and what was deleted before it.
        h.get_by_label("Before a date").click();
        for (date, offered) in [
            ("2999-0", "0 items"),
            ("2999-01-01", "1 item"),
            ("2000-01-01", "0 items"),
        ] {
            h.state_mut().cleanup.trash_date = date.into();
            settle(&mut h);
            let button = format!("Delete {offered} for good");
            assert!(h.query_by_label(&button).is_some(), "{date}: {button}");
        }
        h.get_all_by_label("Restore").next().unwrap().click();
        wait(&mut h, |_| root.join("proj/target/debug/app").is_file());
        // The list comes back without it, instead of loading for ever.
        wait(
            &mut h,
            |a| matches!(&a.cleanup.trash, Some(Ok(items)) if items.is_empty()),
        );
    }

    // Delete -> trash everywhere, with the size in the summary.
    h.state_mut().tab_mut().selected.insert(root.join("b/notes.txt"));
    h.state_mut().handle(&ctx, Command::Trash);
    wait(&mut h, |_| !root.join("b/notes.txt").exists());
}

/// Only looks: nothing is removed.
#[test]
fn a_comparison_at_the_end_of_the_list_is_brought_into_view() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("home");
    for n in 1..=8u8 {
        for folder in ["a", "b"] {
            write(&root.join(format!("{folder}/{n}.bin")), &vec![n; 2000 * usize::from(n)]);
        }
    }
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Cleanup(CleanupTab::Duplicates));
    h.state_mut().find_duplicates();
    wait(&mut h, |a| a.cleanup.groups.is_some());
    settle(&mut h);
    // The third one starts inside the window, with no room left for its columns.
    h.get_all_by_label("Compare copies").nth(2).unwrap().click();
    settle(&mut h);
    settle(&mut h);
    let title = h.get_by_label_contains("The content is identical").rect();
    let columns: Vec<_> = h
        .get_all_by_label("Keep this copy")
        .map(|n| n.rect())
        .filter(|r| r.top() > title.bottom() && r.width() > 60.0)
        .collect();
    assert!(columns.len() >= 2);
    for rect in &columns[..2] {
        // Under the picture, not over the title, and inside the window (16 + 560 high).
        assert!(rect.top() > title.bottom() + 130.0, "{rect:?} {title:?}");
        assert!(rect.bottom() < 576.0, "{rect:?}");
    }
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
    write(
        &root.join("Notes/ideas.md"),
        "# Ideas\n\n- one\n- two\n".repeat(80).as_bytes(),
    );
    write(
        &root.join("Backup/ideas.md"),
        "# Ideas\n\n- one\n- two\n".repeat(80).as_bytes(),
    );
    h.state_mut().find_duplicates();
    wait(&mut h, |a| a.cleanup.groups.is_some());
    settle(&mut h);
    h.get_all_by_label("Compare copies").last().unwrap().click();
    settle(&mut h);
    settle(&mut h);
    h.render().unwrap().save(out.join("cleanup-compare.png")).unwrap();
}
