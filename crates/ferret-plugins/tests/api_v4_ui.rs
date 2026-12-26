//! Plugin API 4: forms, tables of any size and listeners.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use ferret_plugins::{
    Cell, Form, GridFilter, GridQuery, GridSort, Happened, Listening, Options, Permission, Plugin, PreviewBlock,
    sandbox,
};

const T: Duration = Duration::from_secs(20);

const SCRIPT: &str = r#"
import json, os, sys, time
say = lambda method, **p: print(json.dumps({"jsonrpc": "2.0", "method": method, "params": p}), flush=True)
for line in sys.stdin:
    req = json.loads(line)
    p = req["params"]
    out = {}
    if req["method"] == "action/run":
        out["message"] = json.dumps(p.get("form"))
    elif req["method"] == "preview/render":
        out["blocks"] = [{"type": "datagrid", "id": "t", "columns": [{"title": "Id\u0007", "number": True}, {"title": "Name"}], "rows": 5000000000, "sort": True}]
    elif req["method"] == "data/query":
        q = p["query"]
        if q["grid"] == "none":
            out["text"] = "no data"
        else:
            rows = [[n, None, "a\u0007b", 1.5, True] for n in range(q["first"], q["first"] + 1000)]
            out["data"] = {"rows": rows, "total": 5000000000}
            out["message"] = json.dumps(q)
            sys.stderr.write(json.dumps(q))
    elif req["method"] == "listener/start":
        if p["listener"] == "broken":
            sys.stderr.write("the port is in use\n")
            sys.exit(1)
        if p["listener"] == "refused":
            print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "error": {"code": 1, "message": "no network"}}), flush=True)
            time.sleep(60)
        say("listener/status", text="Waiting\nin %s" % p["folder"])
        say("listener/event", id="1", title="Phone of Ana", text="3 files", ask=True, expires_secs=60)
        say("something/new", text="ignored")
        for line in sys.stdin:
            m = json.loads(line)
            if m["method"] == "listener/stop":
                if p["listener"] == "stubborn":
                    time.sleep(60)
                open("said-goodbye", "w").close()
                break
            made = ""
            if m["params"]["accepted"]:
                try:
                    open(os.path.join(p["folder"] or "/nothing", "photo.jpg"), "w").close()
                    made = "saved"
                except OSError:
                    made = "denied"
            say("listener/event", id="2", title="answer", text=made)
        break
    print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "result": out}), flush=True)
"#;

const MANIFEST: &str = r#"
name = "P"
version = "1"
command = ["python3", "main.py"]
session = true
permissions = ["write"]

[[actions]]
id = "go"
title = "Go"

[[actions.fields]]
id = "name"
type = "text"
label = "Name"
labels = { es = "Nombre" }

[[previewers]]
extensions = ["t"]

[[listeners]]
id = "receive"
title = "Receive files"
titles = { es = "Recibir archivos" }
saves = true

[[listeners]]
id = "stubborn"
title = "S"

[[listeners]]
id = "broken"
title = "B"

[[listeners]]
id = "refused"
title = "R"
"#;

fn work() -> tempfile::TempDir {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap()
}

fn plugin(root: &Path, id: &str) -> Plugin {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(
        dir.join("plugin.api4.toml"),
        format!("api = 4\nid = \"{id}\"\n{MANIFEST}"),
    )
    .unwrap();
    Plugin::load(&dir).unwrap()
}

fn listen(p: &Plugin, id: &str, folder: &Path) -> (Listening, Receiver<Happened>) {
    let (tx, rx) = crossbeam_channel::unbounded();
    let listening = p
        .listen(id, Some(folder), move |h| {
            let _ = tx.send(h);
        })
        .unwrap();
    (listening, rx)
}

fn next(rx: &Receiver<Happened>) -> Happened {
    rx.recv_timeout(T).unwrap()
}

#[test]
fn a_form_goes_with_its_types() {
    let tmp = work();
    let p = plugin(tmp.path(), "form");
    let field = &p.manifest.actions[0].fields[0];
    assert_eq!(field.label_in("es"), "Nombre");
    let form = Form([(field.id.clone(), field.read(" Ana ").unwrap())].into());
    let r = p
        .run_action_filled("go", &[], None, None, Some(&form), T, &mut |_| true)
        .unwrap();
    assert_eq!(r.message.as_deref(), Some("{\"name\": \"Ana\"}"));
    // Without a form there is none.
    assert_eq!(p.run_action("go", &[], T).unwrap().message.as_deref(), Some("null"));
}

#[test]
fn rows_of_a_table_that_does_not_fit_in_memory() {
    let tmp = work();
    let p = plugin(tmp.path(), "grid");
    let file = tmp.path().join("a.t");
    fs::write(&file, "").unwrap();
    let r = p.render_preview(&file, false, T).unwrap();
    let [
        PreviewBlock::Datagrid {
            columns,
            rows,
            sort,
            filter,
            ..
        },
    ] = r.blocks.as_slice()
    else {
        panic!("{:?}", r.blocks)
    };
    assert_eq!(
        (columns[0].title.as_str(), columns[0].number, columns[1].number),
        ("Id", true, false)
    );
    assert_eq!((*rows, *sort, *filter), (5_000_000_000, true, false));
    let query = GridQuery {
        grid: "t".into(),
        first: 4_999_999_000,
        count: 20,
        sort: Some(GridSort {
            column: 1,
            descending: true,
        }),
        filter: Some(GridFilter {
            text: "x".into(),
            column: None,
        }),
    };
    let data = p.query_data(&file, &Options::new(), &query, T, &mut |_| true).unwrap();
    // No more than those asked for.
    assert_eq!((data.rows.len(), data.total), (20, 5_000_000_000));
    let text = |s: &str| Cell(Some(s.to_owned()));
    assert_eq!(
        data.rows[0],
        [text("4999999000"), Cell(None), text("ab"), text("1.5"), text("true")]
    );
    let none = GridQuery {
        grid: "none".into(),
        ..query
    };
    assert!(p.query_data(&file, &Options::new(), &none, T, &mut |_| true).is_err());
}

#[test]
fn a_listener_asks_and_is_stopped() {
    let tmp = work();
    let mut p = plugin(tmp.path(), "listens");
    let downloads = tmp.path().join("downloads");
    fs::create_dir(&downloads).unwrap();
    p.policy.sandbox = sandbox::available();
    p.policy.granted.insert(Permission::Write);
    let (listening, heard) = listen(&p, "receive", &downloads);
    assert_eq!(
        next(&heard),
        Happened::Status(format!("Waiting in {}", downloads.display()))
    );
    let Happened::Event(event) = next(&heard) else { panic!() };
    assert_eq!(
        (event.id.as_str(), event.title.as_str(), event.ask),
        ("1", "Phone of Ana", true)
    );
    assert!(!downloads.join("photo.jpg").exists());
    let answer = |accepted| {
        listening.answer(&event.id, accepted);
        match next(&heard) {
            Happened::Event(e) => e.text,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(answer(false), "");
    assert!(!downloads.join("photo.jpg").exists());
    assert_eq!(answer(true), "saved");
    assert!(downloads.join("photo.jpg").exists());
    listening.stop();
    assert_eq!(next(&heard), Happened::Ended(None));
    assert!(p.dir.join("said-goodbye").exists(), "it had time to finish");
}

#[test]
fn a_listener_without_permission_gets_no_folder() {
    let tmp = work();
    let p = plugin(tmp.path(), "modest");
    let (listening, heard) = listen(&p, "receive", tmp.path());
    assert_eq!(next(&heard), Happened::Status("Waiting in None".into()));
    drop(listening);
    let end = heard.iter().last();
    assert_eq!(end, Some(Happened::Ended(None)));
    assert!(!p.dir.join("said-goodbye").exists(), "ended at once");
}

#[test]
fn a_listener_that_ends_says_why() {
    let tmp = work();
    let p = plugin(tmp.path(), "ends");
    let why = |id: &str| {
        let (_listening, heard) = listen(&p, id, tmp.path());
        next(&heard)
    };
    assert_eq!(why("broken"), Happened::Ended(Some("the port is in use".into())));
    assert_eq!(why("refused"), Happened::Ended(Some("no network".into())));
    assert!(p.listen("unknown", None, |_| {}).is_err());
    // One that does not want to stop is ended, without waiting for it here.
    let (listening, heard) = listen(&p, "stubborn", tmp.path());
    next(&heard);
    let begun = Instant::now();
    listening.stop();
    assert!(begun.elapsed() < Duration::from_millis(500));
    assert_eq!(heard.iter().last(), Some(Happened::Ended(None)));
    assert!(begun.elapsed() < Duration::from_secs(8));
}

#[test]
fn these_parts_are_of_api_4() {
    let tmp = work();
    let p = plugin(tmp.path(), "old");
    let file = p.dir.join("plugin.api4.toml");
    let text = fs::read_to_string(&file).unwrap();
    let error = |text: String| {
        fs::write(&file, text).unwrap();
        Plugin::load(&p.dir).unwrap_err().to_string()
    };
    let session = |t: &str| t.replace("session = true", "");
    assert!(error(session(&text).replace("api = 4", "api = 3")).contains("needs api = 4"));
    let both = text.replace("title = \"Go\"", "title = \"Go\"\ninput = \"X\"");
    assert!(error(both).contains("both input and fields"));
    let twice = text.replace("id = \"stubborn\"", "id = \"receive\"");
    assert!(error(twice).contains("listener ids"));
}
