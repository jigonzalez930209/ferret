//! The times that are published. `scripts/times.sh` runs it, in release, on a real disk.
#![allow(clippy::unwrap_used)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crisol::egui;
use egui_kittest::Harness;
use ferret_app::App;

fn base() -> PathBuf {
    std::env::var_os("FERRET_BENCH").map_or_else(std::env::temp_dir, PathBuf::from)
}

fn memory() -> Option<u64> {
    let text = fs::read_to_string("/proc/self/status").ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
    Some(line.split_whitespace().next()?.parse::<u64>().ok()? / 1024)
}

fn fill(folder: &Path, files: usize, bytes: usize) {
    fs::create_dir(folder).unwrap();
    for i in 0..files {
        fs::write(folder.join(format!("file {i}.txt")), vec![b'x'; bytes]).unwrap();
    }
}

#[test]
#[ignore = "timing: meant for a release build"]
fn opening() {
    for files in [1_000, 100_000, 1_000_000] {
        let tmp = tempfile::tempdir_in(base()).unwrap();
        let (root, cfg) = (tmp.path().join("files"), tmp.path().join("cfg"));
        fill(&root, files, 0);
        let start = Instant::now();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
        while h.state().tab().visible.len() < files {
            assert!(start.elapsed() < Duration::from_secs(120), "the folder never came");
            h.step();
        }
        h.step();
        let ready = start.elapsed();
        println!(
            "open {files} files | {ready:.2?} | {} MiB in all",
            memory().unwrap_or(0)
        );
    }
}

/// `XDG_DATA_HOME` has to be another one: what goes to the trash stays there.
#[test]
#[ignore = "timing: meant for a release build"]
fn deleting() {
    const FILES: usize = 20_000;
    let tmp = tempfile::tempdir_in(base()).unwrap();
    let root = tmp.path().join("files");
    let all = || -> Vec<PathBuf> { (0..FILES).map(|i| root.join(format!("file {i}.txt"))).collect() };
    fill(&root, FILES, 2000);
    let start = Instant::now();
    ferret_core::ops::delete_permanently(&all()).unwrap();
    println!("delete {FILES} files | {:.2?}", start.elapsed());
    if std::env::var_os("FERRET_BENCH_TRASH").is_some() {
        fs::remove_dir(&root).unwrap();
        fill(&root, FILES, 2000);
        let start = Instant::now();
        ferret_core::trash::put(&all()).unwrap();
        println!("trash {FILES} files | {:.2?}", start.elapsed());
    }
}
