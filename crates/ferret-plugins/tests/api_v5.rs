//! Plugin API 5: columns, small pictures, texts, conversions and places.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::Duration;

use ferret_plugins::{PlaceChange, Plugin, Value};

const T: Duration = Duration::from_secs(20);

const SCRIPT: &str = r#"
import json, os, sys, tempfile
req = json.loads(sys.stdin.readline())
p, m, out = req["params"], req["method"], {}
if m == "files/columns":
    out["columns"] = {n: {"pages": len(n), "who": {"text": "A\nB\u0007", "sort": 2}, "none": None, "other": 1} for n in p["names"]}
    out["columns"]["../out"] = {"pages": 1}
elif m == "thumbnail/render":
    d = os.path.join(tempfile.gettempdir(), "ferret-plugin-frames")
    os.makedirs(d, exist_ok=True)
    f = os.path.join(d, "api5-%d.png" % os.getpid())
    open(f, "w").close()
    out["frames"] = [{"path": "/etc/passwd" if "bad" in p["path"] else f, "width": p["size"]}]
elif m == "text/extract":
    out["text"] = "said by " + os.path.basename(p["path"])
elif m == "convert/run":
    if p["to"] == "txt":
        open(p["out"], "w").write("new")
elif m == "place/list":
    names = ["a", "..", "x/y", "", "a", "b\n"]
    out["items"] = [{"name": n, "folder": n == "a", "size": 3, "modified": 5} for n in names]
elif m == "place/get":
    open(p["out"], "w").write(p["path"])
else:
    out["message"] = m
    if m == "place/delete":
        out = None
r = {"result": out} if out is not None else {"error": {"code": 1, "message": "not empty"}}
print(json.dumps({"jsonrpc": "2.0", "id": 1, **r}))
"#;

const HEAD: &str = "id = \"p\"\nname = \"P\"\nversion = \"1\"\ncommand = [\"python3\", \"main.py\"]\n";
const REST: &str = r#"
thumbnails = ["bad", "doc"]
text = ["doc", "tar.gz"]

[[columns]]
id = "pages"
title = "Pages"
titles = { es = "Páginas" }
extensions = ["doc"]
right = true

[[places]]
id = "box"
title = "Box"
writes = true

[[converters]]
from = ["doc", "txt"]
to = ["txt", "html"]
"#;

fn plugin(dir: &Path, api: u32, rest: &str) -> Result<Plugin, String> {
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(dir.join("plugin.api5.toml"), format!("api = {api}\n{HEAD}{rest}")).unwrap();
    Plugin::load(dir).map_err(|e| e.to_string())
}

#[test]
fn it_says_more_of_the_files() {
    let tmp = tempfile::tempdir().unwrap();
    let p = plugin(tmp.path(), 5, REST).unwrap();
    let m = &p.manifest;
    assert_eq!(m.columns[0].title_in("es"), "Páginas");
    assert!(m.columns[0].takes("A.DOC") && !m.columns[0].takes("doc") && !m.columns[0].takes(".doc"));
    assert!(m.draws("x.doc") && m.reads("x.tar.gz") && !m.reads("x.gz"));
    assert_eq!(m.turns_into("x.doc").into_iter().collect::<Vec<_>>(), ["html", "txt"]);
    assert_eq!(m.turns_into("x.txt").into_iter().collect::<Vec<_>>(), ["html"]);

    let names = ["one.doc".to_owned()];
    let ids = ["pages", "who", "none"].map(String::from);
    let found = p.columns_of(tmp.path(), &names, &ids, T, &mut |_| true).unwrap();
    assert_eq!(found.len(), 1, "only what was asked");
    let of = &found["one.doc"];
    assert_eq!(
        of["pages"],
        Value {
            text: "7".into(),
            number: Some(7.0)
        }
    );
    assert_eq!(
        of["who"],
        Value {
            text: "A B".into(),
            number: Some(2.0)
        }
    );
    assert_eq!((&of["none"], of.len()), (&Value::default(), 3));

    let doc = tmp.path().join("one.doc");
    assert_eq!(p.thumbnail(&doc, 128, T).unwrap().width, 128);
    assert!(
        p.thumbnail(&tmp.path().join("x.bad"), 128, T).is_err(),
        "not one of its files"
    );
    assert_eq!(p.text_of(&doc, T, &mut |_| true).unwrap(), "said by one.doc");
    let scratch = p.scratch().unwrap();
    let new = scratch.path().join("one.txt");
    p.convert(&doc, "txt", &new, T, &mut |_| true).unwrap();
    assert_eq!(fs::read_to_string(&new).unwrap(), "new");
    let never = scratch.path().join("one.html");
    assert!(p.convert(&doc, "html", &never, T, &mut |_| true).is_err());
    drop(scratch);
    assert!(!new.exists(), "nothing stays");
}

#[test]
fn a_place_cannot_give_names_that_go_elsewhere() {
    let tmp = tempfile::tempdir().unwrap();
    let p = plugin(tmp.path(), 5, REST).unwrap();
    let items = p.place_list("box", "", T).unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].name == "a" && items[0].folder && items[0].modified == Some(5));
    let out = tmp.path().join("got");
    p.place_get("box", "a/b", &out, T, &mut |_| true).unwrap();
    assert_eq!(fs::read_to_string(&out).unwrap(), "a/b");
    p.place_put("box", &out, "a/c", T, &mut |_| true).unwrap();
    p.place_change("box", &PlaceChange::Folder("n".into()), T).unwrap();
    let rename = |name: &str| p.place_change("box", &PlaceChange::Rename("a".into(), name.into()), T);
    assert!(rename("b").is_ok() && rename("../b").is_err());
    let e = p.place_change("box", &PlaceChange::Delete("a".into()), T).unwrap_err();
    assert!(e.to_string().contains("not empty"));
}

#[test]
fn what_is_wrong_is_said_and_older_ferrets_have_theirs() {
    let tmp = tempfile::tempdir().unwrap();
    let error = |api, rest: &str| plugin(tmp.path(), api, rest).unwrap_err();
    assert!(error(4, REST).contains("needs api = 5"));
    assert!(error(5, "[[converters]]\nfrom = [\"a\"]\nto = [\"../b\"]\n").contains("converter"));
    let twice = "[[places]]\nid = \"a\"\ntitle = \"A\"\n";
    assert!(error(5, &twice.repeat(2)).contains("place ids"));
    // One that asks for something of the future leaves the place to the one before.
    fs::write(tmp.path().join("plugin.api4.toml"), format!("api = 4\n{HEAD}")).unwrap();
    let p = plugin(tmp.path(), 5, "requires = [\"of-the-future\"]\n").unwrap();
    assert_eq!(p.manifest.api, 4);
    fs::remove_file(tmp.path().join("plugin.api4.toml")).unwrap();
    assert!(error(5, "requires = [\"of-the-future\"]\n").contains("of-the-future"));
}
