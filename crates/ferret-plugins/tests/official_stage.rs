//! Previews one file per format with the real official plugins, through the plugin host
//! and in the sandbox where there is one. Run by `scripts/test-official-plugins.sh`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use ferret_plugins::{GridQuery, Options, Plugin, PreviewBlock, Response, sandbox};

fn folder(var: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).expect("run scripts/test-official-plugins.sh"))
}

fn plugin(id: &str) -> Plugin {
    let mut plugin = Plugin::load(&folder("FERRET_OFFICIAL_STAGE").join(id)).unwrap();
    plugin.policy.sandbox = sandbox::available();
    // Enabled, and nobody has been asked yet: as in Ferret.
    plugin.policy.exec = plugin.manifest.permissions.contains(&ferret_plugins::Permission::Exec);
    plugin
}

const LONG: Duration = Duration::from_secs(15);

fn preview(id: &str, path: &Path) -> Response {
    let answer = plugin(id).render_preview(path, true, LONG);
    answer.unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The first rows of its large tables, which are asked for apart.
fn rows(id: &str, path: &Path, shown: &Response) -> String {
    let mut out = String::new();
    for block in &shown.blocks {
        if let PreviewBlock::Datagrid { id: grid, .. } = block {
            let query = GridQuery {
                grid: grid.clone(),
                first: 0,
                count: 50,
                sort: None,
                filter: None,
            };
            let data = plugin(id).query_data(path, &Options::new(), &query, LONG, &mut |_| true);
            out.push_str(&format!("{:?}", data.unwrap_or_else(|e| panic!("{id}: {e}")).rows));
        }
    }
    out
}

#[test]
#[ignore = "needs the official plugins: scripts/test-official-plugins.sh"]
fn every_official_plugin_answers() {
    let fixtures = folder("FERRET_OFFICIAL_FIXTURES");
    for (id, file, text) in [
        ("official-csv", "t.csv", "kiwi"),
        ("official-epub", "book.epub", "Dune"),
        ("official-sqlite", "t.sqlite", "kiwi"),
        ("official-notebook", "n.ipynb", "Hello"),
        ("official-package", "app.jar", "Demo"),
        ("official-torrent", "a.torrent", "file.txt"),
        ("official-parquet", "t.parquet", "bool_col"),
        ("official-cert", "cert.pem", "ferret-test"),
        ("official-markdown", "notes.md", "nested"),
        ("official-html", "page.html", "Welcome"),
        ("official-code", "main.rs", "main"),
        ("official-bills", "bill.xsig", "Total"),
    ] {
        let path = fixtures.join(file);
        let shown = preview(id, &path);
        let blocks = format!("{:?} {}", shown.blocks, rows(id, &path, &shown));
        assert!(blocks.contains(text), "{id}: {blocks}");
    }
    for (id, file, frames) in [
        ("official-font", "font.woff2", 1),
        ("official-comic", "c.cbr", 2),
        ("official-raw", "shot.dng", 1),
        ("official-psd", "a.psd", 1),
        ("official-docs", "sample.docx", 2),
    ] {
        let resp = preview(id, &fixtures.join(file));
        // Some have a drawing under it too, as the histogram of a photo.
        assert!(resp.frames.len() >= frames, "{id}: {}", resp.frames.len());
        for frame in resp.frames {
            std::fs::remove_file(frame.path).unwrap();
        }
    }
    for (id, file) in [("official-cad", "sample.dxf"), ("official-office", "sample.pptx")] {
        let resp = preview(id, &fixtures.join(file));
        assert!(!resp.frames.is_empty(), "{id}");
        for frame in resp.frames {
            std::fs::remove_file(frame.path).unwrap();
        }
    }
    // A sheet is a table up to 0.7 and a drawn page from 0.8 on.
    let sheet = preview("official-office", &fixtures.join("sample.xlsx"));
    let shown = format!("{:?} {:?}", sheet.text, sheet.blocks);
    assert!(shown.contains("iwi"), "{shown}");
    for frame in sheet.frames {
        std::fs::remove_file(frame.path).unwrap();
    }
    // The solid itself, to be turned by hand.
    let path = preview("official-model", &fixtures.join("cube.obj"))
        .scene
        .expect("a 3D model");
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"FERRET3D") && bytes.len() > 16);
    std::fs::remove_file(path).unwrap();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let blocks = format!("{:?}", preview("official-git", &repo).blocks);
    assert!(blocks.contains("Branch"), "{blocks}");
}

/// Every manifest loads here, and the older one beside it says the same version: Ferret
/// compares it with the catalog. Each plugin has its own.
#[test]
#[ignore = "needs the official plugins: scripts/test-official-plugins.sh"]
fn manifests_agree() {
    let mut plugins = 0;
    for dir in std::fs::read_dir(folder("FERRET_OFFICIAL_STAGE")).unwrap() {
        let dir = dir.unwrap().path();
        let manifest = Plugin::load(&dir).unwrap().manifest;
        let version = format!("version = \"{}\"", manifest.version);
        let older = std::fs::read_to_string(dir.join("plugin.toml")).unwrap();
        assert!(older.contains(&version), "{} {version}", manifest.id);
        plugins += 1;
    }
    // 32 up to 0.7; later releases bring more.
    assert!(plugins >= 32, "{plugins}");
}
