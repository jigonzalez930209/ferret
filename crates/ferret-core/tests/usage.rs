//! The usage report on a real folder tree.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::time::{Duration, SystemTime};

use ferret_core::usage::{self, Exclusions, FileKind, ScanOptions};
use ferret_core::worker::Cancel;

fn write(path: &std::path::Path, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![7u8; bytes]).unwrap();
}

#[test]
fn kinds_largest_old_exclusions_and_compare() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("work");
    write(&root.join("src/main.rs"), 1_000);
    write(&root.join("src/deep/a/b/c/lib.rs"), 2_000);
    write(&root.join("media/clip.mp4"), 50_000);
    write(&root.join("media/song.mp3"), 9_000);
    write(&root.join("big.iso"), 80_000);
    write(&root.join("node_modules/pkg/index.js"), 70_000);
    write(&root.join("notes.txt"), 300);
    // An old big file: last used two years ago.
    let old = root.join("media/old-backup.zip");
    write(&old, 40_000);
    let two_years = SystemTime::now() - Duration::from_secs(2 * 365 * 24 * 3600);
    let f = fs::File::options().write(true).open(&old).unwrap();
    f.set_times(fs::FileTimes::new().set_accessed(two_years).set_modified(two_years))
        .unwrap();

    let opts = ScanOptions {
        exclusions: Exclusions {
            patterns: vec!["node_modules".into(), "*.iso".into()],
            one_filesystem: true,
        },
        top: 3,
        old_after: Duration::from_secs(365 * 24 * 3600),
        old_min: 10_000,
    };
    let progress = |_f: u64, _b: u64| {};
    let r = usage::scan(&root, &opts, &Cancel::new(), &progress).unwrap();
    assert_eq!(r.files, 6, "node_modules and the ISO are excluded");
    assert_eq!(r.excluded, 2);
    assert_eq!(r.bytes, 1_000 + 2_000 + 50_000 + 9_000 + 300 + 40_000);
    assert_eq!(r.kinds[&FileKind::Code].bytes, 3_000);
    assert_eq!(r.kinds[&FileKind::Video].files, 1);
    assert_eq!(r.kinds[&FileKind::Archives].bytes, 40_000);
    let largest: Vec<u64> = r.largest.iter().map(|f| f.size).collect();
    assert_eq!(largest, [50_000, 40_000, 9_000]);
    assert_eq!(r.old.len(), 1);
    assert_eq!(r.old[0].path, old);
    assert_eq!(r.children["media"], 99_000);
    assert_eq!(r.children["src"], 3_000);

    // Snapshot, change things, compare.
    let snaps = tmp.path().join("snaps");
    usage::save_snapshot(&snaps, &r).unwrap();
    write(&root.join("src/more.rs"), 5_000);
    fs::remove_file(root.join("notes.txt")).unwrap();
    write(&root.join("new/thing.bin"), 1_234);
    let before = usage::load_snapshot(&snaps, &root).unwrap();
    let after = usage::scan(&root, &opts, &Cancel::new(), &progress).unwrap();
    let changes = usage::compare(&before, &after);
    let names: Vec<(&str, i64)> = changes.iter().map(|c| (c.name.as_str(), c.delta())).collect();
    assert_eq!(names, [("src", 5_000), ("new", 1_234), ("notes.txt", -300)]);

    let csv = usage::to_csv(&after);
    assert!(csv.contains("kind,Code,8000,3,,"), "{csv}");
    assert!(csv.lines().any(|l| l.starts_with("largest,") && l.contains("clip.mp4")));
    let json: serde_json::Value = serde_json::from_str(&usage::to_json(&after)).unwrap();
    assert_eq!(json["files"], 7);

    // A second hard link to a file is not counted twice.
    #[cfg(unix)]
    {
        fs::hard_link(root.join("media/clip.mp4"), root.join("clip-link.mp4")).unwrap();
        let linked = usage::scan(&root, &opts, &Cancel::new(), &progress).unwrap();
        assert_eq!(linked.bytes, after.bytes);
    }
    // Cancelled scans return nothing.
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(usage::scan(&root, &opts, &cancel, &progress).is_none());
}

/// Speed on a real folder: `SCAN_DIR=~/big cargo test --release --test usage -- --ignored --nocapture`.
#[test]
#[ignore]
fn scan_speed_real() {
    let Ok(dir) = std::env::var("SCAN_DIR") else { return };
    let start = std::time::Instant::now();
    let opts = ScanOptions::default();
    let r = usage::scan(std::path::Path::new(&dir), &opts, &Cancel::new(), &|_, _| {}).unwrap();
    eprintln!(
        "{} files, {} dirs, {} bytes, {} unreadable in {:?}",
        r.files,
        r.dirs,
        r.bytes,
        r.errors,
        start.elapsed()
    );
}
