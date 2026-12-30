//! Plugin API 5 in the app: columns, small pictures, texts for the search and conversions.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::tab::Location;
use ferret_core::columns::ColumnId;
use ferret_core::entry::{SortDir, SortKey};
use ferret_core::settings::ViewMode;
use ferret_plugins::Plugin;

const SCRIPT: &str = r#"
import base64, json, os, shutil, sys, tempfile
PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
req = json.loads(sys.stdin.readline())
p, m, out = req["params"], req["method"], {}
with open("asked.log", "a") as log:
    log.write(m + "\n")
if m == "files/columns":
    sizes = {n: os.path.getsize(os.path.join(p["path"], n)) for n in p["names"]}
    out["columns"] = {n: {"pages": {"text": "%d pages" % s, "sort": s}} for n, s in sizes.items()}
elif m == "thumbnail/render":
    d = os.path.join(tempfile.gettempdir(), "ferret-plugin-frames")
    os.makedirs(d, exist_ok=True)
    f = os.path.join(d, "app5-%d.png" % os.getpid())
    with open(f, "wb") as o:
        o.write(base64.b64decode(PNG))
    out["frames"] = [{"path": f}]
elif m == "text/extract":
    out["text"] = "Title\nthe hidden walrus of " + os.path.basename(p["path"])
elif m == "convert/run":
    if "bad" in p["path"]:
        out = None
    else:
        open(p["out"], "w").write("made from " + os.path.basename(p["path"]))
elif m == "place/list":
    d = os.path.join("box", p["path"])
    out["items"] = [{"name": n, "folder": os.path.isdir(os.path.join(d, n)), "size": os.path.getsize(os.path.join(d, n))} for n in os.listdir(d)]
elif m == "place/get":
    shutil.copy(os.path.join("box", p["path"]), p["out"])
elif m == "place/put":
    shutil.copy(p["file"], os.path.join("box", p["path"]))
elif m == "place/folder":
    os.mkdir(os.path.join("box", p["path"]))
elif m == "place/rename":
    f = os.path.join("box", p["path"])
    os.rename(f, os.path.join(os.path.dirname(f), p["name"]))
elif m == "place/delete":
    f = os.path.join("box", p["path"])
    os.rmdir(f) if os.path.isdir(f) else os.remove(f)
r = {"result": out} if out is not None else {"error": {"code": 1, "message": "it is broken"}}
print(json.dumps({"jsonrpc": "2.0", "id": 1, **r}))
"#;

const MANIFEST: &str = r#"
api = 5
id = "papers"
name = "Papers"
version = "1"
command = ["python3", "main.py"]
thumbnails = ["doc"]
text = ["doc"]

[[columns]]
id = "pages"
title = "Pages"
extensions = ["doc"]
right = true

[[places]]
id = "box"
title = "The Box"
icon = "box"
writes = true

[[places]]
id = "still"
title = "Still"

[[converters]]
from = ["doc", "png"]
to = ["pdf"]
"#;

/// What the plugins read and fill in is of the whole program: one test at a time.
static ALONE: Mutex<()> = Mutex::new(());

fn setup() -> (MutexGuard<'static, ()>, tempfile::TempDir, Harness<'static, App>) {
    let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("a.doc"), [0; 30]).unwrap();
    fs::write(root.join("b.doc"), [0; 4]).unwrap();
    fs::write(root.join("bad.doc"), [0; 9]).unwrap();
    fs::write(root.join("note.txt"), "x").unwrap();
    image::RgbImage::new(4, 4).save(root.join("pic.png")).unwrap();
    let dir = tmp.path().join("papers");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(dir.join("plugin.api5.toml"), MANIFEST).unwrap();
    fs::create_dir_all(dir.join("box/deep")).unwrap();
    fs::write(dir.join("box/deep/inside.txt"), "from the box").unwrap();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.02)
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    let app = h.state_mut();
    app.plugins.clear();
    app.plugins.push(Plugin::load(&dir).unwrap());
    app.settings.enabled_plugins.push("papers".to_owned());
    app.settings.view = ViewMode::List;
    h.run_steps(5);
    (alone, tmp, h)
}

fn until(h: &mut Harness<'_, App>, what: &str, mut so: impl FnMut(&mut Harness<'_, App>) -> bool) {
    let begun = Instant::now();
    while !so(h) {
        assert!(begun.elapsed() < Duration::from_secs(20), "never: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(3));
    }
    h.run_steps(3);
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    h.run_steps(2);
}

fn shown(h: &Harness<'_, App>) -> Vec<String> {
    let tab = h.state().tab();
    (0..tab.visible.len())
        .map(|i| tab.visible_entry(i).unwrap().name.clone())
        .collect()
}

fn select(h: &mut Harness<'_, App>, names: &[&str]) {
    let tab = h.state_mut().tab_mut();
    let chosen = tab.entries.iter().filter(|e| names.contains(&e.name.as_str()));
    tab.selected = chosen.map(|e| e.path.clone()).collect();
}

fn asked(tmp: &tempfile::TempDir, what: &str) -> usize {
    let log = fs::read_to_string(tmp.path().join("papers/asked.log")).unwrap_or_default();
    log.lines().filter(|l| *l == what).count()
}

#[test]
fn a_column_is_shown_sorted_and_filtered() {
    let (_alone, tmp, mut h) = setup();
    let id = ColumnId::new("papers/pages");
    assert_eq!(h.state().offered_columns().len(), 1);
    assert_eq!(
        asked(&tmp, "files/columns"),
        0,
        "nothing runs for a column that is not shown"
    );
    run(&mut h, Command::ToggleColumn(id));
    let of = |h: &Harness<'_, App>, name: &str| {
        let e = h.state().tab().entries.iter().find(|e| e.name == name)?.path.clone();
        ferret_core::columns::cell(&e, id).map(|c| c.text)
    };
    until(&mut h, "the values", |h| of(h, "a.doc").is_some());
    assert_eq!(of(&h, "a.doc").as_deref(), Some("30 pages"));
    assert!(h.query_by_label("Pages").is_some(), "it has its title");
    run(&mut h, Command::SortBy(SortKey::Column(id)));
    assert_eq!(shown(&h), ["b.doc", "bad.doc", "a.doc", "note.txt", "pic.png"]);
    run(&mut h, Command::SortBy(SortKey::Column(id)));
    assert_eq!(h.state().sort().dir, SortDir::Desc);
    assert_eq!(shown(&h)[..3], ["a.doc", "bad.doc", "b.doc"]);
    h.state_mut().set_filter("pages:<10".into());
    h.run_steps(3);
    assert_eq!(shown(&h), ["bad.doc", "b.doc"]);
    // A file that changes is asked about again, only that one, and takes its new place.
    assert_eq!(asked(&tmp, "files/columns"), 1);
    fs::write(tmp.path().join("files/a.doc"), [0; 2]).unwrap();
    run(&mut h, Command::Refresh);
    until(&mut h, "the new value", |h| shown(h).len() == 3);
    assert_eq!(shown(&h), ["bad.doc", "b.doc", "a.doc"]);
    assert_eq!(asked(&tmp, "files/columns"), 2);
    if let Ok(dir) = std::env::var("FERRET_SHOTS") {
        h.state_mut().set_filter(String::new());
        h.run_steps(5);
        h.render().unwrap().save(format!("{dir}/columns.png")).unwrap();
    }
    run(&mut h, Command::ToggleColumn(id));
    assert_eq!(h.state().sort().key, SortKey::Name);
    assert!(h.query_by_label("Pages").is_none());
}

#[test]
fn its_files_have_a_picture_and_are_found_by_their_text() {
    let (_alone, tmp, mut h) = setup();
    let doc = tmp.path().join("files/a.doc");
    until(&mut h, "the picture", |h| h.state_mut().thumbs.get(&doc).is_some());
    let entry = |name: &str| ferret_core::Entry::from_path(&tmp.path().join("files").join(name), false).unwrap();
    assert!(h.state().thumbs.has(&entry("a.doc")) && !h.state().thumbs.has(&entry("note.txt")));

    let q = ferret_core::query::Query::parse("content:walrus");
    let line = q.look_inside(&entry("a.doc"), None).flatten().unwrap();
    assert_eq!((line.number, line.text.as_str()), (2, "the hidden walrus of a.doc"));
    assert!(q.look_inside(&entry("note.txt"), None).is_none());
    q.look_inside(&entry("a.doc"), None);
    assert_eq!(asked(&tmp, "text/extract"), 1, "it is remembered");
}

#[test]
fn files_are_converted_from_one_menu() {
    let (_alone, tmp, mut h) = setup();
    let root = tmp.path().join("files");
    select(&mut h, &["pic.png"]);
    run(&mut h, Command::ConvertTo);
    for format in ["PDF", "JPG", "WEBP"] {
        assert!(h.query_by_label(format).is_some(), "{format}");
    }
    assert!(h.query_by_label("PNG").is_none(), "it is one already");
    h.get_by_label("JPG").click();
    until(&mut h, "the jpg", |h| {
        h.state().tab().entries.iter().any(|e| e.name == "pic.jpg")
    });
    // What only some of them can be is not offered.
    select(&mut h, &["a.doc", "pic.png"]);
    run(&mut h, Command::ConvertTo);
    assert!(h.query_by_label("JPG").is_none());
    h.get_by_label("PDF").click();
    until(&mut h, "the pdf", |_| {
        root.join("a.pdf").is_file() && root.join("pic.pdf").is_file()
    });
    assert_eq!(fs::read_to_string(root.join("a.pdf")).unwrap(), "made from a.doc");
    // Again: what was there stays.
    select(&mut h, &["a.doc", "bad.doc"]);
    run(&mut h, Command::ConvertTo);
    h.get_by_label("PDF").click();
    until(&mut h, "why not", |h| {
        h.query_all_by_label_contains("it is broken").next().is_some()
    });
    assert!(root.join("a (2).pdf").is_file() && !root.join("bad.pdf").exists());
    select(&mut h, &["note.txt"]);
    run(&mut h, Command::ConvertTo);
    assert!(h.query_all_by_label_contains("Nothing here turns").next().is_some());
}

#[test]
fn a_place_is_browsed_as_a_folder() {
    let (_alone, tmp, mut h) = setup();
    let (root, inside) = (tmp.path().join("files"), tmp.path().join("papers/box"));
    h.get_by_label("The Box").click();
    until(&mut h, "its folder", |h| shown(h) == ["deep"]);
    let base = "plugin://papers.box";
    let ctx = h.ctx.clone();
    if let Ok(dir) = std::env::var("FERRET_SHOTS") {
        h.render().unwrap().save(format!("{dir}/place.png")).unwrap();
    }
    // Copied from it, a folder with what it has.
    select(&mut h, &["deep"]);
    run(&mut h, Command::Copy);
    h.state_mut().navigate(Location::Dir(root.clone()));
    h.run_steps(3);
    run(&mut h, Command::Paste);
    let copied = root.join("deep/inside.txt");
    until(&mut h, "the copy", |_| copied.is_file());
    assert_eq!(fs::read_to_string(copied).unwrap(), "from the box");
    // And to it.
    until(&mut h, "the files", |h| shown(h).contains(&"note.txt".to_owned()));
    select(&mut h, &["note.txt"]);
    run(&mut h, Command::Copy);
    h.state_mut().navigate(Location::Server(base.into(), "deep".into()));
    until(&mut h, "the folder", |h| shown(h) == ["inside.txt"]);
    h.state_mut().handle(&ctx, Command::Paste);
    until(&mut h, "the note", |h| shown(h) == ["inside.txt", "note.txt"]);
    assert_eq!(fs::read_to_string(inside.join("deep/note.txt")).unwrap(), "x");
    // One that does not write says so.
    let refused = ferret_core::net_client::make_folder("plugin://papers.still", "", "new");
    assert!(refused.unwrap_err().to_string().contains("only copied"));
    ferret_core::net_client::rename(base, "deep/note.txt", "other.txt").unwrap();
    assert!(inside.join("deep/other.txt").is_file());
    let cancel = ferret_core::worker::Cancel::default();
    ferret_core::net_client::delete(base, &["deep".into()], &cancel, &mut |_, _| {}).unwrap();
    assert!(!inside.join("deep").exists());
}
