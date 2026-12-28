//! Plugin API 4 in the app: forms, tables of a million rows and listeners.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use ferret_app::App;
use ferret_app::plugin_v3::Pending;
use ferret_plugins::Plugin;

/// The value of a row n is known without keeping a million of them.
const SCRIPT: &str = r#"
import json, os, sys, time
ROWS = 1000000
PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
def view(q):
    word = (q.get("filter") or {}).get("text")
    if word == "slow":
        time.sleep(0.4)
    total = 1000 if word == "slow" else 0 if word == "nothing" else ROWS
    if word == "bad" and not os.path.exists("fixed"):
        return None, 0
    back = (q.get("sort") or {}).get("descending")
    # No more than 150 at a time, as one with a limit of size would do.
    at = range(q["first"], min(total, q["first"] + min(q["count"], 150)))
    return [[(total - 1 - n if back else n), "name, %d" % n, None] + ["c%d" % c for c in range(30)] for n in at], total
for line in sys.stdin:
    req = json.loads(line)
    p = req["params"]
    out = {}
    if p.get("path", "").endswith(".pics") or p.get("action") == "pictures":
        import base64, tempfile
        folder = os.path.join(tempfile.gettempdir(), "ferret-plugin-frames")
        os.makedirs(folder, exist_ok=True)
        frames = []
        for n in range(2):
            path = os.path.join(folder, "inline-%d-%d.png" % (os.getpid(), n))
            with open(path, "wb") as f:
                f.write(base64.b64decode(PNG))
            frames.append({"path": path, "width": 1, "height": 1})
        frames.insert(1, {"path": "/etc/hostname", "width": 1, "height": 1})
        blocks = [{"type": "heading", "level": 2, "text": "Before"}, {"type": "picture", "frame": 2, "text": "A plot"},
                  {"type": "heading", "level": 2, "text": "After"}, {"type": "picture", "frame": 1, "text": "Not there"}]
        out = {"frames": frames, "blocks": blocks}
        print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "result": out}), flush=True)
        continue
    with open("asked.log", "a") as log:
        log.write(json.dumps([req["method"], p.get("query"), p.get("form"), p.get("paths")]) + "\n")
    if req["method"] == "preview/render":
        columns = [{"title": "Id", "number": True}, {"title": "Name"}, {"title": "Empty"}] + [{"title": "C%d" % c} for c in range(30)]
        out["blocks"] = [{"type": "datagrid", "id": "t", "columns": columns, "rows": ROWS, "sort": True, "filter": True}]
    elif req["method"] == "data/query":
        rows, total = view(p["query"])
        if rows is None:
            print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "error": {"code": 1, "message": "bad filter"}}), flush=True)
            continue
        out["data"] = {"rows": rows, "total": total}
    elif req["method"] == "action/run":
        out["message"] = "done"
        if p["action"] == "code":
            on = os.path.exists("listening")
            out = {"text": "The code"} if on else {"text": "It has to be on", "actions": ["listener:receive", "listener:other"]}
        if p["action"] == "table":
            out["blocks"] = [{"type": "datagrid", "id": "w", "columns": [{"title": "A"}, {"title": "B"}], "rows": 5}]
    elif req["method"] == "listener/start":
        say = lambda method, **q: print(json.dumps({"jsonrpc": "2.0", "method": method, "params": q}), flush=True)
        open("listening", "w").close()
        say("listener/status", text="Visible as Ferret")
        if os.path.exists("cards"):
            folder = p["folder"]
            say("listener/ports", tcp=[53317], udp=[53317], blocked=False)
            say("listener/event", id="c0", title="Tablet", text="half.mov", progress=0.5)
            open(os.path.join(folder, "got.jpg"), "w").close()
            say("listener/event", id="c1", title="Phone of Ana", text="1 file saved", saved=os.path.join(folder, "got.jpg"))
            say("listener/event", id="c2", title="Bad", text="outside", saved=os.path.join(folder, "..", "x"))
        for n in range(7 if os.path.exists("many") else 0 if os.path.exists("cards") else 1):
            say("listener/event", id=str(n), title="Phone of Ana", text="wants to send photo-%d.jpg" % n, ask=True)
        for line in sys.stdin:
            m = json.loads(line)
            with open("answers.log", "a") as log:
                log.write(json.dumps([m["method"], m["params"]]) + "\n")
            if m["method"] == "listener/stop":
                break
    print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "result": out}), flush=True)
"#;

const MANIFEST: &str = r#"
[[previewers]]
extensions = ["big", "pics"]

[[actions]]
id = "code"
title = "Code"

[[actions]]
id = "pictures"
title = "Pictures"

[[actions]]
id = "protect"
title = "Protect"
titles = { es = "Proteger" }
batch = true

[[actions.fields]]
id = "password"
type = "password"
label = "Password"

[[actions.fields]]
id = "copies"
type = "number"
label = "Copies"
whole = true
min = 1
max = 9
value = 2

[[actions.fields]]
id = "size"
type = "select"
label = "Size"
options = [{ id = "a4", label = "A4" }, { id = "a5", label = "A5" }]

[[actions.fields]]
id = "color"
type = "checkbox"
label = "In color"

[[actions.fields]]
id = "pages"
type = "page_range"
label = "Pages"
help = "The first page is 1."
required = false

[[actions]]
id = "table"
title = "Table"
reads = true

[[listeners]]
id = "receive"
title = "Receive files"
description = "Other devices can send you files."
icon = "download"
"#;

fn setup(id: &str) -> (tempfile::TempDir, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("rows.big"), "x").unwrap();
    fs::write(root.join("other.txt"), "x").unwrap();
    fs::write(root.join("plot.pics"), "x").unwrap();
    let dir = tmp.path().join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    let head = format!(
        "id = \"{id}\"\nname = \"Rows\"\nversion = \"1\"\ncommand = [\"python3\", \"main.py\"]\nsession = true\n"
    );
    fs::write(dir.join("plugin.api4.toml"), format!("api = 4\n{head}{MANIFEST}")).unwrap();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    let app = h.state_mut();
    app.plugins.clear();
    app.plugins.push(Plugin::load(&dir).unwrap());
    app.settings.enabled_plugins.push(id.to_owned());
    app.settings.preview_width = 640;
    h.run_steps(5);
    (tmp, h)
}

/// Goes on until this is so.
fn until(h: &mut Harness<'_, App>, what: &str, mut so: impl FnMut(&Harness<'_, App>) -> bool) {
    let begun = Instant::now();
    while !so(h) {
        assert!(begun.elapsed() < Duration::from_secs(20), "never: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(3));
    }
    h.run_steps(3);
}

fn log(dir: &Path, name: &str) -> Vec<serde_json::Value> {
    let text = fs::read_to_string(dir.join(name)).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn has(h: &Harness<'_, App>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// With FERRET_SHOTS, keeps how it looks. One at a time (`--test-threads=1`): the library of
/// Vulkan can crash when several tests draw at once.
fn shot(h: &mut Harness<'_, App>, name: &str) {
    if let Some(dir) = std::env::var_os("FERRET_SHOTS") {
        h.render()
            .unwrap()
            .save(Path::new(&dir).join(format!("{name}.png")))
            .unwrap();
    }
}

fn grid(h: &Harness<'_, App>) -> egui::Rect {
    h.get_by_label_contains("Table of").rect()
}

fn click(h: &mut Harness<'_, App>, pos: egui::Pos2, modifiers: Modifiers) {
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event_modifiers(
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            },
            modifiers,
        );
        h.step();
    }
}

fn copied(h: &mut Harness<'_, App>) -> String {
    h.event(egui::Event::Copy);
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(20) {
        h.step();
        let commands = &h.output().platform_output.commands;
        if let Some(text) = commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        }) {
            return text;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    panic!("nothing was copied")
}

fn quiet(h: &Harness<'_, App>) -> bool {
    let grids = &h.state().preview.graph.grids;
    !grids.is_empty() && grids.values().all(|g| g.is_quiet())
}

#[test]
fn a_form_is_checked_before_the_action_runs() {
    let (tmp, mut h) = setup("forms");
    let dir = tmp.path().join("forms");
    let files = ["rows.big", "other.txt"]
        .map(|f| tmp.path().join("files").join(f))
        .to_vec();
    h.state_mut().start_plugin(Pending::new("forms", "protect", files));
    h.run_steps(5);
    shot(&mut h, "form");
    assert!(has(&h, "The same for each of the 2 selected") && has(&h, "The first page is 1."));
    h.state_mut().plugin_form.as_mut().unwrap().typed[1] = "10".into();
    h.state_mut().plugin_form.as_mut().unwrap().typed[4] = "3-1".into();
    h.get_by_label("Accept").click();
    h.run_steps(5);
    shot(&mut h, "form-errors");
    assert!(has(&h, "Fill this in") && has(&h, "The most is 9") && has(&h, "Write pages like"));
    assert!(log(&dir, "asked.log").iter().all(|l| l[0] != "action/run"));
    // Screen readers get it with its field.
    let wrong: Vec<String> = h
        .root()
        .children_recursive()
        .filter(|n| n.accesskit_node().data().invalid().is_some())
        .filter_map(|n| n.accesskit_node().description())
        .collect();
    assert_eq!(wrong.len(), 3, "{wrong:?}");
    // The first one that is wrong has the keyboard.
    h.event(egui::Event::Text("s3 ".into()));
    h.run_steps(2);
    let form = h.state_mut().plugin_form.as_mut().unwrap();
    assert_eq!(form.typed[0], "s3 ");
    form.typed[1] = "3".into();
    form.typed[4] = "1-2, 4-".into();
    h.run_steps(2);
    h.get_by_label("In color").click();
    h.run_steps(2);
    h.get_by_label("Accept").click();
    until(&mut h, "both files done", |h| {
        h.state().batch.is_none() && h.state().plugin_form.is_none()
    });
    let runs: Vec<_> = log(&dir, "asked.log")
        .into_iter()
        .filter(|l| l[0] == "action/run")
        .collect();
    assert_eq!(runs.len(), 2);
    let form =
        serde_json::json!({"password": "s3 ", "copies": 3, "size": "a4", "color": true, "pages": [[1, 2], [4, null]]});
    assert_eq!((&runs[0][2], &runs[1][2]), (&form, &form));
}

#[test]
fn a_form_can_be_left() {
    let (tmp, mut h) = setup("leave");
    let file = tmp.path().join("files/other.txt");
    h.state_mut().start_plugin(Pending::new("leave", "protect", vec![file]));
    h.run_steps(3);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().plugin_form.is_none());
    assert!(
        log(&tmp.path().join("leave"), "asked.log")
            .iter()
            .all(|l| l[0] != "action/run")
    );
}

#[test]
fn a_million_rows_are_seen_sorted_filtered_copied_and_saved() {
    let (tmp, mut h) = setup("rows");
    let dir = tmp.path().join("rows");
    h.get_all_by_label("rows.big").next().unwrap().click();
    until(&mut h, "the first rows", quiet);
    shot(&mut h, "grid");
    assert!(has(&h, "1\u{a0}000\u{a0}000 rows"));
    let area = grid(&h);
    let row = |n: f32| area.top() + 11.0 + n * 22.0;

    // Only what is in sight has been asked for.
    let asked = || log(&dir, "asked.log").iter().filter(|l| l[0] == "data/query").count();
    assert!(asked() <= 4, "{}", asked());

    // One cell, and then several, with the keyboard.
    let x = area.left() + 110.0;
    click(&mut h, egui::pos2(x, row(0.0)), Modifiers::NONE);
    assert_eq!(copied(&mut h), "0");
    h.key_press(Key::ArrowRight);
    h.step();
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    h.step();
    assert_eq!(copied(&mut h), "name, 0\nname, 1\n");
    assert!(has(&h, "Row 2, Name: name, 1"));

    // To the end at once, and the last row is there.
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.step();
    until(&mut h, "the last rows", |h| {
        quiet(h) && has(h, "Row 1\u{a0}000\u{a0}000, C29: c29")
    });
    shot(&mut h, "grid-end");
    assert!(asked() <= 8, "{}", asked());

    // Rows that were never in sight are copied too.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Home);
    h.step();
    let shift = Modifiers::SHIFT;
    for _ in 0..40 {
        h.key_press_modifiers(shift, Key::PageDown);
        h.step();
    }
    let text = copied(&mut h);
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.len() > 500, "{}", lines.len());
    assert!(lines.iter().enumerate().all(|(n, l)| *l == n.to_string()));
    until(&mut h, "quiet", quiet);

    // All of them are too many for the clipboard.
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.step();
    h.event(egui::Event::Copy);
    h.run_steps(3);
    assert!(has(&h, "Too many cells to copy"));

    // Sorted: up, down.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Home);
    h.run_steps(2);
    for _ in 0..2 {
        h.get_by_label("Sort by Id").click();
        h.run_steps(2);
        until(&mut h, "sorted", quiet);
    }
    shot(&mut h, "grid-sorted");
    click(&mut h, egui::pos2(x, row(0.0)), Modifiers::NONE);
    assert_eq!(copied(&mut h), "999999");

    // Filtered.
    h.get_by_label("Filter rows").focus();
    h.step();
    h.event(egui::Event::Text("slow".into()));
    h.run_steps(2);
    until(&mut h, "filtered", |h| quiet(h) && has(h, "1\u{a0}000 rows"));
    h.get_by_label("Export as CSV").click();
    let saved = tmp.path().join("cfg/rows.csv");
    until(&mut h, "saved", |h| h.state().grid_exports.is_empty() && saved.exists());
    let text = fs::read_to_string(&saved).unwrap();
    assert!(text.starts_with("Id,Name,Empty,C0,"));
    assert!(text.lines().nth(1).unwrap().starts_with("999,\"name, 0\",,c0,"));
    assert_eq!(text.lines().count(), 1001);

    // Another one does not write over it.
    h.get_by_label("Export as CSV").click();
    let second = tmp.path().join("cfg/rows (2).csv");
    until(&mut h, "saved again", |h| {
        h.state().grid_exports.is_empty() && second.exists()
    });
}

#[test]
fn a_filter_that_fails_can_be_tried_again() {
    let (tmp, mut h) = setup("fails");
    h.get_all_by_label("rows.big").next().unwrap().click();
    until(&mut h, "the first rows", quiet);
    h.get_by_label("Filter rows").focus();
    h.step();
    h.event(egui::Event::Text("bad".into()));
    until(&mut h, "the error", |h| has(h, "bad filter"));
    shot(&mut h, "grid-error");
    fs::write(tmp.path().join("fails/fixed"), "").unwrap();
    h.get_by_label("Try again").click();
    h.run_steps(2);
    until(&mut h, "rows again", quiet);
    assert!(!has(&h, "bad filter"));
    h.get_by_label("Filter rows").focus();
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("nothing".into()));
    until(&mut h, "no rows", |h| quiet(h) && has(h, "Table of 0 rows"));
}

#[test]
fn a_picture_is_in_its_place_among_the_blocks() {
    let (tmp, mut h) = setup("pictures");
    h.get_all_by_label("plot.pics").next().unwrap().click();
    until(&mut h, "the picture", |h| has(h, "A plot"));
    let top = |label: &str| h.get_all_by_label(label).last().unwrap().rect().top();
    assert!(top("Before") < top("A plot") && top("A plot") < top("After"));
    // The one that was refused leaves its text, and the other ones are shown as always.
    assert!(top("After") < top("Not there"));
    assert!(h.state().preview_texture().is_some());

    let file = tmp.path().join("files/rows.big");
    h.state_mut()
        .start_plugin(Pending::new("pictures", "pictures", vec![file]));
    until(&mut h, "the window", |h| !h.state().plugin_windows.is_empty());
    let window = h.state().plugin_windows.last().unwrap();
    assert_eq!((window.pictures.len(), window.arrived.len()), (1, 0));
    assert_eq!(h.get_all_by_label("A plot").count(), 2);
}

#[test]
fn a_table_in_the_window_of_an_action() {
    let (tmp, mut h) = setup("window");
    let file = tmp.path().join("files/rows.big");
    h.state_mut().start_plugin(Pending::new("window", "table", vec![file]));
    until(&mut h, "the window", |h| {
        let window = h.state().plugin_windows.last();
        window.is_some_and(|w| w.graph.grids.values().any(|g| g.is_quiet()))
    });
    shot(&mut h, "grid-window");
    let area = grid(&h);
    click(
        &mut h,
        egui::pos2(area.left() + 110.0, area.top() + 33.0),
        Modifiers::NONE,
    );
    assert_eq!(copied(&mut h), "1");
}

#[test]
fn a_listener_is_seen_asks_and_is_stopped_with_a_click() {
    let (tmp, mut h) = setup("listen");
    let dir = tmp.path().join("listen");
    fs::write(dir.join("many"), "").unwrap();
    h.run_steps(5);
    assert!(
        !h.state().listeners.is_running("listen", "receive"),
        "off until it is wanted"
    );
    h.state_mut().start_listener("listen", "receive");
    until(&mut h, "the question", |h| has(h, "photo-4.jpg"));
    // The rest were refused by themselves.
    until(&mut h, "the rest refused", |_| log(&dir, "answers.log").len() == 2);
    assert!(!has(&h, "photo-5.jpg"));
    shot(&mut h, "listener");
    let answers = |n: usize| log(&dir, "answers.log").get(n).cloned();
    // Not with a click that was for something else.
    std::thread::sleep(Duration::from_millis(750));
    h.run_steps(2);
    // The keyboard accepts nothing by itself.
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(log(&dir, "answers.log").len(), 2);
    h.get_all_by_label("Accept").next().unwrap().click();
    until(&mut h, "accepted", |_| answers(2).is_some());
    assert_eq!(answers(2).unwrap()[1], serde_json::json!({"id": "0", "accepted": true}));
    h.get_all_by_label("Decline").next().unwrap().click();
    until(&mut h, "declined", |_| answers(3).is_some());
    assert_eq!(
        answers(3).unwrap()[1],
        serde_json::json!({"id": "1", "accepted": false})
    );
    h.get_by_label("Stop Receive files").click();
    h.run_steps(2);
    assert!(!h.state().listeners.is_running("listen", "receive"));
    until(&mut h, "it was told", |_| answers(7).is_some());
    assert_eq!(answers(7).unwrap()[0], "listener/stop");
    assert!(!has(&h, "Stop Receive files") && !has(&h, "photo-"));
}

#[test]
fn an_answer_can_start_the_listener_it_needs() {
    let (tmp, mut h) = setup("code");
    fs::write(tmp.path().join("code/cards"), "").unwrap();
    let paths = vec![tmp.path().join("files/other.txt")];
    h.state_mut().start_plugin(Pending::new("code", "code", paths));
    until(&mut h, "the answer", |h| has(h, "It has to be on"));
    assert_eq!(
        h.query_all_by_label_contains("Turn On").count(),
        1,
        "only the ones it has"
    );
    h.get_by_label("Turn On “Receive files”").click();
    until(&mut h, "the same again", |h| has(h, "The code"));
    assert!(h.state().listeners.is_running("code", "receive") && !has(&h, "It has to be on"));
}

/// What a person sees with the real plugin, from its folder (`FERRET_NEARBY`).
#[test]
#[ignore = "needs the official plugin"]
fn the_real_nearby_plugin() {
    let (tmp, mut h) = setup("real");
    let dir = std::path::PathBuf::from(std::env::var_os("FERRET_NEARBY").unwrap());
    let mut plugin = Plugin::load(&dir).unwrap();
    plugin.language = "es".into();
    let data = tmp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    plugin.data = Some(data);
    plugin.policy.granted.extend(plugin.manifest.permissions.clone());
    let id = plugin.manifest.id.clone();
    let app = h.state_mut();
    app.plugins = vec![plugin];
    app.settings.enabled_plugins.push(id.clone());
    let all = vec!["write".into(), "network".into()];
    app.settings.plugin_grants.insert(id.clone(), all);
    let call = Pending::new(&id, "qr", vec![tmp.path().join("files/other.txt")]);
    app.start_plugin(call);
    until(&mut h, "what it needs", |h| has(h, "tiene que estar recibiendo"));
    shot(&mut h, "nearby-off");
    h.get_by_label_contains("Turn On").click();
    until(&mut h, "the code", |h| has(h, "http://"));
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(5) {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    shot(&mut h, "nearby-code");
    // Over the window of the code too.
    if has(&h, "Let Them In") {
        h.get_by_label("Not Now").click();
        until(&mut h, "it goes", |h| !has(h, "Let Them In"));
        assert!(has(&h, "http://"), "the code goes on");
    }
}

#[test]
fn what_comes_is_seen_with_its_progress_and_can_be_shown() {
    let (tmp, mut h) = setup("cards");
    let dir = tmp.path().join("cards");
    fs::write(dir.join("cards"), "").unwrap();
    let file = dir.join("plugin.api4.toml");
    let manifest = fs::read_to_string(&file).unwrap();
    let manifest = manifest.replace("session = true\n", "session = true\npermissions = [\"write\"]\n");
    fs::write(
        &file,
        manifest.replace("icon = \"download\"\n", "icon = \"download\"\nsaves = true\n"),
    )
    .unwrap();
    let mut plugin = Plugin::load(&dir).unwrap();
    plugin.policy.granted.insert(ferret_plugins::Permission::Write);
    let app = h.state_mut();
    app.plugins = vec![plugin];
    app.settings.plugin_grants.insert("cards".into(), vec!["write".into()]);
    h.state_mut().start_listener("cards", "receive");
    until(&mut h, "what was saved", |h| has(h, "1 file saved"));
    assert!(has(&h, "half.mov"));
    assert!(!has(&h, "outside"), "only what is in the downloads");
    shot(&mut h, "listener-cards");
    h.get_by_label("Cancel").click();
    until(&mut h, "it was told", |_| !log(&dir, "answers.log").is_empty());
    let told = &log(&dir, "answers.log")[0];
    assert_eq!(told[1], serde_json::json!({"id": "c0", "accepted": false}));
    assert!(!has(&h, "half.mov"));
    h.get_by_label("Show in Folder").click();
    until(&mut h, "the folder", |h| !has(h, "1 file saved"));
    assert!(has(&h, "got.jpg"));
}

#[test]
fn a_listener_stops_with_its_plugin_and_starts_when_it_was_chosen() {
    let (tmp, mut h) = setup("chosen");
    let answers = tmp.path().join("chosen");
    h.state_mut().settings.plugin_listeners.push("chosen/receive".into());
    h.state_mut().settings.plugin_listeners.push("unknown/receive".into());
    h.state_mut().start_chosen_listeners();
    assert!(h.state().listeners.is_running("chosen", "receive"));
    until(&mut h, "it runs", |h| has(h, "photo-0.jpg"));
    h.state_mut().settings_open = true;
    h.state_mut().settings_page = ferret_app::app::SettingsPage::Plugins;
    h.run_steps(4);
    shot(&mut h, "listener-settings");
    assert!(has(&h, "Start with Ferret") && has(&h, "Visible as Ferret"));
    h.state_mut().settings_open = false;
    h.state_mut().settings.enabled_plugins.clear();
    h.run_steps(2);
    assert!(!h.state().listeners.is_running("chosen", "receive"));
    until(&mut h, "it was told", |_| {
        log(&answers, "answers.log").iter().any(|a| a[0] == "listener/stop")
    });
}

#[test]
fn a_listener_waits_for_its_permission_and_runs_in_one_window() {
    let (tmp, mut h) = setup("allowed");
    h.state_mut().plugins[0].manifest.permissions = vec![ferret_plugins::Permission::Write];
    // Another window has it.
    let locks = tmp.path().join("cfg/listeners");
    fs::create_dir_all(&locks).unwrap();
    let other = fs::File::create(locks.join("allowed.receive.lock")).unwrap();
    other.lock().unwrap();
    h.state_mut().settings.plugin_listeners.push("allowed/receive".into());
    h.state_mut().start_chosen_listeners();
    h.state_mut().start_listener("allowed", "receive");
    h.run_steps(3);
    assert!(!h.state().listeners.is_running("allowed", "receive"));
    h.get_by_label("Allow").click();
    h.run_steps(3);
    assert!(has(&h, "already running in another window"));
    assert!(!h.state().listeners.is_running("allowed", "receive"));
    drop(other);
    h.state_mut().start_listener("allowed", "receive");
    until(&mut h, "the question", |h| has(h, "photo-0.jpg"));
    // It is told before Ferret closes.
    h.state_mut().listeners.end();
    let told = log(&tmp.path().join("allowed"), "answers.log");
    let told: Vec<&str> = told.iter().filter_map(|a| a[0].as_str()).collect();
    assert_eq!(told, ["listener/answer", "listener/stop"]);
}

#[test]
#[ignore = "measures time"]
fn how_long_a_frame_takes_while_scrolling() {
    let (_tmp, mut h) = setup("speed");
    h.get_all_by_label("rows.big").next().unwrap().click();
    until(&mut h, "the first rows", quiet);
    let time = |h: &mut Harness<'_, App>, scroll: f32| {
        let mut times = Vec::new();
        for _ in 0..200 {
            if scroll != 0.0 {
                let delta = egui::vec2(0.0, -scroll);
                h.event(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                });
            }
            let begun = Instant::now();
            h.step();
            times.push(begun.elapsed());
        }
        times.sort();
        (times[100], times[195])
    };
    let area = grid(&h);
    h.hover_at(area.center());
    h.step();
    let still = time(&mut h, 0.0);
    let moving = time(&mut h, 900.0);
    println!("median and slowest 2.5 %: still {still:?}, scrolling {moving:?}");
}
