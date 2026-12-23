//! A plugin that takes long, offers things to choose from and proposes changes.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::plugin_v3::Pending;
use ferret_plugins::Plugin;

const SCRIPT: &str = r#"
import json, os, sys, time
p = json.loads(sys.stdin.readline())["params"]
out = {}
if p["action"] == "list":
    out["blocks"] = [{"type": "heading", "level": 2, "text": "Devices"}, {"type": "choices", "items": [
        {"id": "a1", "title": "Phone of Ana", "detail": "192.168.1.20", "action": "send"},
        {"id": "b2", "title": "Big screen", "action": "send"}]}]
elif p["action"] == "send":
    for i in range(200):
        print(json.dumps({"method": "progress", "params": {"done": 0.4, "text": "To " + p["target"]}}), flush=True)
        time.sleep(0.05)
else:
    d = p["paths"][0]
    out["text"] = ""
    out["changes"] = [{"from": d + "/a.txt", "to": d + "/Letters/a.txt"}, {"from": d + "/b.txt", "to": d + "/bee.txt"}]
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": out}))
"#;

const MANIFEST: &str = r#"
api = 3
id = "p"
name = "Worker"
version = "1"
command = ["python3", "main.py"]
requires = ["progress", "choices", "changes", "data"]
[[actions]]
id = "list"
title = "Send to…"
when = "dir"
[[actions]]
id = "send"
title = "Send"
when = "result"
[[actions]]
id = "order"
title = "Put in order"
when = "dir"
"#;

fn wait(h: &mut Harness<'_, App>, what: &str, done: impl Fn(&Harness<'_, App>) -> bool) {
    for _ in 0..600 {
        h.step();
        if done(h) {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("waiting for {what}");
}

fn shot(h: &mut Harness<'_, App>, name: &str) {
    if let Some(dir) = std::env::var_os("FERRET_SHOTS") {
        h.run_steps(20);
        h.render()
            .unwrap()
            .save(std::path::Path::new(&dir).join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
fn choices_progress_and_proposals() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    for f in ["a.txt", "b.txt"] {
        fs::write(root.join(f), f).unwrap();
    }
    let dir = tmp.path().join("plugin");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(dir.join("plugin.toml"), MANIFEST).unwrap();
    let (start, cfg) = (root.clone(), tmp.path().join("cfg"));
    let mut builder = Harness::builder().with_size(egui::vec2(1300.0, 850.0));
    if std::env::var_os("FERRET_SHOTS").is_some() {
        builder = builder.wgpu();
    }
    let mut h = builder.build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg)));
    let app = h.state_mut();
    app.plugins = vec![Plugin::load(&dir).unwrap()];
    app.settings.enabled_plugins = vec!["p".into()];
    app.settings.plugin_sandbox = false;
    app.apply_plugin_policies();
    let ask = |h: &mut Harness<'_, App>, action: &str| {
        h.state_mut()
            .start_plugin(Pending::new("p", action, vec![root.clone()]));
    };

    let data = h.state().plugins[0].data.clone().unwrap();
    assert!(
        data.starts_with(tmp.path()),
        "not in that of the user: {}",
        data.display()
    );

    ask(&mut h, "list");
    wait(&mut h, "the choices", |h| h.query_by_label("Phone of Ana").is_some());
    h.get_by_label("192.168.1.20");
    shot(&mut h, "choices");
    let buttons: Vec<_> = h.get_all_by_label("Send").collect();
    assert_eq!(buttons.len(), 2);
    buttons[1].click();
    // It tells how far it is, and stops when asked.
    wait(&mut h, "the progress", |h| h.query_by_label("To b2").is_some());
    shot(&mut h, "progress");
    h.get_by_label("Cancel").click();
    wait(&mut h, "the end", |h| h.state().plugin_working.is_empty());
    assert!(h.query_by_label("To b2").is_none() && h.state().plugin_jobs.is_empty());

    // Nothing changes until the user says so, and only what is left marked.
    h.state_mut().plugin_windows.clear();
    ask(&mut h, "order");
    wait(&mut h, "the proposal", |h| {
        h.query_by_label("Apply the changes (2)").is_some()
    });
    shot(&mut h, "changes");
    assert!(root.join("a.txt").is_file());
    h.state_mut().plugin_windows[0].changes[1].1 = false;
    h.run_steps(3);
    h.get_by_label("Apply the changes (1)").click();
    h.run_steps(4);
    assert!(root.join("Letters/a.txt").is_file() && root.join("b.txt").is_file());
    assert!(h.state().plugin_windows.is_empty());
    h.get_by_label("Undo");
    h.state_mut().undo_last();
    wait(&mut h, "the undo", |_| root.join("a.txt").is_file());
}
