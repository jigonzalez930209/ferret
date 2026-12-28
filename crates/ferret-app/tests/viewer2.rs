//! What is measured, read and compared on pictures and documents.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crisol::egui::{self, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::compare_ui::{Other, Way};
use ferret_plugins::Plugin;

/// A document of its first letters: a title, a paragraph and a table; and the texts of a
/// picture, as a previewer and as an action.
const SCRIPT: &str = r#"
import json, sys
call = json.loads(sys.stdin.readline())
params = call["params"]
overlay = {"scale": {"width": 80, "unit": "mm"}, "boxes": [
    {"area": [0.1, 0.1, 0.2, 0.1], "text": "Hello"},
    {"area": [0.4, 0.1, 0.2, 0.1], "text": "world"},
    {"area": [0.1, 0.5, 0.3, 0.1], "text": "Total 12"},
    {"area": [0.9, 0.9, 0.5, 0.5], "text": "outside"}]}
if call["method"] == "action/run" and params["action"] == "keep":
    open(params["paths"][0] + ".txt", "w").write("kept")
    out = {"message": "Kept", "refresh": True}
elif call["method"] == "action/run":
    out = {"overlay": overlay, "actions": ["keep"]}
else:
    words = open(params["path"], "rb").read()[1:].decode().split()
    out = {"blocks": [
        {"type": "heading", "level": 1, "text": "Prices"},
        {"type": "paragraph", "spans": [{"text": "It costs " + words[0] + " in the shop"}]},
        {"type": "table", "title": None, "headers": ["Fruit", "Price"],
         "rows": [["Apple", words[1]], ["Pear", "2"]] + [["Kiwi", w] for w in words[2:]]}]}
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": out}))
"#;

fn steps(h: &mut Harness<'_, App>, n: usize) {
    for _ in 0..n {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn wait(h: &mut Harness<'_, App>, what: &str, ready: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !ready(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        steps(h, 1);
    }
    steps(h, 4);
}

struct Case {
    _tmp: tempfile::TempDir,
    files: PathBuf,
    h: Harness<'static, App>,
}

fn open(write: impl Fn(&Path)) -> Case {
    let tmp = tempfile::tempdir().unwrap();
    let (files, dir) = (tmp.path().join("files"), tmp.path().join("reader"));
    fs::create_dir_all(&files).unwrap();
    fs::create_dir_all(&dir).unwrap();
    write(&files);
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        "api = 2\nid = \"reader\"\nname = \"Reader\"\nversion = \"1.0.0\"\ndescription = \"x\"\n\
         command = [\"python3\", \"main.py\"]\nrequires = [\"blocks\", \"actions\", \"overlay\"]\npermissions = [\"write\"]\n\
         [[previewers]]\nextensions = [\"doc9\"]\n\
         [[actions]]\nid = \"read\"\ntitle = \"Read the Text\"\nwhen = \"file\"\nextensions = [\"png\"]\n\
         [[actions]]\nid = \"keep\"\ntitle = \"Keep It\"\nwhen = \"result\"\n",
    )
    .unwrap();
    let plugin = Plugin::load(&dir).unwrap();
    let (at, config) = (files.clone(), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(vec2(1300.0, 850.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(at), Some(config)));
    let app = h.state_mut();
    // Not those installed on this computer.
    app.plugins.clear();
    app.settings.enabled_plugins = vec!["reader".into()];
    app.plugins.push(plugin);
    app.settings.show_preview = true;
    steps(&mut h, 30);
    Case { _tmp: tmp, files, h }
}

impl Case {
    fn select(&mut self, names: &[&str]) {
        let paths: Vec<PathBuf> = names.iter().map(|n| self.files.join(n)).collect();
        let tab = self.h.state_mut().tab_mut();
        tab.selected.clear();
        tab.selected.extend(paths);
        steps(&mut self.h, 3);
    }

    fn run(&mut self, command: Command) {
        let ctx = self.h.ctx.clone();
        self.h.state_mut().handle(&ctx, command);
        steps(&mut self.h, 3);
    }

    fn mouse(&mut self, pressed: bool, pos: Pos2) {
        self.h.event(egui::Event::PointerMoved(pos));
        self.h.event(egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        steps(&mut self.h, 2);
    }

    fn click(&mut self, pos: Pos2) {
        self.mouse(true, pos);
        self.mouse(false, pos);
        // Not half of a double click.
        std::thread::sleep(Duration::from_millis(350));
        steps(&mut self.h, 2);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.mouse(true, from);
        for i in 1..=4 {
            self.h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 4.0)));
            steps(&mut self.h, 1);
        }
        self.mouse(false, to);
    }

    fn shot(&mut self, name: &str) {
        if let Some(out) = std::env::var_os("SHOT_OUT") {
            steps(&mut self.h, 6);
            self.h.render().unwrap().save(Path::new(&out).join(name)).unwrap();
        }
    }
}

/// 800 × 400: in the window of 1300 × 850 it is seen in its own size.
fn picture(path: &Path, mark: u32) {
    let img = image::RgbImage::from_fn(800, 400, |x, y| {
        let inside = (300..300 + mark).contains(&x) && (100..200).contains(&y);
        image::Rgb(if inside {
            [240, 60, 40]
        } else {
            [(x / 4) as u8, 90, (y / 2) as u8]
        })
    });
    img.save(path).unwrap();
}

/// A point of the picture, from 0 to 1, on screen.
fn on(x: f32, y: f32) -> Pos2 {
    pos2(650.0, 425.0) + vec2((x - 0.5) * 800.0, (y - 0.5) * 400.0)
}

#[test]
fn a_picture_is_measured_with_its_scale() {
    let mut c = open(|d| picture(&d.join("map.png"), 80));
    c.select(&["map.png"]);
    wait(&mut c.h, "no preview", |a| a.preview.loaded.is_some());
    c.run(Command::TogglePreviewLightbox);
    steps(&mut c.h, 30);
    c.h.key_press(Key::M);
    steps(&mut c.h, 3);
    assert!(c.h.state().lightbox.ruler.on);
    c.click(on(0.25, 0.5));
    c.click(on(0.75, 0.5));
    let points = c.h.state().lightbox.ruler.points.clone();
    assert_eq!(points.len(), 2);
    let long = ferret_app::ruler::sum(&points, false, [800.0, 400.0]).length;
    assert!((long - 400.0).abs() < 3.0, "{long}");
    // The line is 50 mm, so the whole picture is 100.
    c.h.key_press(Key::Enter);
    steps(&mut c.h, 3);
    c.h.get_by_label("Set the scale…").click();
    steps(&mut c.h, 4);
    c.h.event(egui::Event::Text("50 mm".into()));
    steps(&mut c.h, 3);
    c.h.key_press(Key::Enter);
    steps(&mut c.h, 3);
    let scale = c.h.state().lightbox.ruler.scale.clone().expect("no scale");
    assert!((scale.width - 100.0).abs() < 1.0 && scale.unit == "mm", "{scale:?}");
    // Around something, back to the first point.
    for (x, y) in [(0.2, 0.2), (0.7, 0.2), (0.7, 0.7), (0.2, 0.7), (0.2, 0.2)] {
        c.click(on(x, y));
    }
    let ruler = &c.h.state().lightbox.ruler;
    assert!(ruler.closed && ruler.points.len() == 4, "{:?}", ruler.points);
    c.shot("ruler.png");
    // The same without the mouse, and it is told.
    c.h.key_press(Key::Escape);
    steps(&mut c.h, 3);
    c.h.key_press(Key::Space);
    for _ in 0..4 {
        c.h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowRight);
        steps(&mut c.h, 1);
    }
    c.h.key_press(Key::Space);
    steps(&mut c.h, 1);
    c.h.key_press(Key::Enter);
    steps(&mut c.h, 3);
    let points = c.h.state().lightbox.ruler.points.clone();
    assert!(points.len() == 2 && (points[1][0] - 0.7).abs() < 0.001, "{points:?}");
    assert!(c.h.query_by_label("map.png. 20 mm").is_some());
    c.shot("ruler-keys.png");
    // Esc takes away the line, the ruler and then the picture.
    for (points, on, open) in [(0, true, true), (0, false, true), (0, false, false)] {
        c.h.key_press(Key::Escape);
        steps(&mut c.h, 3);
        let a = c.h.state();
        let now = (
            a.lightbox.ruler.points.len(),
            a.lightbox.ruler.on,
            a.preview.lightbox_open,
        );
        assert_eq!(now, (points, on, open));
    }
}

#[test]
fn the_texts_of_a_picture_are_selected() {
    let mut c = open(|d| picture(&d.join("note.png"), 80));
    c.select(&["note.png"]);
    wait(&mut c.h, "no preview", |a| a.preview.loaded.is_some());
    c.run(Command::RunPluginAction {
        plugin: "reader".into(),
        action: "read".into(),
    });
    steps(&mut c.h, 5);
    c.h.get_by_label("Allow").click();
    wait(&mut c.h, "no texts", |a| a.lightbox.texts.has_boxes());
    steps(&mut c.h, 30);
    assert!(c.h.state().preview.lightbox_open);
    // The one that goes out of the picture is not there.
    assert_eq!(c.h.state().lightbox.texts.selected.len(), 3);
    assert_eq!(c.h.state().lightbox.texts.text(), "Hello world\nTotal 12");
    c.drag(on(0.15, 0.15), on(0.5, 0.18));
    assert_eq!(c.h.state().lightbox.texts.selected, [true, true, false]);
    assert_eq!(c.h.state().lightbox.pan, egui::Vec2::ZERO);
    c.shot("texts.png");
    // From one to another with the keys, and it is told.
    let shift = egui::Modifiers::SHIFT;
    for key in [Key::ArrowRight, Key::ArrowRight, Key::ArrowRight, Key::Space] {
        c.h.key_press_modifiers(shift, key);
        steps(&mut c.h, 2);
    }
    assert_eq!(c.h.state().lightbox.texts.selected, [true, true, true]);
    assert!(c.h.query_by_label_contains(", selected").is_some());
    c.h.key_press_modifiers(shift, Key::Space);
    steps(&mut c.h, 2);
    c.h.event(egui::Event::Copy);
    c.h.step();
    let copied =
        c.h.output()
            .platform_output
            .commands
            .iter()
            .any(|k| matches!(k, egui::OutputCommand::CopyText(t) if t == "Hello world"));
    assert!(copied);
    // The plugin has said how wide it is.
    let scale =
        c.h.state()
            .lightbox
            .texts
            .overlay
            .as_ref()
            .unwrap()
            .scale
            .clone()
            .unwrap();
    assert_eq!((scale.width, scale.unit.as_str()), (80.0, "mm"));
    // From anywhere else the hand moves the picture.
    c.drag(on(0.7, 0.8), on(0.8, 0.8));
    assert!(c.h.state().lightbox.pan.x > 40.0);
    // What else the plugin does with them.
    c.h.get_by_label("Keep It").click();
    let kept = c.files.join("note.png.txt");
    steps(&mut c.h, 3);
    // The answer comes in the same moment as the key, which closes the picture all the same.
    let start = Instant::now();
    while !kept.is_file() {
        assert!(start.elapsed() < Duration::from_secs(20), "nothing was kept");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_secs(1));
    c.h.key_press(egui::Key::Escape);
    steps(&mut c.h, 30);
    assert!(!c.h.state().preview.lightbox_open);
}

#[test]
fn two_pictures_have_a_curtain() {
    let mut c = open(|d| {
        picture(&d.join("a.png"), 80);
        picture(&d.join("b.png"), 160);
    });
    c.select(&["a.png", "b.png"]);
    c.run(Command::CompareFiles);
    let pictures = |a: &App| match a.preview_tools.diff.as_ref().and_then(|d| d.other.as_ref()) {
        Some(Other::Pictures(p)) => Some((p.is_ready(), p.way, p.at)),
        _ => None,
    };
    wait(&mut c.h, "not compared", |a| pictures(a).is_some_and(|p| p.0));
    assert!(c.h.query_by_label_contains("% changes").is_some());
    let area = c.h.get_by_label("Two pictures compared").rect();
    c.drag(area.center(), area.center() + vec2(-120.0, 0.0));
    let at = pictures(c.h.state()).unwrap().2;
    assert!((0.2..0.45).contains(&at), "{at}");
    c.shot("curtain.png");
    c.h.get_by_label("Two pictures compared").focus();
    steps(&mut c.h, 3);
    c.h.key_press(Key::ArrowRight);
    steps(&mut c.h, 3);
    let moved = pictures(c.h.state()).unwrap().2;
    assert!((moved - at - 0.05).abs() < 0.001, "{at} {moved}");
    c.h.get_by_label("Differences").click();
    steps(&mut c.h, 4);
    assert_eq!(pictures(c.h.state()).unwrap().1, Way::Changes);
    c.shot("differences.png");
    c.h.get_by_label("Side by side").click();
    steps(&mut c.h, 4);
    c.shot("beside.png");
}

#[test]
fn two_documents_go_side_by_side() {
    let mut c = open(|d| {
        fs::write(d.join("a.doc9"), "\0ten 1").unwrap();
        fs::write(d.join("b.doc9"), "\0twelve 3 9").unwrap();
        fs::write(d.join("c.doc9"), "ten 1").unwrap();
        fs::write(d.join("d.doc9"), "ten 1\n").unwrap();
    });
    let ready = |a: &App| match a.preview_tools.diff.as_ref().and_then(|d| d.other.as_ref()) {
        Some(Other::Documents(d)) => d.is_ready(),
        _ => false,
    };
    // They are not text: what the plugin reads in them.
    c.select(&["a.doc9", "b.doc9"]);
    c.run(Command::CompareFiles);
    wait(&mut c.h, "not compared", ready);
    for text in ["+3", "-2", "Kiwi"] {
        assert!(c.h.query_by_label(text).is_some(), "{text}");
    }
    c.shot("documents.png");
    // Those that are text go by lines, and as documents when it is asked.
    c.select(&["c.doc9", "d.doc9"]);
    c.run(Command::CompareFiles);
    assert!(c.h.state().preview_tools.diff.as_ref().unwrap().other.is_none());
}

/// The official plugin in the app, to look at it: `OCR_PLUGIN` is its folder, `PICTURE` what
/// it reads and `SHOT_OUT` where the pictures go.
#[test]
#[ignore = "needs the official plugin"]
fn the_official_plugin_marks_a_picture() {
    let var = |name: &str| PathBuf::from(std::env::var_os(name).unwrap());
    let from = var("PICTURE");
    let name = from.file_name().unwrap().to_str().unwrap().to_owned();
    let mut c = open(|d| {
        fs::copy(&from, d.join(&name)).unwrap();
    });
    let app = c.h.state_mut();
    app.plugins = vec![Plugin::load(&var("OCR_PLUGIN")).unwrap()];
    app.settings.enabled_plugins = vec!["official-ocr".into()];
    c.select(&[&name]);
    wait(&mut c.h, "no preview", |a| a.preview.loaded.is_some());
    c.shot("ocr-pane.png");
    c.run(Command::RunPluginAction {
        plugin: "official-ocr".into(),
        action: "show".into(),
    });
    // To read it needs no permission to write.
    c.h.get_by_label("Don't allow").click();
    wait(&mut c.h, "no texts", |a| a.lightbox.texts.has_boxes());
    steps(&mut c.h, 30);
    c.shot("ocr-texts.png");
    println!("{}", c.h.state().lightbox.texts.text());
}
