//! Every dialog fits in the window, also in a small one and with large texts.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use ferret_app::app::App;
use ferret_app::commands::Command;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..25 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
}

fn dialogs(dir: &std::path::Path) -> Vec<(&'static str, Command)> {
    use ferret_app::cleanup_ui::CleanupTab;
    vec![
        ("settings", Command::Settings),
        ("palette", Command::CommandPalette),
        ("undo", Command::UndoHistory),
        ("about", Command::About),
        ("cheat sheet", Command::CheatSheet),
        ("guide", Command::Guide),
        ("details", Command::Details),
        ("attributes", Command::Attributes),
        ("batch rename", Command::BatchRename),
        ("compress", Command::CompressTo),
        ("connect", Command::ConnectServer(None)),
        ("rules", Command::AutomationRules),
        ("duplicates", Command::Cleanup(CleanupTab::Duplicates)),
        ("trash", Command::Cleanup(CleanupTab::Trash)),
        ("compare", Command::CompareFiles),
        ("icon", Command::PlaceIcon(dir.to_path_buf())),
    ]
}

#[test]
fn every_dialog_fits_in_the_window() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("files");
    std::fs::create_dir(&dir).unwrap();
    for i in 0..30 {
        std::fs::write(dir.join(format!("file {i}.txt")), format!("{i}\n")).unwrap();
    }
    let mut wrong = Vec::new();
    for (screen, scale) in [([1280.0, 800.0], 1.0), ([700.0, 460.0], 1.0), ([1000.0, 700.0], 1.5)] {
        for (name, command) in dialogs(&dir) {
            let (dir, config) = (dir.clone(), tmp.path().join("cfg"));
            let mut h = Harness::builder()
                .with_size(egui::Vec2::from(screen))
                .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)));
            h.state_mut().settings.text_size = (scale * 100.0) as _;
            let ctx = h.ctx.clone();
            h.state_mut().apply_appearance(&ctx);
            settle(&mut h);
            let layers = |h: &Harness<'_, App>| h.ctx.memory(|m| m.areas().visible_layer_ids());
            let before = layers(&h);
            let app = h.state_mut();
            let two = app.tab().entries.iter().take(2).map(|e| e.path.clone()).collect();
            app.tab_mut().selected = two;
            let ctx = h.ctx.clone();
            h.state_mut().handle(&ctx, command);
            settle(&mut h);
            let new: Vec<_> = layers(&h).into_iter().filter(|l| !before.contains(l)).collect();
            if new.is_empty() {
                wrong.push(format!("{name}: it does not open"));
            }
            let window = h.ctx.content_rect().expand(0.5);
            for layer in new {
                let Some(area) = h.ctx.memory(|m| m.area_rect(layer.id)) else {
                    continue;
                };
                if !window.contains_rect(area) {
                    wrong.push(format!("{name} at {screen:?} x{scale}: {area:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// With few results as with many, and back to the same when the search is deleted.
#[test]
fn a_search_does_not_change_the_size_of_its_dialog() {
    let tmp = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for screen in [[1280.0, 900.0], [700.0, 460.0]] {
        for (name, command) in [
            ("palette", Command::CommandPalette),
            ("cheat sheet", Command::CheatSheet),
            ("icon", Command::PlaceIcon(tmp.path().to_path_buf())),
            ("guide", Command::Guide),
            ("settings", Command::Settings),
        ] {
            let (dir, config) = (tmp.path().to_path_buf(), tmp.path().join("cfg"));
            let mut h = Harness::builder()
                .with_size(egui::Vec2::from(screen))
                .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)));
            settle(&mut h);
            let layers = |h: &Harness<'_, App>| h.ctx.memory(|m| m.areas().visible_layer_ids());
            let before = layers(&h);
            let ctx = h.ctx.clone();
            h.state_mut().handle(&ctx, command);
            settle(&mut h);
            let layer = layers(&h).into_iter().find(|l| !before.contains(l)).unwrap();
            let size = |h: &Harness<'_, App>| h.ctx.memory(|m| m.area_rect(layer.id)).unwrap();
            let first = size(&h);
            let field = h
                .get_all_by_role(egui::accesskit::Role::TextInput)
                .find(|f| first.contains_rect(f.rect()));
            field.expect("where to write").focus();
            settle(&mut h);
            for (key, text) in [(None, "a"), (None, "zzqq"), (Some(egui::Key::Backspace), "")] {
                match key {
                    Some(key) => (0..5).for_each(|_| h.key_press(key)),
                    None => h.event(egui::Event::Text(text.into())),
                }
                settle(&mut h);
                let now = size(&h);
                if (now.height() - first.height()).abs() > 0.5 {
                    wrong.push(format!("{name} at {screen:?} with {text:?}: {first:?} {now:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Long names and deep folders are cut, and do not make the window wider than the screen.
#[test]
fn long_paths_do_not_make_the_clean_up_wider() {
    use ferret_app::cleanup_ui::CleanupTab;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("files");
    let deep = dir.join("a folder with a very long name that goes on and on ".repeat(3).trim());
    std::fs::create_dir_all(deep.join("target/debug")).unwrap();
    std::fs::create_dir_all(deep.join("node_modules/kiwi")).unwrap();
    std::fs::create_dir_all(deep.join("empty")).unwrap();
    std::fs::write(deep.join("Cargo.toml"), "[package]").unwrap();
    std::fs::write(deep.join("package.json"), "{}").unwrap();
    std::fs::write(deep.join("node_modules/kiwi/index.js"), "x").unwrap();
    std::fs::write(deep.join("target/debug/kiwi"), "x").unwrap();
    for i in 0..3 {
        std::fs::write(deep.join(format!("copy {i}.bin")), vec![7; 200_000]).unwrap();
    }
    let config = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(700.0, 460.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)));
    settle(&mut h);
    let ctx = h.ctx.clone();
    for (tab, button, seen) in [
        (CleanupTab::Duplicates, "Find duplicates", "copy 1.bin"),
        (CleanupTab::Suggestions, "Find", "to the trash"),
        (CleanupTab::Leftovers, "Find empty folders and broken links", "empty"),
    ] {
        h.state_mut().handle(&ctx, Command::Cleanup(tab));
        settle(&mut h);
        h.get_by_label(button).click();
        let begun = std::time::Instant::now();
        while h.query_all_by_label_contains(seen).next().is_none() {
            assert!(begun.elapsed().as_secs() < 20, "nothing found with {button}");
            settle(&mut h);
        }
        settle(&mut h);
        let area = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::unique("ferret-cleanup")))
            .unwrap();
        assert!(
            h.ctx.content_rect().expand(0.5).contains_rect(area),
            "{tab:?}: {area:?}"
        );
    }
}
