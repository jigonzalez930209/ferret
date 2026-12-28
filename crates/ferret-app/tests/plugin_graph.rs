//! A plugin with API 3 in the app: marks, a graph with details and menus, and actions
//! that ask first. The Git plugin itself is tried in `official_git.rs`.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_plugins::Plugin;

const SCRIPT: &str = r#"
import json, os, sys
req = json.loads(sys.stdin.readline())
p = req["params"]
log = os.path.join(os.path.dirname(os.path.abspath(__file__)), "log")
out = {}
if req["method"] == "folder/marks":
    out["marks"] = {"file.txt": {"text": "M", "kind": "warning"}}
elif req["method"] == "graph/detail":
    out["blocks"] = [{"type": "paragraph", "spans": [{"text": "detail of " + p["target"]}]}]
elif p["action"] == "graph":
    done = open(log).read().count("\n") if os.path.exists(log) else 0
    out["blocks"] = [{"type": "graph", "headers": ["Id"], "rows": [
        {"id": "r%d" % i, "text": "row %d after %d" % (i, done), "lane": i % 2, "columns": ["r%d" % i],
         "top": [[0, 0, 0]], "bottom": [[0, 0, 0], [0, 1, 1]],
         "badges": [{"id": "refs/x", "text": "side", "kind": "branch"}] if i == 1 else []}
        for i in range(300)]}]
    out["actions"] = ["again"]
else:
    with open(log, "a") as f:
        f.write(json.dumps([p["action"], p.get("target"), p.get("input")]) + "\n")
    out["message"] = "done"
    out["refresh"] = True
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": out}))
"#;

const MANIFEST: &str = r#"
api = 3
id = "p"
name = "Lines"
version = "1"
command = ["python3", "main.py"]
marks = true
[[actions]]
id = "graph"
title = "Open the Graph"
when = "background"
repository = "inside"
toolbar = true
reads = true
[[actions]]
id = "again"
title = "Again"
when = "result"
[[actions]]
id = "remove"
title = "Remove {name}"
when = "badge"
badges = ["branch"]
confirm = "Really remove {name}?"
[[actions]]
id = "name"
title = "Name {name}…"
when = "row"
input = "New name"
"#;

fn wait(h: &mut Harness<'_, App>, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..600 {
        h.step();
        if done(h.state()) {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("waiting for {what}");
}

fn text(app: &App) -> String {
    app.plugin_windows
        .last()
        .map(|w| format!("{:?}", w.blocks))
        .unwrap_or_default()
}

#[test]
fn a_graph_with_its_details_menus_and_questions() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(root.join("repo/.git")).unwrap();
    fs::write(root.join("repo/file.txt"), "x").unwrap();
    let dir = tmp.path().join("plugin");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(dir.join("plugin.toml"), MANIFEST).unwrap();
    let (start, cfg) = (root.join("repo"), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1300.0, 850.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg)));
    let app = h.state_mut();
    app.plugins = vec![Plugin::load(&dir).unwrap()];
    app.settings.enabled_plugins = vec!["p".into()];
    app.settings.plugin_sandbox = false;
    app.apply_plugin_policies();
    app.marks.expire();
    let theme = crisol::theme::current(&h.ctx);
    let file = root.join("repo/file.txt");
    wait(&mut h, "the marks", |a| a.file_mark(&file, &theme).is_some());

    h.get_by_label("Open the Graph").click();
    wait(&mut h, "the graph", |a| !a.plugin_windows.is_empty());
    h.get_by_label("row 0 after 0").click();
    wait(&mut h, "the detail", |a| a.plugin_windows[0].graph.detail.is_some());
    h.get_by_label("detail of r0");
    h.get_by_label("row 0 after 0").click();
    h.run_steps(3);
    assert!(h.query_by_label("detail of r0").is_none());

    // On a branch: it asks, and "no" is no.
    let log = |dir: &Path| fs::read_to_string(dir.join("log")).unwrap_or_default();
    for (answer, lines) in [("Cancel", 0), ("Accept", 1)] {
        h.get_by_label("side").click_secondary();
        h.run_steps(4);
        assert!(h.query_by_label("Name r1…").is_none());
        h.get_by_label("Remove side").click();
        h.run_steps(4);
        h.get_by_label("Really remove side?");
        h.get_by_label(answer).click();
        h.run_steps(4);
        assert!(h.state().plugin_ask.is_none());
        wait(&mut h, "the answer", |_| log(&dir).lines().count() == lines);
    }
    assert!(log(&dir).contains(r#"["remove", "refs/x", null]"#));
    // The window is brought up to date.
    wait(&mut h, "the graph again", |a| text(a).contains("row 0 after 1"));

    // On a row, with the keyboard: it needs a text.
    h.get_by_label("row 2 after 1").focus();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run_steps(4);
    h.get_by_label("Name r2…").click();
    h.run_steps(4);
    h.get_by_label("Accept").click();
    h.run_steps(4);
    assert!(h.state().plugin_ask.is_some(), "an empty text is not an answer");
    h.state_mut().plugin_ask.as_mut().unwrap().1 = "mine".into();
    h.run_steps(2);
    h.get_by_label("Accept").click();
    wait(&mut h, "the name", |_| log(&dir).contains(r#"["name", "r2", "mine"]"#));

    // The button over it, and the search.
    wait(&mut h, "the graph again", |a| text(a).contains("row 0 after 2"));
    h.get_by_label("Again").click();
    wait(&mut h, "the button", |_| log(&dir).contains("again"));
    h.state_mut().plugin_windows[0].graph.query = "row 25".into();
    h.run_steps(3);
    h.get_by_label("11 found");
}
