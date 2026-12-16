//! Pictures and video in the real app: lightbox browsing and slideshow, image quick
//! actions, video thumbnails and details, animated GIFs, gallery mode.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::time::Duration;

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::preview::Body;
use ferret_core::image_ops::ImageOp;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn wait(h: &mut Harness<'_, App>, mut done: impl FnMut(&App) -> bool) {
    for _ in 0..200 {
        if done(h.state()) {
            return;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out");
}

fn png(path: &Path, w: u32, h: u32, rgb: [u8; 3]) {
    image::RgbaImage::from_pixel(w, h, image::Rgba([rgb[0], rgb[1], rgb[2], 255]))
        .save(path)
        .unwrap();
}

fn setup() -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("photos");
    fs::create_dir_all(&root).unwrap();
    png(&root.join("a.png"), 300, 200, [200, 40, 40]);
    png(&root.join("b.png"), 120, 240, [40, 200, 40]);
    png(&root.join("c.png"), 64, 64, [40, 40, 200]);
    fs::write(root.join("notes.txt"), "not a picture").unwrap();
    let dir = root.clone();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    (tmp, root, h)
}

fn select(h: &mut Harness<'_, App>, name: &str) {
    h.get_all_by_label(name).next().unwrap().click();
    settle(h);
}

#[test]
fn lightbox_browses_pictures_and_runs_a_slideshow() {
    let (_tmp, root, mut h) = setup();
    select(&mut h, "a.png");
    h.key_press_modifiers(Modifiers::SHIFT, Key::Space);
    settle(&mut h);
    assert!(h.state().image_lightbox_active());
    assert!(h.query_by_label("1 / 3").is_some(), "counts only pictures");
    h.key_press(Key::ArrowRight);
    settle(&mut h);
    assert_eq!(h.state().preview.path.as_deref(), Some(root.join("b.png").as_path()));
    assert!(h.query_by_label("2 / 3").is_some());
    // Wraps around backwards, skipping the text file.
    h.key_press(Key::ArrowLeft);
    h.key_press(Key::ArrowLeft);
    settle(&mut h);
    assert_eq!(h.state().preview.path.as_deref(), Some(root.join("c.png").as_path()));
    // F toggles fill; the list underneath does not move with the keys.
    h.key_press(Key::F);
    settle(&mut h);
    assert!(h.state().lightbox.fill);
    // Slideshow advances by itself.
    h.state_mut().settings.slideshow_secs = 1;
    h.key_press(Key::S);
    let start = h.state().preview.path.clone();
    wait(&mut h, |a| a.preview.path != start);
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(!h.state().preview.lightbox_open);
    assert!(!h.state().lightbox.slideshow, "closing stops the slideshow");
}

#[test]
fn image_actions_rotate_resize_and_convert_the_selection() {
    let (_tmp, root, mut h) = setup();
    select(&mut h, "a.png");
    let b = root.join("b.png");
    h.state_mut().tab_mut().selected.insert(b.clone());
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::ImageOp(ImageOp::RotateRight));
    wait(&mut h, |a| a.image_jobs.is_empty());
    assert_eq!(image::image_dimensions(root.join("a.png")).unwrap(), (200, 300));
    assert_eq!(image::image_dimensions(&b).unwrap(), (240, 120));
    // Resize through its prompt.
    h.state_mut().handle(&ctx, Command::ResizeImages);
    settle(&mut h);
    h.state_mut().prompt.as_mut().unwrap().text = "100".into();
    h.state_mut().submit_prompt();
    wait(&mut h, |a| a.image_jobs.is_empty());
    assert_eq!(image::image_dimensions(root.join("a-100px.png")).unwrap(), (67, 100));
    // A bad format is refused with a message, then a good one converts.
    h.state_mut().handle(&ctx, Command::ConvertImages);
    h.state_mut().prompt.as_mut().unwrap().text = "xyz".into();
    h.state_mut().submit_prompt();
    assert!(h.state().prompt.as_ref().unwrap().error.is_some());
    h.state_mut().prompt.as_mut().unwrap().text = "JPEG".into();
    h.state_mut().submit_prompt();
    wait(&mut h, |a| a.image_jobs.is_empty());
    settle(&mut h);
    assert!(root.join("a.jpg").is_file() && root.join("b.jpg").is_file());
    assert!(h.query_by_label("a.jpg").is_some(), "the folder reloaded");
}

#[test]
fn animated_gif_plays_and_gallery_toggles() {
    let (_tmp, root, mut h) = setup();
    {
        let file = fs::File::create(root.join("spin.gif")).unwrap();
        let mut enc = image::codecs::gif::GifEncoder::new(file);
        let frames = (0..4).map(|i| {
            image::Frame::from_parts(
                image::RgbaImage::from_pixel(32, 32, image::Rgba([i * 60, 0, 0, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(100, 1),
            )
        });
        enc.encode_frames(frames).unwrap();
    }
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Refresh);
    settle(&mut h);
    select(&mut h, "spin.gif");
    match h.state().preview.loaded.as_ref().map(|l| &l.body) {
        Some(Ok(Body::Plugin { frames, .. })) => assert_eq!(frames.len(), 4),
        _ => panic!("an animated GIF plays its frames"),
    }
    h.state_mut().handle(&ctx, Command::ToggleGallery);
    settle(&mut h);
    assert!(h.state().settings.gallery);
    assert_eq!(h.state().tab().view, ferret_core::settings::ViewMode::Grid);
}

#[test]
fn video_gets_a_thumbnail_duration_and_details() {
    if !ferret_core::media::has_tool("ffmpeg") {
        return;
    }
    let (_tmp, root, mut h) = setup();
    let video = root.join("clip.mp4");
    assert!(
        Process::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=2:size=320x240:rate=10"
            ])
            .args(["-pix_fmt", "yuv420p"])
            .arg(&video)
            .status()
            .unwrap()
            .success()
    );
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Refresh);
    settle(&mut h);
    select(&mut h, "clip.mp4");
    wait(&mut h, |a| a.preview.loaded.is_some());
    let loaded = h.state().preview.loaded.clone().unwrap();
    assert!(matches!(
        loaded.body,
        Ok(Body::Core(ferret_core::preview::Preview::Image(_)))
    ));
    let media = loaded.media.expect("media details");
    assert!(media.to_text().contains("320 × 240"));
    assert!(h.query_by_label("Copy all").is_some());
    // The grid asks for its thumbnail, which carries the length.
    h.state_mut()
        .handle(&ctx, Command::SetView(ferret_core::settings::ViewMode::Grid));
    wait(&mut h, |a| a.thumbs.duration(&video).is_some());
}

/// Screenshots: `SHOT_OUT=/dir cargo test --test media -- --ignored`.
#[test]
#[ignore]
fn media_screens() {
    let out = PathBuf::from(std::env::var("SHOT_OUT").unwrap_or_else(|_| "/tmp".into()));
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("photos");
    fs::create_dir_all(&root).unwrap();
    for (i, c) in [[230, 120, 60], [60, 160, 230], [120, 200, 90], [200, 80, 160]]
        .iter()
        .enumerate()
    {
        let mut img = image::RgbaImage::new(640, 420);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let f = (x + y) as f32 / 1060.0;
            *p = image::Rgba([
                (c[0] as f32 * f) as u8,
                (c[1] as f32 * (1.0 - f * 0.5)) as u8,
                c[2],
                255,
            ]);
        }
        img.save(root.join(format!("photo-{i}.png"))).unwrap();
    }
    if ferret_core::media::has_tool("ffmpeg") {
        let _ = Process::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=duration=75:size=640x360:rate=5",
            ])
            .args(["-pix_fmt", "yuv420p"])
            .arg(root.join("holiday.mp4"))
            .status();
    }
    let dir = root.clone();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::ToggleGallery);
    for _ in 0..8 {
        settle(&mut h);
    }
    select(&mut h, "holiday.mp4");
    for _ in 0..6 {
        settle(&mut h);
    }
    h.render().unwrap().save(out.join("media-gallery.png")).unwrap();
    select(&mut h, "photo-1.png");
    h.key_press_modifiers(Modifiers::SHIFT, Key::Space);
    for _ in 0..4 {
        settle(&mut h);
    }
    h.render().unwrap().save(out.join("media-lightbox.png")).unwrap();
}
