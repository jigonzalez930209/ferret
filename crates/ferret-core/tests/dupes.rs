//! Duplicate detection correctness and the safety of keep rules.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ferret_core::dupes::{self, FindOptions, KeepRule, Resolve, Stage};
use ferret_core::worker::Cancel;

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn age(path: &Path, days: u64) {
    let t = SystemTime::now() - Duration::from_secs(days * 86_400);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

fn find(root: &Path) -> Vec<dupes::Group> {
    dupes::find(
        &[root.to_path_buf()],
        &FindOptions::default(),
        &Cancel::new(),
        &|_: Stage| {},
    )
    .unwrap()
}

#[test]
fn finds_exact_duplicates_only() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    // Same size, same first and last 64 KB, different middle: not duplicates.
    let mut almost = big.clone();
    almost[150_000] ^= 1;
    write(&r.join("a/photo.jpg"), &big);
    write(&r.join("b/photo copy.jpg"), &big);
    write(&r.join("c/deep/again.jpg"), &big);
    write(&r.join("almost.jpg"), &almost);
    write(&r.join("small1.txt"), b"hello");
    write(&r.join("small2.txt"), b"hello");
    write(&r.join("other.txt"), b"world");
    write(&r.join("empty1"), b"");
    write(&r.join("empty2"), b"");
    write(&r.join(".hidden/copy.jpg"), &big);
    let groups = find(r);
    assert_eq!(groups.len(), 2, "{groups:#?}");
    // Biggest waste first.
    assert_eq!(groups[0].size, 300_000);
    assert_eq!(groups[0].files.len(), 3, "hidden folders skipped, near-copy left out");
    assert_eq!(groups[0].reclaimable(), 600_000);
    assert_eq!(groups[1].files.len(), 2);
    assert!(groups[1].files[0].path.ends_with("small1.txt"));
}

#[cfg(unix)]
#[test]
fn hard_links_are_one_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    write(&r.join("one.bin"), &[9u8; 5000]);
    fs::hard_link(r.join("one.bin"), r.join("link.bin")).unwrap();
    assert!(find(r).is_empty(), "two names of one file are not duplicates");
    write(&r.join("two.bin"), &[9u8; 5000]);
    let groups = find(r);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].files.len(), 2);
    let linked = groups[0].files.iter().find(|f| !f.links.is_empty()).unwrap();
    assert_eq!(linked.links.len(), 1);
}

fn group_of(root: &Path) -> dupes::Group {
    find(root).into_iter().next().unwrap()
}

#[test]
fn keep_rules_always_keep_exactly_one() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let paths = [r.join("x/long/name/file.dat"), r.join("y.dat"), r.join("keep/z.dat")];
    for p in &paths {
        write(p, &[1u8; 999]);
    }
    age(&paths[0], 30);
    age(&paths[1], 1);
    age(&paths[2], 10);
    let g = group_of(r);
    let kept = |rule: KeepRule| g.files[dupes::keep_index(&g, &rule)].path.clone();
    assert_eq!(kept(KeepRule::Newest), paths[1]);
    assert_eq!(kept(KeepRule::Oldest), paths[0]);
    assert_eq!(kept(KeepRule::ShortestPath), paths[1]);
    assert_eq!(kept(KeepRule::InFolder(r.join("keep"))), paths[2]);
    // No copy in the folder: falls back to the newest, never to nothing.
    assert_eq!(kept(KeepRule::InFolder(PathBuf::from("/nowhere"))), paths[1]);
    for rule in [KeepRule::Newest, KeepRule::Oldest, KeepRule::ShortestPath] {
        assert!(dupes::keep_index(&g, &rule) < g.files.len());
    }
}

#[cfg(unix)]
#[test]
fn replacing_with_hard_links_keeps_content_and_frees_space() {
    use std::os::unix::fs::MetadataExt;
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    write(&r.join("keep.dat"), b"same content");
    write(&r.join("dup.dat"), b"same content");
    dupes::replace(&r.join("keep.dat"), &r.join("dup.dat"), Resolve::HardLink).unwrap();
    assert_eq!(fs::read(r.join("dup.dat")).unwrap(), b"same content");
    let (a, b) = (
        fs::metadata(r.join("keep.dat")).unwrap(),
        fs::metadata(r.join("dup.dat")).unwrap(),
    );
    assert_eq!(a.ino(), b.ino());
    assert!(dupes::replace(&r.join("keep.dat"), &r.join("keep.dat"), Resolve::HardLink).is_err());
    // A failing clone leaves the duplicate untouched (tmpfs cannot reflink).
    write(&r.join("dup2.dat"), b"same content");
    if dupes::replace(&r.join("keep.dat"), &r.join("dup2.dat"), Resolve::Reflink).is_err() {
        assert_eq!(fs::read(r.join("dup2.dat")).unwrap(), b"same content");
    }
    assert!(
        fs::read_dir(r)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().ends_with(".ferret-link"))
    );
}

#[test]
fn similar_pictures_group_by_look() {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let gradient = |w: u32, h: u32, flip: bool| {
        image::RgbImage::from_fn(w, h, |x, y| {
            let v = ((x * 255 / w) as u8).wrapping_add((y * 40 / h) as u8);
            let v = if flip { 255 - v } else { v };
            image::Rgb([v, v / 2, 255 - v])
        })
    };
    gradient(400, 300, false).save(r.join("a.png")).unwrap();
    gradient(200, 150, false).save(r.join("a-small.jpg")).unwrap();
    gradient(400, 300, true).save(r.join("other.png")).unwrap();
    let paths: Vec<PathBuf> = ["a.png", "a-small.jpg", "other.png"]
        .iter()
        .map(|n| r.join(n))
        .collect();
    let groups = dupes::similar_images(&paths, 6, &Cancel::new()).unwrap();
    assert_eq!(groups, vec![vec![r.join("a-small.jpg"), r.join("a.png")]]);
}

#[test]
fn cancelled_search_returns_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    write(&tmp.path().join("a"), b"x");
    let c = Cancel::new();
    c.cancel();
    assert!(dupes::find(&[tmp.path().to_path_buf()], &FindOptions::default(), &c, &|_| {}).is_none());
}
