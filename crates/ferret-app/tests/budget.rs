//! Time to the first folder and memory, in release:
//! `cargo test --release -p ferret-app --test budget -- --ignored --nocapture`
#![allow(clippy::unwrap_used)]
use std::fs;
use std::time::{Duration, Instant};

use crisol::egui;
use egui_kittest::Harness;
use ferret_app::App;

const FILES: usize = 100_000;

/// Memory in use now, in MiB (Linux).
fn memory() -> Option<u64> {
    let text = fs::read_to_string("/proc/self/status").ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
    Some(line.split_whitespace().next()?.parse::<u64>().ok()? / 1024)
}

/// From nothing to the first picture of the window.
fn starts() -> Duration {
    let tmp = tempfile::tempdir().unwrap();
    let (root, cfg) = (tmp.path().to_path_buf(), tmp.path().join("cfg"));
    let start = Instant::now();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    h.step();
    start.elapsed()
}

#[test]
#[ignore = "timing: meant for a release build"]
fn start_scroll_and_memory() {
    // The first one also reads the fonts. The best of the rest is what Ferret itself takes, even
    // when the machine is busy. The window of the system and the graphics card are not in it.
    let cold = starts();
    let warm = (0..4).map(|_| starts()).min().unwrap_or_default();
    println!("first start {cold:?}, the next {warm:?}");
    assert!(cold < Duration::from_millis(500), "first start: {cold:?}");
    assert!(warm < Duration::from_millis(120), "start: {warm:?}");
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir(&root).unwrap();
    for i in 0..FILES {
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
    while h.state().tab().visible.len() < FILES {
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
    println!("first frame {first:?}, 100k files {ready:?}, frame {frame:?}, memory +{grown:?} MiB");
    assert!(first < Duration::from_secs(1), "first frame: {first:?}");
    assert!(ready < Duration::from_secs(5), "100k files: {ready:?}");
    assert!(frame < Duration::from_millis(25), "a frame: {frame:?}");
    assert!(grown.is_none_or(|m| m < 250), "memory: +{grown:?} MiB");
}

/// A folder of 100,000 files that never stops changing is scrolled without jumps.
#[test]
#[ignore = "timing: meant for a release build"]
fn a_big_folder_that_never_stops_changing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir(&root).unwrap();
    for i in 0..FILES {
        fs::write(root.join(format!("file {i}.txt")), "").unwrap();
    }
    let (cfg, dir) = (tmp.path().join("cfg"), root.clone());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    while h.state().tab().visible.len() < FILES || h.state().tab().is_busy() {
        h.step();
    }
    let middle = root.join("file 50000.txt");
    let row = h.state().tab().row_of(&middle);
    let tab = h.state_mut().tab_mut();
    tab.selected = [middle.clone()].into();
    (tab.cursor, tab.scroll_to_cursor) = (row, true);
    for _ in 0..5 {
        h.step();
    }
    let at = |h: &Harness<'_, App>| {
        let tab = h.state().tab();
        tab.row_of(&middle).unwrap() as isize - tab.top_line as isize
    };
    let place = at(&h);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (over, to) = (stop.clone(), root.clone());
    let writer = std::thread::spawn(move || {
        let mut n = 0;
        while !over.load(std::sync::atomic::Ordering::Relaxed) {
            // They come above what is being looked at.
            fs::write(to.join(format!("a new {n}.txt")), "x").unwrap();
            n += 1;
            std::thread::sleep(Duration::from_millis(3));
        }
        n
    });
    let (start, mut worst, mut frames) = (Instant::now(), Duration::ZERO, 0);
    while start.elapsed() < Duration::from_secs(8) {
        let frame = Instant::now();
        h.step();
        worst = worst.max(frame.elapsed());
        frames += 1;
        assert_eq!(at(&h), place, "the list jumped");
        std::thread::sleep(Duration::from_millis(4));
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let written = writer.join().unwrap();
    let shown = h.state().tab().visible.len() - FILES;
    println!("{written} files came, {shown} shown; {frames} frames, the worst {worst:?}");
    assert!(shown * 2 > written, "it is not up to date");
    assert!(worst < Duration::from_millis(100), "a frame: {worst:?}");
}
