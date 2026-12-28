//! A 3D model of a plugin: the hand turns it, the wheel zooms, and it has a floor.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::Duration;

use crisol::egui::{self, PointerButton, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_plugins::Plugin;

/// Answers with a pyramid when Ferret can show it.
const SCRIPT: &str = r#"
import json, os, struct, sys, tempfile
params = json.loads(sys.stdin.readline())["params"]
assert "scene" in params["ferret"]["capabilities"]
d = os.path.join(tempfile.gettempdir(), "ferret-plugin-frames")
os.makedirs(d, exist_ok=True)
file = os.path.join(d, "solid-test-%d.scene" % os.getpid())
a, b, c, top = (0, 0, 0), (4, 0, 0), (0, 4, 0), (1, 1, 3)
with open(file, "wb") as f:
    f.write(b"FERRET3D" + struct.pack("<II", 4, 0))
    for t in [(a, c, b), (a, b, top), (b, c, top), (c, a, top)]:
        f.write(struct.pack("<9f", *[float(v) for p in t for v in p]))
        f.write(struct.pack("<9b", *[0, 0, 127] * 3) + bytes([200, 120, 40] * 3))
        f.write(struct.pack("<6fI", *[0.0] * 6, 0xFFFFFFFF))
out = {"scene": file, "blocks": [{"type": "paragraph", "spans": [{"text": file}]}]}
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": out}))
"#;

fn steps(h: &mut Harness<'_, App>, n: usize) {
    for _ in 0..n {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn wait(h: &mut Harness<'_, App>, what: &str, ready: impl Fn(&App) -> bool) {
    let start = std::time::Instant::now();
    while !ready(h.state()) {
        let body = h.state().preview.loaded.as_ref().map(|l| match &l.body {
            Ok(ferret_app::preview::Body::Plugin { blocks, scene, .. }) => {
                format!("{} {blocks:?}", scene.is_some())
            }
            Ok(_) => "Ferret's own".into(),
            Err(e) => e.clone(),
        });
        assert!(start.elapsed() < Duration::from_secs(20), "{what}: {body:?}");
        steps(h, 1);
    }
}

fn drawn(app: &App) -> bool {
    app.preview.shown.solid.as_ref().is_some_and(|s| s.is_drawn())
}

fn open(files: &Path, plugin: Plugin, config: &Path) -> Harness<'static, App> {
    let (files, config) = (files.to_path_buf(), config.to_path_buf());
    let mut h = Harness::builder()
        .with_size(vec2(1300.0, 850.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(files), Some(config)));
    let app = h.state_mut();
    // Not those installed on this computer.
    app.plugins.clear();
    app.settings.enabled_plugins = vec![plugin.manifest.id.clone()];
    app.plugins.push(plugin);
    app.settings.show_preview = true;
    if std::env::var_os("SHOT_ES").is_some() {
        ferret_core::i18n::set(ferret_core::i18n::Language::Spanish);
    }
    steps(&mut h, 40);
    h
}

fn toggle_whole_window(h: &mut Harness<'_, App>) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::TogglePreviewLightbox);
}

fn select(h: &mut Harness<'_, App>, file: &Path) {
    let tab = h.state_mut().tab_mut();
    tab.selected.clear();
    tab.selected.insert(file.to_path_buf());
    steps(h, 3);
}

fn drag(h: &mut Harness<'_, App>, from: Pos2, by: egui::Vec2, button: PointerButton) {
    let press = |pressed, pos| egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(from));
    steps(h, 2);
    h.event(press(true, from));
    steps(h, 1);
    for i in 1..=5 {
        h.event(egui::Event::PointerMoved(from + by * (i as f32 / 5.0)));
        steps(h, 1);
    }
    h.event(press(false, from + by));
    steps(h, 2);
}

#[test]
fn turned_zoomed_and_moved_with_the_mouse() {
    let tmp = tempfile::tempdir().unwrap();
    let (files, dir) = (tmp.path().join("files"), tmp.path().join("solids"));
    fs::create_dir_all(&files).unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(files.join("piece.stl"), "x").unwrap();
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        "api = 2\nid = \"solids\"\nname = \"Solids\"\nversion = \"1.0.0\"\ndescription = \"x\"\n\
         command = [\"python3\", \"main.py\"]\nrequires = [\"previewers\", \"scene\"]\n\
         [[previewers]]\nextensions = [\"stl\"]\n",
    )
    .unwrap();
    let mut h = open(&files, Plugin::load(&dir).unwrap(), &tmp.path().join("cfg"));
    select(&mut h, &files.join("piece.stl"));
    wait(&mut h, "no model", drawn);
    let camera = |h: &Harness<'_, App>| h.state().preview.shown.solid.as_ref().unwrap().camera;
    // It turns by itself until it is taken.
    let first = camera(&h);
    steps(&mut h, 10);
    assert!(camera(&h).yaw != first.yaw);

    let middle = h.get_by_label("3D model").rect().center();
    drag(&mut h, middle, vec2(60.0, 40.0), PointerButton::Primary);
    let turned = camera(&h);
    assert!(turned.pitch > first.pitch + 0.1, "{first:?} {turned:?}");
    steps(&mut h, 10);
    assert_eq!(camera(&h), turned);

    drag(&mut h, middle, vec2(30.0, 0.0), PointerButton::Secondary);
    let moved = camera(&h);
    assert!(moved.pan[0] > 0.02 && moved.yaw == turned.yaw, "{moved:?}");

    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 120.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    steps(&mut h, 30);
    assert!(camera(&h).zoom > 1.2, "{:?}", camera(&h));

    h.get_by_label("Hide the floor").click();
    steps(&mut h, 5);
    assert!(h.state().preview.no_floor);
    h.get_by_label("Back to the first view").click();
    steps(&mut h, 5);
    assert_eq!(camera(&h), ferret_core::scene::Camera::default());

    // And with the keys, when it is reached with Tab.
    let model = |h: &Harness<'_, App>| {
        h.get_by_label("3D model")
            .accesskit_node()
            .description()
            .unwrap_or_default()
    };
    h.get_by_label("3D model").focus();
    steps(&mut h, 3);
    assert!(
        model(&h).contains("4 × 4 × 3") && model(&h).contains("Arrows turn it"),
        "{}",
        model(&h)
    );
    for key in [egui::Key::ArrowRight, egui::Key::ArrowDown, egui::Key::Plus] {
        h.key_press(key);
        steps(&mut h, 2);
    }
    let by_keys = camera(&h);
    assert!(
        by_keys.yaw != first.yaw && by_keys.pitch > first.pitch && by_keys.zoom > 1.2,
        "{by_keys:?}"
    );
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    steps(&mut h, 2);
    assert!(camera(&h).pan[0] > 0.02 && h.get_by_label("3D model").is_focused());
    h.key_press(egui::Key::Home);
    steps(&mut h, 2);
    assert_eq!(camera(&h), ferret_core::scene::Camera::default());

    // In the whole window too, and Esc goes back.
    toggle_whole_window(&mut h);
    steps(&mut h, 10);
    let center = Pos2::new(650.0, 425.0);
    drag(&mut h, center, vec2(-80.0, 0.0), PointerButton::Primary);
    assert!(camera(&h).yaw != first.yaw && h.state().preview.lightbox_open);
    h.key_press(egui::Key::Escape);
    steps(&mut h, 5);
    assert!(!h.state().preview.lightbox_open);
}

/// Two boxes in a group: the second format, with the parts at the end.
const PARTS: &str = r#"
import itertools, json, os, struct, sys, tempfile
params = json.loads(sys.stdin.readline())["params"]
assert "scene-v2" in params["ferret"]["capabilities"]
d = os.path.join(tempfile.gettempdir(), "ferret-plugin-frames")
os.makedirs(d, exist_ok=True)
file = os.path.join(d, "parts-test-%d.scene" % os.getpid())
def box(x, half, color):
    out = b""
    for axis, s in itertools.product(range(3), (-1, 1)):
        def at(u, v):
            p = [0.0] * 3
            p[axis], p[(axis + 1) % 3], p[(axis + 2) % 3] = s * half, u * s * half, v * half
            return (p[0] + x, p[1], p[2])
        c = [at(-1, -1), at(1, -1), at(1, 1), at(-1, 1)]
        n = [0] * 3
        n[axis] = 127 * s
        for t in ((0, 1, 2), (0, 2, 3)):
            out += struct.pack("<9f", *[v for i in t for v in c[i]]) + struct.pack("<9b", *n * 3)
            out += bytes(color * 3) + struct.pack("<6fI", *[0.0] * 6, 0xFFFFFFFF)
    return out
def part(parent, count, name):
    return struct.pack("<IIH", parent, count, len(name.encode())) + name.encode()
with open(file, "wb") as f:
    f.write(b"FERRET3D" + struct.pack("<II", 24, 0))
    f.write(box(0, 10, [70, 120, 210]) + box(30, 5, [220, 120, 50]))
    f.write(b"PARTS-V2\x02mm" + struct.pack("<I", 3))
    f.write(part(0xFFFFFFFF, 0, "Machine") + part(0, 12, "Frame") + part(0, 12, "Wheel"))
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": {"scene": file}}))
"#;

#[test]
fn parts_are_hidden_and_the_model_is_cut() {
    let tmp = tempfile::tempdir().unwrap();
    let (files, dir) = (tmp.path().join("files"), tmp.path().join("solids"));
    fs::create_dir_all(&files).unwrap();
    fs::create_dir_all(&dir).unwrap();
    fs::write(files.join("machine.stl"), "x").unwrap();
    fs::write(dir.join("main.py"), PARTS).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        "api = 2\nid = \"solids\"\nname = \"Solids\"\nversion = \"1.0.0\"\ndescription = \"x\"\n\
         command = [\"python3\", \"main.py\"]\nrequires = [\"previewers\", \"scene-v2\"]\n\
         [[previewers]]\nextensions = [\"stl\"]\n",
    )
    .unwrap();
    let mut h = open(&files, Plugin::load(&dir).unwrap(), &tmp.path().join("cfg"));
    let shot = |h: &mut Harness<'_, App>, name: &str| {
        if let Some(out) = std::env::var_os("SHOT_OUT") {
            steps(h, 30);
            h.render().unwrap().save(Path::new(&out).join(name)).unwrap();
        }
    };
    select(&mut h, &files.join("machine.stl"));
    wait(&mut h, "no model", drawn);
    let view = |h: &Harness<'_, App>| h.state().preview.shown.solid.as_ref().unwrap().view.clone();
    let click = |h: &mut Harness<'_, App>, name: &str| {
        h.get_by_label(name).click();
        steps(h, 5);
    };
    click(&mut h, "Stop turning");
    click(&mut h, "Parts");
    shot(&mut h, "parts.png");
    click(&mut h, "Hide Wheel");
    assert_eq!(view(&h).hidden, [false, false, true]);
    // The group takes all those in it, and its name leaves one alone.
    click(&mut h, "Hide Machine");
    assert_eq!(view(&h).hidden, [true; 3]);
    click(&mut h, "Wheel");
    assert_eq!(view(&h).hidden, [true, true, false]);
    shot(&mut h, "wheel.png");
    click(&mut h, "Show all the parts");
    assert!(!view(&h).hidden.contains(&true));

    click(&mut h, "Cut it with a plane");
    assert_eq!(view(&h).cut.unwrap().axis, 1);
    shot(&mut h, "section.png");
    click(&mut h, "Cut across X");
    click(&mut h, "Take the other side away");
    let cut = view(&h).cut.unwrap();
    assert_eq!((cut.axis, cut.flip), (0, false));
    click(&mut h, "Edges of the triangles");
    assert!(view(&h).wires);
    shot(&mut h, "cut.png");
    // It is the same model in the whole window.
    toggle_whole_window(&mut h);
    steps(&mut h, 5);
    shot(&mut h, "cut-full.png");
    toggle_whole_window(&mut h);
    steps(&mut h, 5);
    click(&mut h, "Cut it with a plane");
    assert!(view(&h).cut.is_none());
}

/// Pictures of the real plugin: `MODEL_PLUGIN` is its folder, `MODELS` some files and
/// `SHOT_OUT` where they go.
#[test]
#[ignore = "needs the official plugin"]
fn screens() {
    let var = |name: &str| std::path::PathBuf::from(std::env::var_os(name).unwrap());
    let (models, out) = (var("MODELS"), var("SHOT_OUT"));
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(
        &models,
        Plugin::load(&var("MODEL_PLUGIN")).unwrap(),
        &tmp.path().join("cfg"),
    );
    for file in fs::read_dir(&models).unwrap() {
        let name = file.unwrap().file_name().into_string().unwrap();
        select(&mut h, &models.join(&name));
        steps(&mut h, 5);
        wait(&mut h, &name, drawn);
        steps(&mut h, 10);
        h.render().unwrap().save(out.join(format!("{name}.png"))).unwrap();
        let middle = h.get_by_label("3D model").rect().center();
        drag(&mut h, middle, vec2(0.0, -110.0), PointerButton::Primary);
        steps(&mut h, 20);
        h.render().unwrap().save(out.join(format!("{name}-below.png"))).unwrap();
        toggle_whole_window(&mut h);
        steps(&mut h, 5);
        drag(
            &mut h,
            Pos2::new(650.0, 425.0),
            vec2(100.0, 200.0),
            PointerButton::Primary,
        );
        steps(&mut h, 40);
        h.render().unwrap().save(out.join(format!("{name}-full.png"))).unwrap();
        if let Some(parts) = h.query_by_label("Parts") {
            parts.click();
            steps(&mut h, 10);
            h.render().unwrap().save(out.join(format!("{name}-parts.png"))).unwrap();
        }
        toggle_whole_window(&mut h);
        steps(&mut h, 5);
    }
}
