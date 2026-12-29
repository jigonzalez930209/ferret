//! Every view of the plugin API 4 without the mouse: Tab goes to all that can be used, each
//! has a name for a screen reader, and the keys do what a click does.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod named;
use std::collections::BTreeSet;
use std::fs;
use std::time::{Duration, Instant};

use crisol::egui::{self, Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::plugin_v3::Pending;
use ferret_plugins::Plugin;
use named::{nameless, told, with_tab};

const SCRIPT: &str = r#"
import json, os, struct, sys, tempfile
def solid():
    d = os.path.join(tempfile.gettempdir(), "ferret-plugin-frames")
    os.makedirs(d, exist_ok=True)
    file = os.path.join(d, "reach-%d.scene" % os.getpid())
    with open(file, "wb") as f:
        f.write(b"FERRET3D" + struct.pack("<II", 2, 0))
        for x in (0, 9):
            f.write(struct.pack("<9f", x, 0, 0, x + 5, 0, 0, x, 5, 3) + struct.pack("<9b", *[0, 0, 127] * 3))
            f.write(bytes([70, 120, 210] * 3) + struct.pack("<6fI", *[0.0] * 6, 0xFFFFFFFF))
        f.write(b"PARTS-V2\x02mm" + struct.pack("<I", 3))
        for parent, count, name in ((0xFFFFFFFF, 0, b"Machine"), (0, 1, b"Frame"), (0, 1, b"Wheel")):
            f.write(struct.pack("<IIH", parent, count, len(name)) + name)
    return file
for line in sys.stdin:
    req = json.loads(line)
    p = req["params"]
    path = p.get("path", "")
    out = {}
    if req["method"] == "data/query":
        q = p["query"]
        out["data"] = {"rows": [["name %d" % n, n] for n in range(q["first"], min(50, q["first"] + q["count"]))], "total": 50}
    elif req["method"] == "action/run":
        with open("ran.log", "a") as f:
            f.write(json.dumps(p.get("form")) + "\n")
        out["message"] = "done"
        if p["action"] == "read":
            out = {"overlay": {"boxes": [{"area": [0.1, 0.1, 0.2, 0.1], "text": "Hello"}, {"area": [0.4, 0.1, 0.2, 0.1], "text": "world"}]}}
    elif path.endswith(".solid"):
        out["scene"] = solid()
    else:
        with open("options.log", "a") as f:
            f.write(json.dumps(p.get("options")) + "\n")
        out["blocks"] = [{"type": "datagrid", "id": "t", "columns": [{"title": "Name"}, {"title": "Size", "number": True}],
                          "rows": 50, "sort": True, "filter": True}]
    print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "result": out}), flush=True)
"#;

const MANIFEST: &str = r#"api = 4
id = "reach"
name = "Reach"
version = "1"
command = ["python3", "main.py"]
session = true
requires = ["scene-v2", "overlay"]

[[previewers]]
extensions = ["rows", "solid"]

[[previewers.controls]]
id = "by"
type = "choice"
label = "Group by"
options = [{ id = "day", label = "Day" }, { id = "week", label = "Week" }]

[[previewers.controls]]
id = "all"
type = "toggle"
label = "Show hidden"

[[previewers.controls]]
id = "kinds"
type = "chips"
label = "Kinds"
options = [{ id = "a", label = "Red" }, { id = "b", label = "Blue" }]

[[previewers.controls]]
id = "find"
type = "text"
label = "Only with"

[[actions]]
id = "read"
title = "Read the Text"
when = "file"
extensions = ["png"]

[[actions]]
id = "protect"
title = "Protect"

[[actions.fields]]
id = "password"
type = "password"
label = "Password"

[[actions.fields]]
id = "copies"
type = "number"
label = "Copies"
value = 2

[[actions.fields]]
id = "size"
type = "select"
label = "Paper"
options = [{ id = "a4", label = "A4" }, { id = "a5", label = "A5" }]

[[actions.fields]]
id = "color"
type = "checkbox"
label = "In color"

[[actions.fields]]
id = "pages"
type = "page_range"
label = "Pages"
required = false
"#;

fn steps(h: &mut Harness<'_, App>, n: usize) {
    for _ in 0..n {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn until(h: &mut Harness<'_, App>, what: &str, so: impl Fn(&App) -> bool) {
    let begun = Instant::now();
    while !so(h.state()) {
        assert!(begun.elapsed() < Duration::from_secs(20), "never: {what}");
        steps(h, 1);
    }
    steps(h, 5);
}

/// All of these are gone through with Tab, and nothing on the screen lacks a name.
fn reached(h: &mut Harness<'_, App>, screen: &str, wanted: &[&str]) {
    let mut found = BTreeSet::new();
    nameless(h, screen, &mut found);
    assert!(found.is_empty(), "{found:#?}");
    let names = with_tab(h);
    for each in wanted {
        assert!(
            names.iter().any(|n| n.contains(each)),
            "{screen}: {each} is not in {names:#?}"
        );
    }
}

/// Goes with Tab until this is what has the keyboard.
fn go_to(h: &mut Harness<'_, App>, name: &str) {
    for _ in 0..400 {
        if told(h).contains(name) {
            return;
        }
        h.key_press(Key::Tab);
        steps(h, 2);
    }
    panic!("{name} is not reached");
}

#[test]
fn everything_of_the_views_of_plugins_is_reached_and_used_with_the_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let (files, dir) = (tmp.path().join("files"), tmp.path().join("reach"));
    fs::create_dir_all(&files).unwrap();
    fs::create_dir_all(&dir).unwrap();
    for n in ["table.rows", "machine.solid"] {
        fs::write(files.join(n), "x").unwrap();
    }
    image::RgbImage::from_pixel(200, 100, image::Rgb([250, 250, 250]))
        .save(files.join("note.png"))
        .unwrap();
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(dir.join("plugin.api4.toml"), MANIFEST).unwrap();
    let (at, cfg) = (files.clone(), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(vec2(1500.0, 950.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(at), Some(cfg)));
    let app = h.state_mut();
    app.plugins.clear();
    app.plugins.push(Plugin::load(&dir).unwrap());
    app.settings.enabled_plugins = vec!["reach".into()];
    app.settings.show_preview = true;
    app.settings.preview_width = 640;
    steps(&mut h, 20);
    let ctx = h.ctx.clone();
    let select = |h: &mut Harness<'_, App>, name: &str| {
        h.state_mut().tab_mut().selected = [files.join(name)].into_iter().collect();
        steps(h, 5);
    };

    // The controls of a preview, and its table.
    select(&mut h, "table.rows");
    until(&mut h, "the table", |a| {
        let grids = &a.preview.graph.grids;
        !grids.is_empty() && grids.values().all(|g| g.is_quiet())
    });
    let controls = ["Group by", "Show hidden", "Red", "Blue", "Only with"];
    reached(&mut h, "controls", &controls);
    reached(&mut h, "table", &["Filter rows", "Table of"]);
    go_to(&mut h, "Show hidden");
    h.key_press(Key::Space);
    steps(&mut h, 30);
    let options = fs::read_to_string(dir.join("options.log")).unwrap();
    assert!(options.lines().last().unwrap().contains(r#""all": true"#), "{options}");
    until(&mut h, "the table again", |a| {
        let grids = &a.preview.graph.grids;
        !a.preview.loading() && !grids.is_empty() && grids.values().all(|g| g.is_quiet())
    });
    go_to(&mut h, "Table of");
    steps(&mut h, 3);
    assert!(told(&h).contains("Row 1, Name: name 0"), "{}", told(&h));
    h.key_press(Key::ArrowDown);
    steps(&mut h, 3);
    assert!(told(&h).contains("Row 2, Name: name 1"), "{}", told(&h));

    // A 3D model, with its parts and its cut.
    select(&mut h, "machine.solid");
    until(&mut h, "the model", |a| {
        a.preview.shown.solid.as_ref().is_some_and(|s| s.is_drawn())
    });
    go_to(&mut h, "Stop turning");
    h.key_press(Key::Space);
    steps(&mut h, 5);
    go_to(&mut h, "Parts");
    h.key_press(Key::Space);
    steps(&mut h, 5);
    go_to(&mut h, "Cut it with a plane");
    h.key_press(Key::Space);
    steps(&mut h, 5);
    let parts = ["Hide Wheel", "Hide Machine", "Cut across X", "Take the other side away"];
    reached(&mut h, "model", &parts);
    go_to(&mut h, "Hide Wheel");
    h.key_press(Key::Space);
    steps(&mut h, 5);
    let view = h.state().preview.shown.solid.as_ref().unwrap().view.clone();
    assert!(view.hidden[2] && view.cut.is_some());

    // The texts over a picture.
    select(&mut h, "note.png");
    let pending = Pending::new("reach", "read", vec![files.join("note.png")]);
    h.state_mut().handle(&ctx, Command::RunPluginOn(Box::new(pending)));
    until(&mut h, "the texts", |a| a.lightbox.texts.has_boxes());
    steps(&mut h, 20);
    let mut found = BTreeSet::new();
    nameless(&h, "texts", &mut found);
    assert!(found.is_empty(), "{found:#?}");
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowRight);
    steps(&mut h, 3);
    assert!(h.query_all_by_label_contains("Hello").next().is_some());
    h.key_press(Key::Escape);
    steps(&mut h, 10);
    h.key_press(Key::Escape);
    steps(&mut h, 10);

    // A form, from the first field to the button.
    let pending = Pending::new("reach", "protect", vec![files.join("note.png")]);
    h.state_mut().handle(&ctx, Command::RunPluginOn(Box::new(pending)));
    steps(&mut h, 5);
    let fields = ["Password", "Copies", "Paper", "In color", "Pages", "Accept", "Cancel"];
    reached(&mut h, "form", &fields);
    go_to(&mut h, "Password");
    h.event(egui::Event::Text("abc".into()));
    steps(&mut h, 2);
    go_to(&mut h, "In color");
    h.key_press(Key::Space);
    steps(&mut h, 2);
    go_to(&mut h, "Accept");
    h.key_press(Key::Space);
    until(&mut h, "the action", |a| a.plugin_form.is_none());
    until(&mut h, "its answer", |_| {
        fs::read_to_string(dir.join("ran.log")).is_ok_and(|t| t.contains("abc"))
    });
    let ran = fs::read_to_string(dir.join("ran.log")).unwrap();
    let form: serde_json::Value = serde_json::from_str(ran.lines().last().unwrap()).unwrap();
    assert_eq!((&form["password"], &form["color"]), (&"abc".into(), &true.into()));
}
