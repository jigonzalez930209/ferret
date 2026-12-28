//! Selects one file per format in the real app with the official plugins enabled.
//! Run by `scripts/test-official-plugins.sh`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::preview::Body;

/// Selects `name` and waits for its preview: (plugin, text, number of frames).
fn preview(h: &mut Harness<'_, App>, name: &str) -> (String, String, usize) {
    h.get_all_by_label(name).next().unwrap().click();
    for _ in 0..3000 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
        if let Some(loaded) = &h.state().preview.loaded
            && loaded.props.name == name
        {
            return match &loaded.body {
                Ok(Body::Plugin {
                    name,
                    blocks,
                    frames,
                    scene,
                    ..
                }) => {
                    // A 3D model is one picture, which the hand turns.
                    let pictures = frames.len() + usize::from(scene.is_some());
                    (name.clone(), format!("{blocks:?}"), pictures)
                }
                Ok(Body::Core(_)) => panic!("{name}: no plugin answered"),
                Err(e) => panic!("{name}: {e}"),
            };
        }
    }
    panic!("{name}: no preview");
}

/// The list is read in the background, and a busy computer takes its time.
fn wait_for(h: &mut Harness<'_, App>, label: &str) {
    for _ in 0..3000 {
        h.step();
        if h.query_all_by_label(label).next().is_some() {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{label} is not in the window");
}

#[test]
#[ignore = "needs the official plugins: scripts/test-official-plugins.sh"]
fn ui_previews_every_format() {
    let folder = |var: &str| PathBuf::from(std::env::var_os(var).expect("run scripts/test-official-plugins.sh"));
    let stage = folder("FERRET_OFFICIAL_STAGE");
    let root = stage.with_file_name("ui");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("repo")).unwrap();
    for file in fs::read_dir(folder("FERRET_OFFICIAL_FIXTURES")).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), root.join(file.file_name())).unwrap();
    }
    let git = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(root.join("repo"))
        .status()
        .unwrap();
    assert!(git.success());

    let tmp = tempfile::tempdir().unwrap();
    let cfg = tmp.path().join("cfg");
    let start = root.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg)));
    // The staged plugins and no others, whatever is installed on this computer.
    let (plugins, errors) = ferret_plugins::discover(std::slice::from_ref(&stage));
    assert!(errors.is_empty(), "{errors:?}");
    let app = h.state_mut();
    app.settings.enabled_plugins = plugins.iter().map(|p| p.manifest.id.clone()).collect();
    app.plugins = plugins;
    app.apply_plugin_policies();
    wait_for(&mut h, "t.csv");

    for (file, plugin, text, frames) in [
        ("t.csv", "CSV & Tables", "qty", 0),
        ("book.epub", "EPUB Books", "Dune", 0),
        ("t.sqlite", "SQLite Databases", "fruit", 0),
        ("n.ipynb", "Jupyter Notebooks", "Hello", 0),
        ("app.jar", "Package Metadata", "Demo", 0),
        ("font.woff2", "Font Preview", "Ferret Tiny", 1),
        ("a.torrent", "Torrent Info", "file.txt", 0),
        ("c.cbr", "Comic Books", "", 2),
        ("shot.dng", "Camera RAW", "", 1),
        ("t.parquet", "Parquet, Arrow & Avro", "bool_col", 0),
        ("a.psd", "Layered Images", "2 × 2", 1),
        ("cert.pem", "Certificates", "ferret-test", 0),
        ("notes.md", "Markdown Preview", "https://example.com", 0),
        ("page.html", "HTML Preview", "Welcome", 0),
        ("bill.xsig", "Electronic Invoices", "Total", 0),
        ("other.xml", "Code Syntax Highlighting", "8080", 0),
        ("cube.obj", "3D Models", "Closed surface", 1),
        ("main.rs", "Code Syntax Highlighting", "main", 0),
        ("repo", "Git", "Branch", 0),
    ] {
        let (name, blocks, count) = preview(&mut h, file);
        assert_eq!(name, plugin, "{file}");
        assert!(blocks.contains(text), "{file}: {blocks}");
        assert_eq!(count, frames, "{file}");
        // The names Ferret suggests are the real ones.
        if Path::new(file).extension().is_some() {
            let hint = ferret_core::preview::official_preview_plugin(Path::new(file));
            assert_eq!(hint, Some(plugin), "{file}");
        }
    }
}
