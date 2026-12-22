//! Time to the first folder and memory, in release:
//! `cargo test --release -p ferret-app --test budget -- --ignored --nocapture`
#![allow(clippy::unwrap_used)]
use std::fs;
use std::time::{Duration, Instant};

use crisol::egui;
use egui_kittest::Harness;
use ferret_app::App;

/// Memory in use now, in MiB (Linux).
fn memory() -> Option<u64> {
    let text = fs::read_to_string("/proc/self/status").ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
    Some(line.split_whitespace().next()?.parse::<u64>().ok()? / 1024)
}

#[test]
#[ignore = "timing: meant for a release build"]
fn start_scroll_and_memory() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir(&root).unwrap();
    for i in 0..20_000 {
        fs::write(root.join(format!("file {i}.txt")), "").unwrap();
    }
    let cfg = tmp.path().join("cfg");
    let before = memory();
    let start = Instant::now();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    h.step();
    let first = start.elapsed();
    while h.state().tab().visible.len() < 20_000 {
        assert!(start.elapsed() < Duration::from_secs(10), "the folder never came");
        h.step();
    }
    let ready = start.elapsed();
    for _ in 0..20 {
        h.step();
    }
    let start = Instant::now();
    for _ in 0..100 {
        h.step();
    }
    let frame = start.elapsed() / 100;
    let grown = memory().zip(before).map(|(now, before)| now.saturating_sub(before));
    println!("first frame {first:?}, 20k files {ready:?}, frame {frame:?}, memory +{grown:?} MiB");
    assert!(first < Duration::from_secs(3), "first frame: {first:?}");
    assert!(ready < Duration::from_secs(5), "20k files: {ready:?}");
    assert!(frame < Duration::from_millis(25), "a frame: {frame:?}");
    assert!(grown.is_none_or(|m| m < 250), "memory: +{grown:?} MiB");
}
