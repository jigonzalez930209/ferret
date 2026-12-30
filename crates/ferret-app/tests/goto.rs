//! Go Anywhere, with keys.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use ferret_app::App;

fn at(app: &App) -> Option<PathBuf> {
    app.tab().location.dir().map(Path::to_path_buf)
}

fn until(h: &mut Harness<'_, App>, what: &str, right: impl Fn(&App) -> bool) {
    let since = Instant::now();
    while !right(h.state()) {
        assert!(since.elapsed() < Duration::from_secs(10), "{what}");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn part_of_a_name_goes_there() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    for d in ["Música/Vinilos", "work/Facturas", "seen/Facturas viejas"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    fs::write(root.join("work/Facturas/Enero.pdf"), "x").unwrap();
    let (cfg, start) = (tmp.path().join("cfg"), root.clone());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 700.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg)));
    h.state_mut().set_indexed(&root, true);
    until(&mut h, "names read", |app| !app.indexing_now());
    h.state_mut().history.visited(&root.join("seen/Facturas viejas"), 1);
    h.state_mut().history.visited(&root.join("gone"), 1);

    let ask = |h: &mut Harness<'_, App>, text: &str| {
        h.key_press_modifiers(Modifiers::COMMAND, Key::G);
        h.step();
        assert!(h.state().goto.open);
        h.state_mut().goto.query = text.into();
        h.step();
        until(h, "an answer", |app| !app.goto.waits());
    };
    // Without anything written, what was visited; and not what is gone.
    ask(&mut h, "");
    let shown = h.state().goto.paths().first().map(|p| p.to_path_buf());
    assert_eq!(shown, Some(root.join("seen/Facturas viejas")));
    assert!(!h.state().goto.paths().contains(&&*root.join("gone")));
    h.key_press(Key::Escape);
    h.step();
    assert!(!h.state().goto.open);

    ask(&mut h, "fact");
    let both = [root.join("seen/Facturas viejas"), root.join("work/Facturas")];
    assert_eq!(h.state().goto.paths(), both, "the visited one first");
    if let Some(folder) = std::env::var_os("FERRET_SHOTS") {
        h.step();
        let file = Path::new(&folder).join("goto.png");
        h.render().unwrap().save(file).unwrap();
    }
    h.key_press(Key::ArrowDown);
    h.step();
    h.key_press(Key::Enter);
    h.step();
    assert_eq!(at(h.state()), Some(both[1].clone()));

    ask(&mut h, "musica");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.step();
    until(&mut h, "a new tab", |app| at(app) == Some(root.join("Música")));
    // A file is shown in its folder, and a mistake does not matter.
    ask(&mut h, "eneor");
    h.key_press(Key::Enter);
    h.step();
    let file = root.join("work/Facturas/Enero.pdf");
    until(&mut h, "selected", |app| app.tab().selected.contains(&file));
}
