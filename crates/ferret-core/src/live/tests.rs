use std::fs;

use super::*;
use crate::search::{Request, SearchMsg};
use crate::worker;

fn options() -> Options {
    Options {
        exclude: vec!["skip".into()],
        max_names: 3_000_000,
        contents: false,
    }
}

fn find(root: &Path, file: &Path, query: &str) -> (Vec<String>, Duration) {
    let (at, file, text) = (root.to_path_buf(), file.to_path_buf(), query.to_owned());
    let since = Instant::now();
    let job = worker::spawn("find", worker::noop_waker(), move |out, cancel| {
        let request = Request {
            root: &at,
            query: &text,
            show_hidden: false,
            gitignore: false,
            limit: 1000,
            label_of: Arc::new(|_| None),
        };
        crate::index::search(&at, &file, &options(), &request, out, cancel);
    });
    let mut names = Vec::new();
    let mut first = None;
    for msg in job.rx.iter() {
        if let SearchMsg::Found(found) = msg {
            first.get_or_insert_with(|| since.elapsed());
            names.extend(found.into_iter().map(|e| e.name));
        }
    }
    names.sort();
    (names, first.unwrap_or_else(|| since.elapsed()))
}

fn until(what: &str, right: impl Fn() -> bool) -> Duration {
    let since = Instant::now();
    while !right() {
        assert!(since.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
    since.elapsed()
}

#[test]
fn it_follows_what_comes_goes_and_changes_its_name() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, file) = (tmp.path().join("r"), tmp.path().join("index/x.names"));
    for d in ["a/b", "skip", "c"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    for f in ["a/note1", "a/b/note2", "skip/note3"] {
        fs::write(root.join(f), "").unwrap();
    }
    assert_eq!(find(&root, &file, "note").0, ["note1", "note2", "note3"]);
    assert!(!is_live(&file));
    keep(&root, &file, &options());
    until("live", || is_live(&file));
    let found = |query: &str| find(&root, &file, query).0;
    // Also what is left out of the index.
    assert_eq!(found("note"), ["note1", "note2", "note3"]);

    fs::write(root.join("c/Nóte4"), "").unwrap();
    let took = until("a new file", || found("note").len() == 4);
    assert!(took < Duration::from_secs(2), "{took:?}");
    // A folder that comes whole, and then what happens in it.
    fs::create_dir_all(tmp.path().join("out/deep")).unwrap();
    fs::write(tmp.path().join("out/deep/note5"), "").unwrap();
    fs::rename(tmp.path().join("out"), root.join("in")).unwrap();
    until("a folder that comes", || found("note5").len() == 1);
    fs::write(root.join("in/deep/note6"), "").unwrap();
    until("inside the one that came", || found("note6").len() == 1);
    // Two folders that change names between them.
    fs::rename(root.join("a"), root.join("t")).unwrap();
    fs::rename(root.join("in"), root.join("a")).unwrap();
    fs::rename(root.join("t"), root.join("in")).unwrap();
    let places = |name: &str| {
        let hits = nearest(&[(root.clone(), file.clone())], name, 9, &Cancel::new());
        hits.into_iter().map(|h| h.path).collect::<Vec<_>>()
    };
    until("swapped", || {
        places("note1") == [root.join("in/note1")] && places("note5") == [root.join("a/deep/note5")]
    });
    fs::write(root.join("in/b/note7"), "").unwrap();
    until("inside the swapped", || places("note7") == [root.join("in/b/note7")]);
    fs::remove_dir_all(root.join("a")).unwrap();
    until("gone", || {
        !found("note5").contains(&"note5".to_owned()) && !hold(&file).known().0.contains_key(Path::new("a"))
    });
    forget(&file);
    assert!(!is_live(&file));
}

#[test]
fn the_nearest_goes_first_and_mistakes_pass_when_there_is_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, file) = (tmp.path().join("r"), tmp.path().join("x.names"));
    for d in ["Facturas/2024", "old/mis facturas", "prefacturas"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    fs::write(root.join("Facturas/2024/Enero.pdf"), "").unwrap();
    find(&root, &file, "");
    let places = |text: &str| {
        let hits = nearest(&[(root.clone(), file.clone())], text, 9, &Cancel::new());
        hits.into_iter().map(|h| h.path).collect::<Vec<_>>()
    };
    let all = ["Facturas", "old/mis facturas", "prefacturas"].map(|p| root.join(p));
    assert_eq!(places("facturas"), all);
    assert_eq!(places("factruas").len(), 3);
    assert_eq!(places("fact enero"), [root.join("Facturas/2024/Enero.pdf")]);
    assert_eq!(find(&root, &file, "eneor").0, ["Enero.pdf"]);
    assert!(places("xyzzy").is_empty() && places(" ").is_empty());
}

/// `cargo test --release -p ferret-core --lib a_million -- --ignored --nocapture`
#[test]
#[ignore = "it makes a million names"]
fn a_million_names_answer_while_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, file) = (tmp.path().join("r"), tmp.path().join("x.names"));
    for a in 0..200 {
        for b in 0..50 {
            let dir = root.join(format!("Proyecto {a}/parte-{b}"));
            fs::create_dir_all(&dir).unwrap();
            for c in 0..100 {
                fs::write(dir.join(format!("Informe {a}-{b}-{c} revisión.txt")), "").unwrap();
            }
        }
    }
    let since = Instant::now();
    find(&root, &file, "");
    eprintln!("first reading {:?}", since.elapsed());
    keep(&root, &file, &options());
    until("live", || is_live(&file));
    for text in [
        "informe 199-49-99",
        "revision",
        "199-49-99",
        "infrome 199-49-99",
        "nothing-like-this",
    ] {
        let (names, took) = find(&root, &file, text);
        let since = Instant::now();
        let hits = nearest(&[(root.clone(), file.clone())], text, 30, &Cancel::new());
        eprintln!(
            "{text}: {} in {took:?}; the nearest {} in {:?}",
            names.len(),
            hits.len(),
            since.elapsed()
        );
    }
}
