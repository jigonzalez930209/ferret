//! How long folder sizes take, over a real tree and in release:
//! `FERRET_SPEED_ROOT=~/github cargo test --release -p ferret-core --test folder_sizes_speed -- --ignored --nocapture`
#![allow(clippy::unwrap_used)]
use std::path::PathBuf;
use std::time::Instant;

use ferret_core::dirsize::{Measure, SizeIndex};

#[test]
#[ignore = "timing: meant for a release build"]
fn folder_sizes_speed() {
    let Some(root) = std::env::var_os("FERRET_SPEED_ROOT").map(PathBuf::from) else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let index = SizeIndex::open(&tmp.path().join("sizes.redb"));
    let memory = SizeIndex::in_memory();
    let how = Measure {
        report_depth: 1,
        ..Measure::default()
    };
    // The first run fills the system's own cache of the disk.
    for (name, index) in [
        ("warm up", &memory),
        ("no index", &memory),
        ("new index", &index),
        ("known index", &index),
        ("known index", &index),
    ] {
        let start = Instant::now();
        let totals = index.measure(&root, how, &|| false, &mut |_| {}).unwrap();
        println!("{name}: {:?} {totals:?}", start.elapsed());
    }
}
