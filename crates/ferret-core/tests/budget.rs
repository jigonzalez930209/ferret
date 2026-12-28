//! What big folders may cost. Run in release: CI fails when something gets much slower.
//! `cargo test --release -p ferret-core --test budget -- --ignored --nocapture`
//!
//! The limits are several times what a slow CI machine needs, so only real regressions
//! (an extra read per file, something quadratic) break them.
#![allow(clippy::unwrap_used)]
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferret_core::entry::{self, SortDir, SortKey};
use ferret_core::search::{Request, SearchMsg};
use ferret_core::{index, search, worker};

const FILES: usize = 50_000;

fn timed<T>(what: &str, limit: Duration, run: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = run();
    let took = start.elapsed();
    println!("{what}: {took:?} (limit {limit:?})");
    assert!(took < limit, "{what} took {took:?}, over {limit:?}");
    out
}

fn find(root: &Path, file: Option<&Path>, query: &str) -> usize {
    let (root, file, query) = (root.to_path_buf(), file.map(Path::to_path_buf), query.to_owned());
    let job = worker::spawn("budget", worker::noop_waker(), move |out, cancel| {
        let request = Request {
            root: &root,
            query: &query,
            show_hidden: false,
            gitignore: false,
            limit: 5000,
            label_of: Arc::new(|_| None),
        };
        match &file {
            Some(file) => {
                let options = index::Options {
                    exclude: Vec::new(),
                    max_names: 1_000_000,
                    contents: false,
                };
                index::search(&root, file, &options, &request, out, cancel);
            }
            None => search::search(&request, out, cancel),
        }
    });
    let count = |m| if let SearchMsg::Found(f) = m { f.len() } else { 0 };
    job.rx.iter().map(count).sum()
}

#[test]
#[ignore = "timing: meant for a release build"]
fn big_folders_stay_fast() {
    let tmp = tempfile::tempdir().unwrap();
    let flat = tmp.path().join("flat");
    let tree = tmp.path().join("tree");
    fs::create_dir(&flat).unwrap();
    for i in 0..FILES {
        fs::write(flat.join(format!("file {i}.txt")), "").unwrap();
    }
    for i in 0..FILES / 50 {
        let dir = tree.join(format!("{}/{i}", i % 20));
        fs::create_dir_all(&dir).unwrap();
        for j in 0..50 {
            fs::write(dir.join(format!("note {i} {j}.md")), "").unwrap();
        }
    }
    let ms = Duration::from_millis;
    let mut list = timed("list 50k files", ms(4000), || entry::list_dir(&flat, false).unwrap());
    assert_eq!(list.len(), FILES);
    timed("sort 50k names", ms(1000), || {
        entry::sort_entries(&mut list, SortKey::Name, SortDir::Desc);
    });
    let hits = timed("filter 50k names", ms(200), || {
        entry::filter_entries(&list, "777").len()
    });
    assert!(hits > 50);
    assert_eq!(
        timed("search 50k files", ms(6000), || find(&tree, None, "\"note 7 \"")),
        50
    );
    let file = tmp.path().join("x.names");
    timed("index 50k files", ms(6000), || find(&tree, Some(&file), ""));
    assert_eq!(
        timed("search the index", ms(2000), || find(&tree, Some(&file), "\"note 7 \"")),
        50
    );
}
