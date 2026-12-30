//! The tree of folders of the sidebar, with the mouse and with keys.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crisol::egui::{self, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_core::places::{DriveKind, Volume};

fn at(app: &App) -> Option<PathBuf> {
    app.tab().location.dir().map(Path::to_path_buf)
}

fn until(h: &mut Harness<'_, App>, what: &str, right: impl Fn(&Harness<'_, App>) -> bool) {
    let since = Instant::now();
    while !right(h) {
        assert!(since.elapsed() < Duration::from_secs(10), "{what}");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Whether the sidebar has a line with that name.
fn seen(h: &Harness<'_, App>, name: &str) -> bool {
    h.query_all_by_label(name).any(|n| n.rect().left() < 200.0)
}

#[test]
fn it_opens_to_where_the_tab_is_and_follows_the_disk() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("disk");
    for d in ["alpha/beta/gamma", "alpha/empty", "zeta/inner"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    let (cfg, start) = (tmp.path().join("cfg"), root.join("alpha/beta"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 900.0))
        .with_step_dt(0.02)
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg)));
    let ctx = h.ctx.clone();
    h.state_mut().settings.show_preview = false;
    // Those of this computer come by themselves, and once.
    until(&mut h, "the drives", |h| !h.state().volumes.is_empty());
    h.state_mut().volumes = vec![Volume {
        label: "Test disk".into(),
        mount: root.clone(),
        fs_type: "ext4".into(),
        total: 100,
        free: 50,
        is_removable: false,
        kind: DriveKind::Ssd,
        device: None,
        unmounted: false,
    }];
    h.state_mut().handle(&ctx, Command::ToggleSidebarSection("tree"));
    until(&mut h, "opened to the tab", |h| seen(h, "beta") && seen(h, "zeta"));
    assert!(h.state().tree.is_open(&root.join("alpha")));
    assert!(!seen(&h, "inner"), "the others stay closed");
    if let Some(folder) = std::env::var_os("FERRET_SHOTS") {
        h.step();
        h.render().unwrap().save(Path::new(&folder).join("tree.png")).unwrap();
    }
    // One that comes and one that goes, at once.
    fs::create_dir(root.join("alpha/newcomer")).unwrap();
    fs::remove_dir(root.join("alpha/empty")).unwrap();
    until(&mut h, "what changes", |h| seen(h, "newcomer") && !seen(h, "empty"));

    let click = |h: &mut Harness<'_, App>, name: &str| {
        h.query_all_by_label(name)
            .find(|n| n.rect().left() < 200.0)
            .unwrap()
            .click();
        h.step();
    };
    click(&mut h, "zeta");
    until(&mut h, "a click goes there", |h| {
        at(h.state()) == Some(root.join("zeta"))
    });
    // It was closed, and the click only went there: → opens it, → again enters and ← goes back.
    let press = |h: &mut Harness<'_, App>, key: Key| {
        h.key_press(key);
        h.step();
        h.step();
    };
    h.query_all_by_label("zeta")
        .find(|n| n.rect().left() < 200.0)
        .unwrap()
        .focus();
    // The arrows are of the tree from the second frame with the focus.
    h.step();
    h.step();
    press(&mut h, Key::ArrowRight);
    until(&mut h, "opened with the key", |h| seen(h, "inner"));
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::Enter);
    until(&mut h, "inside", |h| at(h.state()) == Some(root.join("zeta/inner")));
    press(&mut h, Key::ArrowLeft);
    press(&mut h, Key::ArrowLeft);
    until(&mut h, "closed with the key", |h| {
        !seen(h, "inner") || !h.state().tree.is_open(&root.join("zeta"))
    });
}
