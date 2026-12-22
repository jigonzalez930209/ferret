//! How the previewer uses plugins: which one is called for a file or a folder, search
//! inside what it answers, temporary frames, and the hint when none is enabled.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::preview::Body;
use ferret_core::preview::Preview;
use ferret_plugins::{Permission, Plugin, PreviewBlock};

/// Answers with a long list, and with a picture for `.pic` files.
const SCRIPT: &str = r#"
import json, os, sys, tempfile, struct, zlib
path = json.loads(sys.stdin.readline())["params"]["path"]
out = {"blocks": [{"type": "heading", "level": 1, "text": "Seen " + os.path.basename(path)}]}
for i in range(200):
    out["blocks"].append({"type": "item", "ordered": False, "index": None, "checked": None,
                          "depth": i % 3, "spans": [{"text": "entry %d." % i}]})
if path.endswith(".pic"):
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(b"\0" * 14)) + chunk(b"IEND", b"")
    d = os.path.join(tempfile.gettempdir(), "ferret-plugin-frames")
    os.makedirs(d, exist_ok=True)
    frame = os.path.join(d, "previews-test-%d.png" % os.getpid())
    open(frame, "wb").write(png)
    out["blocks"][0]["text"] = frame
    out["frames"] = [{"path": frame, "width": 2, "height": 2}]
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": out}))
"#;

fn settle(h: &mut Harness<'_, App>) {
    let steps = |h: &mut Harness<'_, App>| {
        for _ in 0..50 {
            h.step();
            std::thread::sleep(Duration::from_millis(8));
        }
    };
    steps(h);
    // Starting Python can take seconds on a busy computer. The app gives it 10.
    let start = std::time::Instant::now();
    while h.state().preview.loading() && start.elapsed() < Duration::from_secs(15) {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
    if start.elapsed() > Duration::from_millis(8) {
        steps(h);
    }
}

fn add_plugin(h: &mut Harness<'_, App>, root: &Path, id: &str, name: &str, extra: &str) {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        format!(
            "api = 2\nid = \"{id}\"\nname = \"{name}\"\nversion = \"1.0.0\"\ndescription = \"x\"\n\
             command = [\"python3\", \"main.py\"]\n{extra}"
        ),
    )
    .unwrap();
    let app = h.state_mut();
    app.plugins.push(Plugin::load(&dir).unwrap());
    app.settings.enabled_plugins.push(id.to_owned());
}

fn setup() -> (tempfile::TempDir, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root: PathBuf = tmp.path().join("files");
    fs::create_dir_all(root.join("project")).unwrap();
    fs::write(root.join("project/inside.txt"), "x").unwrap();
    fs::write(root.join("Dockerfile"), "FROM scratch\n").unwrap();
    fs::write(root.join("a.pic"), "x").unwrap();
    fs::write(root.join("report.pdf"), b"%PDF\0\0\0").unwrap();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    // Whatever is installed on this computer must not answer instead.
    h.state_mut().plugins.clear();
    settle(&mut h);
    (tmp, h)
}

fn select(h: &mut Harness<'_, App>, name: &str) {
    h.get_all_by_label(name).next().unwrap().click();
    settle(h);
}

/// The heading the plugin answered with, when the preview came from one.
fn heading(h: &Harness<'_, App>) -> Option<String> {
    match h.state().preview.loaded.as_ref()?.body.as_ref().ok()? {
        Body::Plugin { blocks, .. } => match blocks.first()? {
            PreviewBlock::Heading { text, .. } => Some(text.clone()),
            _ => None,
        },
        Body::Core(_) => None,
    }
}

#[test]
fn files_without_extension_and_search_inside() {
    let (tmp, mut h) = setup();
    let previewer = "[[previewers]]\nextensions = [\"dockerfile\"]\n";
    add_plugin(&mut h, tmp.path(), "docker", "Docker", previewer);
    select(&mut h, "Dockerfile");
    assert_eq!(heading(&h).as_deref(), Some("Seen Dockerfile"));

    // Going to a match far below brings it into view.
    let shown = |h: &Harness<'_, App>| {
        let rect = h.get_by_label("entry 150.").rect();
        rect.top() > 0.0 && rect.bottom() < 900.0
    };
    assert!(!shown(&h));
    h.state_mut().preview_tools.search = Some("ENTRY 150.".into());
    settle(&mut h);
    assert!(h.query_by_label("1/1").is_some(), "one match counted");
    assert!(shown(&h), "the match is scrolled into view");
    // Every match is counted, also with nothing around it.
    h.state_mut().preview_tools.search = Some("entry".into());
    settle(&mut h);
    assert!(h.query_by_label("1/200").is_some());
}

#[test]
fn folders_and_a_revoked_permission() {
    let (tmp, mut h) = setup();
    let previewer = "permissions = [\"exec\"]\n[[previewers]]\ndirectories = true\n";
    add_plugin(&mut h, tmp.path(), "folders", "Folders", previewer);
    select(&mut h, "project");
    assert_eq!(heading(&h).as_deref(), Some("Seen project"));

    // Without its permission it is not started, and the folder shows its contents.
    h.state_mut().set_plugin_grants("folders", &[]);
    h.state_mut().preview.clear_cache();
    select(&mut h, "Dockerfile");
    select(&mut h, "project");
    assert!(matches!(
        h.state().preview.loaded.as_ref().map(|l| &l.body),
        Some(Ok(Body::Core(Preview::Folder { items: 1, .. })))
    ));
    h.state_mut().set_plugin_grants("folders", &[Permission::Exec]);
    h.state_mut().preview.clear_cache();
    select(&mut h, "Dockerfile");
    select(&mut h, "project");
    assert_eq!(heading(&h).as_deref(), Some("Seen project"));
}

#[test]
fn frames_are_removed_once_read() {
    let (tmp, mut h) = setup();
    let previewer = "[[previewers]]\nextensions = [\"pic\"]\n";
    add_plugin(&mut h, tmp.path(), "pic", "Pic", previewer);
    select(&mut h, "a.pic");
    let frame = heading(&h).expect("the plugin answered");
    match h.state().preview.loaded.as_ref().map(|l| &l.body) {
        Some(Ok(Body::Plugin { frames, .. })) => assert_eq!(frames.len(), 1),
        _ => panic!("no plugin preview"),
    }
    assert!(!Path::new(&frame).exists(), "{frame} was left behind");
}

#[test]
fn hint_to_install_then_to_enable() {
    let (tmp, mut h) = setup();
    select(&mut h, "report.pdf");
    assert!(h.query_by_label_contains("Install PDF Preview").is_some());
    let previewer = "[[previewers]]\nextensions = [\"pdf\"]\n";
    add_plugin(&mut h, tmp.path(), "official-pdf", "PDF Preview", previewer);
    h.state_mut().settings.enabled_plugins.clear();
    settle(&mut h);
    assert!(h.query_by_label_contains("Enable PDF Preview").is_some());
}
