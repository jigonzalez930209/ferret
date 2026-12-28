//! How pictures and documents are shown: centered and whole, pages one under another, and
//! the same at full window. With `FERRET_SHOTS=folder` it also saves pictures.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui::{self, Key, Modifiers, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_plugins::Plugin;

/// Answers with three pages and the text of each.
const PAGES: &str = r#"
import json, os, struct, sys, tempfile, zlib
json.loads(sys.stdin.readline())
chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
d = os.path.join(tempfile.gettempdir(), "ferret-plugin-frames")
os.makedirs(d, exist_ok=True)
frames = []
for i in range(3):
    rows = b"".join(b"\0" + bytes([255 - 40 * i, 250, 240 + 5 * i]) * 300 for _ in range(400))
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 300, 400, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
    f = os.path.join(d, "pictures-test-%d-%d.png" % (os.getpid(), i))
    open(f, "wb").write(png)
    frames.append({"path": f, "width": 300, "height": 400})
text = "first page\nhello\n\x0csecond page\n\x0cthird page with a needle"
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": {"frames": frames, "total_pages": 7, "text": text}}))
"#;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let start = std::time::Instant::now();
    while h.state().preview.loading() && start.elapsed() < Duration::from_secs(15) {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
    h.run_steps(20);
}

fn setup() -> (tempfile::TempDir, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root: PathBuf = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    let save = |name: &str, w: u32, h: u32, alpha: u8| {
        let draw = |x: u32, y: u32| image::Rgba([(x * 255 / w) as u8, (y * 255 / h) as u8, 140, alpha]);
        image::RgbaImage::from_fn(w, h, draw).save(root.join(name)).unwrap();
    };
    save("icon.png", 32, 32, 255);
    save("tall.png", 300, 2400, 255);
    save("wide.png", 2400, 300, 255);
    save("glass.png", 200, 160, 90);
    fs::write(root.join("one.pages"), "x").unwrap();
    fs::write(root.join("two.pages"), "x").unwrap();
    let plugin = tmp.path().join("paged");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(plugin.join("main.py"), PAGES).unwrap();
    let manifest = "api = 2\nid = \"paged\"\nname = \"Paged\"\nversion = \"1.0.0\"\ndescription = \"x\"\n\
        command = [\"python3\", \"main.py\"]\n[[previewers]]\nextensions = [\"pages\"]\n";
    fs::write(plugin.join("plugin.toml"), manifest).unwrap();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    let app = h.state_mut();
    app.plugins = vec![Plugin::load(&plugin).unwrap()];
    app.settings.enabled_plugins = vec!["paged".into()];
    app.settings.preview_width = 420;
    settle(&mut h);
    (tmp, h)
}

fn select(h: &mut Harness<'_, App>, name: &str) {
    h.get_all_by_label(name).next().unwrap().click();
    settle(h);
}

fn shot(h: &mut Harness<'_, App>, name: &str) {
    if let Some(out) = std::env::var_os("FERRET_SHOTS") {
        h.render()
            .unwrap()
            .save(Path::new(&out).join(format!("{name}.png")))
            .unwrap();
    }
}

fn place(h: &Harness<'_, App>, label: &str) -> Rect {
    h.get_by_label(label).rect()
}

#[test]
fn pictures_have_the_whole_panel() {
    let (_tmp, mut h) = setup();
    let mut last: Option<Rect> = None;
    for name in ["icon.png", "tall.png", "wide.png", "glass.png"] {
        select(&mut h, name);
        shot(&mut h, &format!("picture-{name}"));
        // Whatever its shape, its place is the same: it is painted in the middle of it.
        let rect = place(&h, "Picture");
        assert!(rect.width() > 250.0 && rect.height() > 300.0, "{name}: {rect:?}");
        assert!(
            last.is_none_or(|l| (l.center() - rect.center()).length() < 1.0),
            "{name}"
        );
        last = Some(rect);
    }
    // Two fingers or Ctrl and the wheel make it larger, up to a limit.
    let at = last.unwrap().center();
    h.hover_at(at);
    h.run_steps(2);
    h.event(egui::Event::Zoom(1.5));
    h.run_steps(3);
    assert!((h.state().preview.shown.zoom - 1.5).abs() < 0.05);
    h.event(egui::Event::Zoom(1000.0));
    h.run_steps(3);
    assert_eq!(h.state().preview.shown.zoom, 8.0);
}

#[test]
fn a_document_is_read_page_after_page() {
    let (_tmp, mut h) = setup();
    select(&mut h, "one.pages");
    assert_eq!(h.state().preview.shown.pages(), 3);
    shot(&mut h, "document");
    // One under another, with the same middle.
    let sheet = |h: &Harness<'_, App>, name: &str| h.get_all_by_label(name).last().unwrap().rect();
    let (first, second) = (sheet(&h, "Page 1 of 7"), sheet(&h, "Page 2 of 7"));
    assert!(
        (first.center().x - second.center().x).abs() < 1.0,
        "{first:?} {second:?}"
    );
    assert!(second.top() > first.top() + 100.0, "{first:?} {second:?}");
    h.get_by_label("Next page").click();
    h.run_steps(30);
    assert_eq!(h.state().preview.shown.current, 1);
    // Finding a word takes to its page.
    h.state_mut().preview_tools.search = Some("needle".into());
    h.run_steps(60);
    assert_eq!(h.state().preview.shown.current, 2);
    shot(&mut h, "document-found");

    // At full window, up and down are pages, and right is the next document.
    h.state_mut().preview_tools.search = None;
    h.key_press_modifiers(Modifiers::SHIFT, Key::Space);
    h.run_steps(20);
    assert!(h.state().image_lightbox_active());
    h.key_press(Key::Home);
    h.run_steps(40);
    assert_eq!(h.state().preview.shown.current, 0);
    h.key_press(Key::ArrowDown);
    h.run_steps(40);
    assert_eq!(h.state().preview.shown.current, 1);
    shot(&mut h, "document-full");
    h.key_press(Key::ArrowRight);
    settle(&mut h);
    let path = h.state().preview.path.clone().unwrap();
    assert!(path.ends_with("two.pages"), "{path:?}");
    assert!(h.state().image_lightbox_active(), "it stays open between documents");
    h.key_press(Key::Escape);
    h.run_steps(5);
    assert!(!h.state().preview.lightbox_open);
}

#[test]
fn a_picture_at_full_window_grows_under_the_pointer() {
    let (_tmp, mut h) = setup();
    select(&mut h, "wide.png");
    h.key_press_modifiers(Modifiers::SHIFT, Key::Space);
    settle(&mut h);
    assert!(h.state().image_lightbox_active());
    let middle = h.ctx.content_rect().center();
    h.hover_at(middle + egui::vec2(100.0, 0.0));
    h.run_steps(2);
    // With Ctrl, or two fingers.
    h.event(egui::Event::Zoom(2.0));
    h.run_steps(2);
    let lightbox = &h.state().lightbox;
    assert!((lightbox.zoom - 2.0).abs() < 0.01, "{}", lightbox.zoom);
    assert!((lightbox.pan.x + 100.0).abs() < 1.0, "{:?}", lightbox.pan);
    shot(&mut h, "picture-full-zoom");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    h.run_steps(2);
    let lightbox = &h.state().lightbox;
    assert!(lightbox.zoom == 1.0 && lightbox.pan == egui::Vec2::ZERO);
}
