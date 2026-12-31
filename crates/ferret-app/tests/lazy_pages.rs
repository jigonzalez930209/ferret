//! Plugin API 4 in the previewer: documents read page by page, sharp when they are
//! enlarged, searched as they come, and controls in the header.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::preview::Body;
use ferret_plugins::{OptionValue, Plugin, PreviewBlock};

/// A document of 3000 pages: each one has its number in its color. Writes down what it is
/// asked for. A few of them say "needle".
const SCRIPT: &str = r#"
import json, os, struct, sys, tempfile, zlib
made = 0
def png(w, h, n):
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    row = b"\0" + bytes([(n * 40) % 200 + 40, 120, 200]) * w
    edge = b"\0" + bytes([20, 20, 20]) * w
    rows = b"".join(edge if y % 64 == 0 else row for y in range(h))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b"")
for line in sys.stdin:
    req = json.loads(line)
    p = req["params"]
    options = p.get("options", {})
    out = {}
    with open("asked.log", "a") as log:
        log.write(json.dumps([req["method"], p.get("parts"), p.get("text"), options, p.get("input") or p.get("form")]) + "\n")
    if req["method"] == "action/run":
        print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "result": {"message": "Saved", "refresh": True}}), flush=True)
        continue
    if options.get("find") == "bad":
        print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "error": {"code": 1, "message": "bad search"}}), flush=True)
        continue
    if req["method"] == "preview/render" and p["path"].endswith(".tab"):
        out["blocks"] = [{"type": "heading", "level": 1, "text": "By %s %s %s" % (options["by"], options["all"], ",".join(options["kinds"]))}]
    elif req["method"] == "preview/render":
        out["total_pages"] = 3000
        out["page_sizes"] = [[100, 140], [200, 140]]
        out["arrange"] = "order"
        out["actions"] = ["write"]
        out["outline"] = [{"title": "Part one", "level": 1, "page": 1}, {"title": " In\nside ", "level": 2, "page": 40}, {"title": "Part two", "level": 1, "page": 900}, {"title": "Nowhere", "level": 1, "page": 9000}]
        if p["path"].endswith(".form"):
            field = lambda id, page, y, kind, **more: dict({"id": id, "page": page, "area": [0.2, y, 0.6, 0.05], "type": kind, "label": id}, **more)
            out["fill"] = {"action": "write", "fields": [
                field("name", 1, 0.1, "text", value="Ana", required=True),
                field("notes", 1, 0.2, "text", multiline=True, size=0.02),
                field("agree", 1, 0.3, "checkbox", option="Yes"),
                field("small", 1, 0.4, "radio", value="b", option="a"),
                field("small", 1, 0.5, "radio", value="b", option="b", label="large"),
                field("color", 1, 0.6, "select", options=[{"id": "r", "label": "Red"}, {"id": "g", "label": "Green"}]),
                field("wrong", 1, 0.99, "text"),
                field("last", 2, 0.1, "text", longest=3)]}
    elif "text" in p:
        t = p["text"]
        out["text"] = "\f".join("Page %d\n%s" % (n, "a Needle" if n in (30, 2500) else "") for n in range(t["first"], t["first"] + t["count"]))
    else:
        d = os.path.join(tempfile.gettempdir(), "ferret-plugin-frames")
        os.makedirs(d, exist_ok=True)
        out["frames"] = []
        for part in p["parts"]:
            if part["page"] == 13:
                out["frames"].append({"path": "/nothing"})
                continue
            w, h = part["width"], part["width"] * 14 // 10
            if part.get("area"):
                w, h = part["area"][2:]
            made += 1
            f = os.path.join(d, "lazy-%d-%d.png" % (os.getpid(), made))
            with open(f, "wb") as o:
                o.write(png(w, h, part["page"]))
            out["frames"].append({"path": f, "width": w, "height": h})
    print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "result": out}), flush=True)
"#;

const CONTROLS: &str = r#"
[[actions]]
id = "order"
title = "Order"
when = "result"

[[actions]]
id = "write"
title = "Write"
when = "result"

[[previewers]]
extensions = ["tab"]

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
"#;

fn setup(id: &str) -> (tempfile::TempDir, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("long.book"), "x").unwrap();
    fs::write(root.join("sales.tab"), "x").unwrap();
    fs::write(root.join("paper.form"), "x").unwrap();
    let dir = tmp.path().join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    let head = format!(
        "id = \"{id}\"\nname = \"Book\"\nversion = \"1.0.0\"\ncommand = [\"python3\", \"main.py\"]\nsession = true\n"
    );
    let book = "[[previewers]]\nextensions = [\"book\", \"form\"]\nlazy_pages = true\n";
    fs::write(dir.join("plugin.api4.toml"), format!("api = 4\n{head}{book}{CONTROLS}")).unwrap();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    let app = h.state_mut();
    app.plugins.clear();
    app.plugins.push(Plugin::load(&dir).unwrap());
    app.settings.enabled_plugins.push(id.to_owned());
    app.settings.preview_width = 420;
    settle(&mut h);
    (tmp, h)
}

fn quiet(app: &App) -> bool {
    !app.preview.loading() && app.preview.shown.lazy.as_ref().is_none_or(|l| l.is_quiet())
}

/// Until nothing is being asked for some frames in a row.
fn settle(h: &mut Harness<'_, App>) {
    let begun = Instant::now();
    let mut calm = 0;
    while calm < 25 && begun.elapsed() < Duration::from_secs(20) {
        h.step();
        std::thread::sleep(Duration::from_millis(4));
        calm = if quiet(h.state()) { calm + 1 } else { 0 };
    }
}

fn select(h: &mut Harness<'_, App>, name: &str) {
    h.get_all_by_label(name).next().unwrap().click();
    settle(h);
}

fn kept(h: &Harness<'_, App>) -> (Vec<usize>, usize) {
    h.state()
        .preview
        .shown
        .lazy
        .as_ref()
        .expect("a document by pages")
        .kept()
}

type Asked = (
    String,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
    serde_json::Value,
);

fn asked(tmp: &Path, id: &str) -> Vec<Asked> {
    let log = fs::read_to_string(tmp.join(id).join("asked.log")).unwrap_or_default();
    log.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn shot(h: &mut Harness<'_, App>, name: &str) {
    if let Some(out) = std::env::var_os("FERRET_SHOTS") {
        let picture = h.render().unwrap();
        picture.save(Path::new(&out).join(format!("{name}.png"))).unwrap();
    }
}

#[test]
fn a_long_document_is_read_where_it_is_looked_at() {
    let (tmp, mut h) = setup("book-read");
    select(&mut h, "long.book");
    // The page, and on a slow computer also the words it has until its picture comes.
    assert!(h.query_all_by_label("Page 1 of 3000").next().is_some());
    let (pages, tiles) = kept(&h);
    assert!(pages.contains(&0) && pages.len() < 12 && tiles == 0, "{pages:?}");
    shot(&mut h, "lazy-first");

    // Far away, only what is there is asked for.
    h.state_mut().preview.shown.turn_to(2499);
    settle(&mut h);
    let (pages, _) = kept(&h);
    assert!(pages.contains(&2499), "{pages:?}");
    assert!(!pages.iter().any(|p| (20..2400).contains(p)), "{pages:?}");
    assert_eq!(h.state().preview.shown.current, 2499);
    let parts: usize = asked(tmp.path(), "book-read")
        .iter()
        .filter_map(|a| a.1.as_array().map(Vec::len))
        .sum();
    assert!(parts < 30, "{parts} pages asked");

    // One after another, though several fit.
    for page in [2498, 2497] {
        h.get_by_label("Previous page").click();
        settle(&mut h);
        assert_eq!(h.state().preview.shown.current, page);
    }

    // One that cannot be drawn says so, and is not asked for again and again.
    h.state_mut().preview.shown.turn_to(12);
    settle(&mut h);
    assert!(h.query_by_label("This page could not be shown.").is_some());
    let times = |tmp: &Path| {
        let all = asked(tmp, "book-read");
        let parts = all.iter().filter_map(|a| a.1.as_array().cloned()).flatten();
        parts.filter(|p| p["page"] == 13).count()
    };
    assert_eq!(times(tmp.path()), 1);
    shot(&mut h, "lazy-failed");
    h.get_by_label("Try again").click();
    settle(&mut h);
    assert_eq!(times(tmp.path()), 2);
}

#[test]
fn what_is_enlarged_is_drawn_again() {
    let (tmp, mut h) = setup("book-zoom");
    select(&mut h, "long.book");
    // At full window, where a page gets much larger than it is drawn whole.
    h.state_mut().preview.lightbox_open = true;
    settle(&mut h);
    h.state_mut().preview.set_zoom(8.0);
    h.state_mut().preview.shown.turn_to(1);
    settle(&mut h);
    let (_, tiles) = kept(&h);
    assert!(tiles > 0, "no tiles");
    let all = asked(tmp.path(), "book-zoom");
    let areas: Vec<_> = all
        .iter()
        .filter_map(|a| a.1.as_array())
        .flatten()
        .filter(|p| !p["area"].is_null())
        .collect();
    // Those on screen, not the whole page, and each one once.
    assert!(areas.len() <= 16, "{}", areas.len());
    let mut once = areas.clone();
    once.dedup();
    assert_eq!(once.len(), areas.len());
    shot(&mut h, "lazy-zoom");
    // Small again, the tiles go.
    h.state_mut().preview.set_zoom(1.0);
    settle(&mut h);
    assert_eq!(kept(&h).1, 0);
}

#[test]
fn a_search_goes_through_the_whole_document() {
    let (tmp, mut h) = setup("book-search");
    select(&mut h, "long.book");
    assert!(
        asked(tmp.path(), "book-search").iter().all(|a| a.2.is_null()),
        "text nobody needs"
    );
    h.state_mut().preview_tools.search = Some("needle".into());
    settle(&mut h);
    assert!(h.query_by_label("1/2").is_some(), "both are found");
    assert_eq!(h.state().preview.shown.current, 29);
    h.get_by_label("Next match (Enter)").click();
    settle(&mut h);
    assert_eq!(h.state().preview.shown.current, 2499);
    assert!(kept(&h).0.contains(&2499));
    shot(&mut h, "lazy-search");
}

fn heading(h: &Harness<'_, App>) -> String {
    match h.state().preview.loaded.as_ref().map(|l| &l.body) {
        Some(Ok(Body::Plugin { blocks, .. })) => match blocks.first() {
            Some(PreviewBlock::Heading { text, .. }) => text.clone(),
            other => panic!("{other:?}"),
        },
        Some(Err(e)) => format!("error: {e}"),
        _ => panic!("no plugin preview"),
    }
}

#[test]
fn controls_change_the_preview() {
    let (_tmp, mut h) = setup("book-controls");
    select(&mut h, "sales.tab");
    assert_eq!(heading(&h), "By day False ");
    shot(&mut h, "controls");
    h.get_by_label("Show hidden").click();
    settle(&mut h);
    assert_eq!(heading(&h), "By day True ");
    h.get_by_label("Blue").click();
    settle(&mut h);
    h.get_by_label("Red").click();
    settle(&mut h);
    assert_eq!(heading(&h), "By day True a,b");
    h.get_by_label("Blue").click();
    settle(&mut h);
    assert_eq!(heading(&h), "By day True a");

    // While the new one comes, the one there is stays.
    let week = OptionValue::Text("week".into());
    h.state_mut().choose_in_preview("by".into(), week);
    assert!(h.state().preview.loading() && h.state().preview.loaded.is_some());
    settle(&mut h);
    assert_eq!(heading(&h), "By week True a");

    // A value that fails leaves the controls, to choose another one.
    let field = h.get_by_label("Only with");
    field.focus();
    field.type_text("bad");
    h.step();
    assert_eq!(heading(&h), "By week True a", "not with every letter");
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert!(heading(&h).contains("bad search"));
    shot(&mut h, "controls-error");
    h.state_mut()
        .choose_in_preview("find".into(), OptionValue::Text(String::new()));
    settle(&mut h);
    assert_eq!(heading(&h), "By week True a");

    // Another file begins again.
    select(&mut h, "long.book");
    assert!(h.query_by_label("Show hidden").is_none());
    select(&mut h, "sales.tab");
    assert_eq!(heading(&h), "By day False ");
}

/// Where the sheet of a page is, and not the text of the bar.
fn sheet(h: &Harness<'_, App>, page: usize) -> egui::Rect {
    let name = format!("Page {page} of 3000");
    let all = h.get_all_by_label(&name).map(|n| n.rect());
    all.max_by(|a, b| a.area().total_cmp(&b.area())).unwrap()
}

/// What part of a page is under `at`.
fn under(h: &Harness<'_, App>, page: usize, at: egui::Pos2) -> egui::Vec2 {
    let sheet = sheet(h, page);
    (at - sheet.min) / sheet.size()
}

#[test]
fn at_full_window_the_page_takes_it_all_and_grows_under_the_pointer() {
    let (_tmp, mut h) = setup("book-full");
    select(&mut h, "long.book");
    h.state_mut().preview.shown.turn_to(40);
    settle(&mut h);
    h.state_mut().preview.lightbox_open = true;
    settle(&mut h);
    // It goes on at the page of the panel, and up to the bottom of the window.
    assert_eq!(h.state().preview.shown.current, 40);
    shot(&mut h, "full-first");

    // The wheel with Ctrl, also where there is no page: what is under the pointer stays.
    // Sideways too, from when the pages are wider than the window.
    for (at, zoom) in [(egui::pos2(900.0, 500.0), 1.0), (egui::pos2(60.0, 300.0), 2.5)] {
        h.state_mut().preview.set_zoom(zoom);
        h.hover_at(at);
        h.run_steps(2);
        let before = under(&h, 41, at);
        let wide = sheet(&h, 41).width();
        for by in [1.2, 1.3, 1.1] {
            h.event(egui::Event::Zoom(by));
            h.run_steps(1);
            let now = under(&h, 41, at);
            let away = (now - before).abs();
            assert!(
                away.y < 0.01 && (away.x < 0.01 || zoom == 1.0),
                "{at:?} {before:.4?} {now:.4?}"
            );
        }
        assert!(
            sheet(&h, 41).width() > wide * 1.6,
            "{at:?} {wide} {:?} {}",
            sheet(&h, 41),
            h.state().preview.shown.zoom
        );
        for _ in 0..3 {
            h.event(egui::Event::Zoom(1.0 / 1.2));
            h.run_steps(1);
        }
        let now = under(&h, 41, at);
        let away = (now - before).abs();
        assert!(
            away.y < 0.01 && (away.x < 0.01 || zoom == 1.0),
            "{at:?} {before:.4?} {now:.4?}"
        );
    }
    shot(&mut h, "full-zoom");

    // The buttons and the keys.
    h.key_press(egui::Key::Num0);
    settle(&mut h);
    assert_eq!(h.state().preview.shown.zoom, 1.0);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Plus);
    settle(&mut h);
    assert_eq!(h.state().preview.shown.zoom, 1.25);
    h.get_by_label("Fit the page (F)").click();
    settle(&mut h);
    let page = h.state().preview.shown.current + 1;
    let whole = sheet(&h, page);
    assert!(
        whole.top() > 44.0 && whole.bottom() < 900.0 && whole.height() > 750.0,
        "{whole:?}"
    );
    shot(&mut h, "full-page");
    h.key_press(egui::Key::W);
    settle(&mut h);
    shot(&mut h, "full-width");
    // The panel keeps its own size.
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert_eq!(h.state().preview.shown.zoom, 1.0);
}

#[test]
fn a_narrow_panel_has_room_for_the_page_and_the_size() {
    let (_tmp, mut h) = setup("book-narrow");
    // Below this the arrows of the pages and the size touch.
    h.state_mut().settings.preview_width = 300;
    select(&mut h, "long.book");
    h.state_mut().preview.shown.turn_to(1200);
    settle(&mut h);
    let (page, smaller) = (h.get_by_label("1201 / 3000").rect(), h.get_by_label("Zoom out").rect());
    let next = h.get_by_label("Next page").rect();
    assert!(page.right() <= next.left() && next.right() <= smaller.left());
}

#[test]
fn the_pages_are_put_in_order_by_hand() {
    let (tmp, mut h) = setup("book-order");
    select(&mut h, "long.book");
    h.state_mut().preview.lightbox_open = true;
    settle(&mut h);
    h.get_by_label("Put the pages in order").click();
    settle(&mut h);
    let place = |h: &Harness<'_, App>, page: usize| h.get_by_label(&format!("Page {page}")).rect();
    let order = |h: &Harness<'_, App>| h.state().preview.shown.arrange.as_ref().unwrap().order();
    assert_eq!(order(&h), "1-3000");

    // The first two, before the fifth.
    h.get_by_label("Page 1").click();
    h.run_steps(2);
    h.get_by_label("Page 2").click_modifiers(egui::Modifiers::SHIFT);
    h.run_steps(2);
    let to = place(&h, 5).left_center() + egui::vec2(4.0, 0.0);
    h.drag_at(place(&h, 2).center());
    h.run_steps(2);
    h.hover_at(to - egui::vec2(20.0, 0.0));
    h.run_steps(2);
    h.hover_at(to);
    h.run_steps(2);
    shot(&mut h, "arrange-drag");
    h.drop_at(to);
    settle(&mut h);
    assert_eq!(order(&h), "3-4,1-2,5-3000");
    // They are where they were left.
    assert!(place(&h, 3).left() < place(&h, 1).left() && place(&h, 2).left() < place(&h, 5).left());

    // They go on being the chosen ones.
    h.get_by_label("Turn right").click();
    h.run_steps(3);
    h.get_by_label("Page 6").click();
    h.run_steps(2);
    h.key_press(egui::Key::Delete);
    settle(&mut h);
    assert_eq!(order(&h), "3-4,1-2@90,5,7-3000");
    shot(&mut h, "arrange");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(2);
    assert_eq!(order(&h), "3-4,1-2@90,5-3000");

    // The plugin saves it. The first time, it asks to write, over the pages.
    let write = ferret_plugins::Permission::Write;
    h.state_mut().plugins[0].manifest.permissions.push(write);
    h.get_by_label("Save a copy").click();
    h.run_steps(5);
    shot(&mut h, "arrange-permission");
    h.get_by_label("Allow").click();
    let begun = Instant::now();
    let saved = |tmp: &Path| asked(tmp, "book-order").into_iter().find(|a| a.0 == "action/run");
    while saved(tmp.path()).is_none() && begun.elapsed() < Duration::from_secs(20) {
        h.run_steps(5);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(saved(tmp.path()).unwrap().4, "3-4,1-2@90,5-3000");

    let begun = Instant::now();
    while h.query_by_label_contains("Saved").is_none() && begun.elapsed() < Duration::from_secs(20) {
        h.run_steps(2);
        std::thread::sleep(Duration::from_millis(10));
    }
    // The notice is over the pages, which are still there.
    assert!(h.query_by_label_contains("Saved").is_some());
    shot(&mut h, "arrange-saved");
    settle(&mut h);
    assert!(h.state().preview.shown.arrange.as_ref().unwrap().open);

    // Back to reading, and what was done is still there.
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.query_by_label("Save a copy").is_none() && h.state().preview.lightbox_open);
    h.get_by_label("Put the pages in order").click();
    settle(&mut h);
    assert_eq!(order(&h), "3-4,1-2@90,5-3000");
}

#[test]
fn a_form_is_filled_in_over_its_pages() {
    let (tmp, mut h) = setup("book-form");
    select(&mut h, "paper.form");
    // The field that goes out of the page is not there.
    h.get_by_label("Fill in the form (6 fields)").click();
    settle(&mut h);
    assert!(h.state().preview.lightbox_open);
    let written = |h: &Harness<'_, App>| h.state().preview.shown.fill.as_ref().unwrap().written.clone();

    h.get_by_label("name").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    // The letters are for the field, also those that are keys of the viewer.
    let zoom = h.state().preview.shown.zoom;
    for (key, text) in [
        (egui::Key::F, "f"),
        (egui::Key::W, "w"),
        (egui::Key::Space, " "),
        (egui::Key::M, "m"),
    ] {
        h.key_press(key);
        h.event(egui::Event::Text(text.into()));
        h.run_steps(2);
    }
    assert_eq!(written(&h)["name"], "fw m");
    assert!(h.state().preview.shown.zoom == zoom && h.state().preview.shown.fitted().is_none());
    // Escape leaves the field, and not the document.
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().preview.lightbox_open);

    h.get_by_label("agree").click();
    h.run_steps(2);
    h.get_by_label("small").click();
    h.run_steps(2);
    h.get_by_label("color").click();
    h.run_steps(5);
    shot(&mut h, "form-options");
    h.get_by_label("Green").click();
    h.run_steps(5);
    h.get_by_label("notes").click();
    h.run_steps(2);
    h.event(egui::Event::Text("one".into()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.event(egui::Event::Text("two".into()));
    h.run_steps(3);
    shot(&mut h, "form");
    let all = serde_json::json!({"name": "fw m", "agree": "Yes", "small": "a", "color": "g", "notes": "one\ntwo"});
    assert_eq!(serde_json::json!(written(&h)), all);
    // As it was in the document: nothing to save of it.
    h.get_by_label("large").click();
    h.run_steps(2);
    assert!(!written(&h).contains_key("small"));

    // It is not lost on the way to another file.
    select(&mut h, "long.book");
    select(&mut h, "paper.form");
    assert_eq!(written(&h).len(), 4);
    h.get_by_label("Save a copy").click();
    let begun = Instant::now();
    let saved = |tmp: &Path| asked(tmp, "book-form").into_iter().find(|a| a.0 == "action/run");
    while saved(tmp.path()).is_none() && begun.elapsed() < Duration::from_secs(20) {
        h.run_steps(5);
        std::thread::sleep(Duration::from_millis(10));
    }
    let sent = serde_json::json!({"name": "fw m", "agree": "Yes", "color": "g", "notes": "one\ntwo"});
    assert_eq!(saved(tmp.path()).unwrap().4, sent);
}

#[test]
fn the_contents_take_to_the_page() {
    let (_tmp, mut h) = setup("contents");
    select(&mut h, "long.book");
    h.get_by_label("Contents").click();
    settle(&mut h);
    assert!(h.query_by_label("Nowhere").is_none(), "it has no such page");
    shot(&mut h, "contents");
    h.get_by_label("In side");
    h.get_by_label("Part two").click();
    settle(&mut h);
    assert_eq!(h.state().preview.shown.current, 899);
}

#[test]
fn what_a_document_of_pages_offers_is_over_them() {
    let (tmp, mut h) = setup("offers");
    select(&mut h, "long.book");
    h.get_by_label("Write").click();
    settle(&mut h);
    h.run_steps(5);
    let ran = |tmp: &Path| asked(tmp, "offers").iter().any(|a| a.0 == "action/run");
    let begun = Instant::now();
    while !ran(tmp.path()) && begun.elapsed() < Duration::from_secs(10) {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ran(tmp.path()));
}
