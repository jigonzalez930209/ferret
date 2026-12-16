//! Batch rename from the selection, with undo and redo.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use ferret_app::App;
use ferret_app::commands::Command;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..30 {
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
fn rename_selection_then_undo_and_redo() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    for n in ["alpha.txt", "beta.txt", "gamma.md"] {
        fs::write(root.join(n), n).unwrap();
    }
    let mut h = make_app(root.clone(), tmp.path().join("config/ferret-rs"));
    settle(&mut h);
    let ctx = h.ctx.clone();

    h.state_mut().handle(&ctx, Command::SelectAll);
    h.state_mut().handle(&ctx, Command::Rename);
    assert!(
        h.state().batch_rename.is_some(),
        "F2 with several files opens the batch dialog"
    );
    h.state_mut().batch_rename.as_mut().unwrap().rules.template = "doc_{n:02}.{ext}".into();
    h.state_mut().apply_current_batch();
    settle(&mut h);
    assert!(h.state().batch_rename.is_none());
    for n in ["doc_01.txt", "doc_02.txt", "doc_03.md"] {
        assert!(root.join(n).exists(), "{n} exists");
    }
    assert!(!root.join("alpha.txt").exists());

    h.state_mut().handle(&ctx, Command::Undo);
    assert!(root.join("alpha.txt").exists() && root.join("gamma.md").exists());
    assert!(!root.join("doc_01.txt").exists());

    h.state_mut().handle(&ctx, Command::Redo);
    assert!(root.join("doc_01.txt").exists());
}
