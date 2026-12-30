//! Screenshots of the copier while a real copy runs. `TOUR_OUT=dir`, `COPY_DIR` = a folder
//! on a real disk (not tmpfs) with room for ~2 GB.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use ferret_app::App;

fn settle(h: &mut Harness<'_, App>, ms: u64) {
    for _ in 0..(ms / 20).max(1) {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn shot(h: &mut Harness<'_, App>, out: &std::path::Path, name: &str) {
    settle(h, 200);
    h.render()
        .expect("render")
        .save(out.join(format!("{name}.png")))
        .unwrap();
    let c = h.state().copies.first();
    if let Some(c) = c {
        let p = c.progress;
        println!(
            "{name}: {:.1}% speed={} avg={} eta={:?}",
            p.fraction() * 100.0,
            ferret_core::format::speed(p.speed),
            ferret_core::format::speed(p.average),
            p.eta
        );
    }
}

#[test]
#[ignore = "visual; writes PNGs and ~2 GB of data"]
fn copier_tour() {
    let out = PathBuf::from(std::env::var("TOUR_OUT").unwrap());
    fs::create_dir_all(&out).unwrap();
    let base = PathBuf::from(std::env::var("COPY_DIR").unwrap());
    let work = tempfile::tempdir_in(&base).unwrap();
    let src = work.path().join("src");
    let dst = work.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();
    let chunk = vec![7u8; 1 << 20];
    for (name, mb) in [("movie.mkv", 900), ("backup.tar", 300)] {
        let mut f = fs::File::create(src.join(name)).unwrap();
        for _ in 0..mb {
            f.write_all(&chunk).unwrap();
        }
    }
    for i in 0..40 {
        fs::write(src.join(format!("photo_{i:02}.jpg")), vec![1u8; 200_000]).unwrap();
    }
    // A conflict waiting in the target.
    fs::write(dst.join("photo_05.jpg"), "old").unwrap();
    let cfg = work.path().join("cfg");
    let dir = src.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h, 300);
    let sources: Vec<PathBuf> = fs::read_dir(&src).unwrap().map(|e| e.unwrap().path()).collect();
    h.state_mut().start_copy(ferret_copy::Op::Copy, sources, dst.clone());
    for i in 0..6 {
        settle(&mut h, 500);
        let c = &h.state().copies[0];
        println!(
            "t={}ms speed={} done={}",
            (i + 1) * 500,
            ferret_core::format::speed(c.progress.speed),
            c.progress.done_bytes
        );
        if c.conflict.is_some() {
            break;
        }
    }
    shot(&mut h, &out, "c1-running");
    settle(&mut h, 1500);
    shot(&mut h, &out, "c2-running-later");
    // Hide it: where does it go?
    h.state_mut().copies[0].hidden = true;
    shot(&mut h, &out, "c3-hidden");
    h.state_mut().copies[0].hidden = false;
    // Wait for the conflict or the end.
    for _ in 0..600 {
        settle(&mut h, 100);
        let c = &h.state().copies[0];
        if c.conflict.is_some() || c.finished() {
            break;
        }
    }
    shot(&mut h, &out, "c4-conflict");
    let ok = h.state().copies.first().is_some_and(|c| c.conflict.is_some());
    if ok {
        let c = &mut h.state_mut().copies[0];
        c.apply_all = true;
        c.resolve_for_test(ferret_copy::Resolution::Skip);
    }
    for _ in 0..600 {
        settle(&mut h, 100);
        if h.state().copies.first().is_none_or(|c| c.finished()) {
            break;
        }
    }
    shot(&mut h, &out, "c5-finished");
}

/// A conflict with the two pictures, and a copy that waits for it: `TOUR_OUT=dir`.
#[test]
#[ignore = "visual; writes PNGs"]
fn conflict_and_queue() {
    let out = PathBuf::from(std::env::var("TOUR_OUT").unwrap());
    fs::create_dir_all(&out).unwrap();
    let work = tempfile::tempdir().unwrap();
    let (src, dst, other) = (
        work.path().join("src"),
        work.path().join("dst"),
        work.path().join("other"),
    );
    for (dir, color) in [(&src, [220, 120, 40]), (&dst, [40, 120, 220]), (&other, [0, 0, 0])] {
        fs::create_dir_all(dir).unwrap();
        let picture = image::RgbImage::from_fn(640, 400, |x, y| {
            image::Rgb(color.map(|c: u8| c.saturating_add(((x / 40 + y / 40) % 2 * 30) as u8)))
        });
        picture.save(dir.join("holidays.png")).unwrap();
    }
    fs::remove_file(other.join("holidays.png")).unwrap();
    let (cfg, dir) = (work.path().join("cfg"), src.clone());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h, 1500);
    h.state_mut().settings.copy.turns = ferret_core::settings::Turns::Always;
    let sources = vec![src.join("holidays.png")];
    h.state_mut().start_copy(ferret_copy::Op::Copy, sources.clone(), dst);
    h.state_mut().start_copy(ferret_copy::Op::Copy, sources, other);
    settle(&mut h, 1500);
    h.state_mut().copies[1].hidden = true;
    shot(&mut h, &out, "c6-conflict-pictures");
    h.state_mut().copies[0].hidden = true;
    h.state_mut().copies[1].hidden = false;
    shot(&mut h, &out, "c7-waiting");
}
