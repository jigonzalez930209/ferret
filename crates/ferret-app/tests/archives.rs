//! Archives in the app: browse like a folder, open entries, extract, compress, test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::archive_ui::ArchiveAction;
use ferret_app::commands::Command;
use ferret_app::tab::Location;
use ferret_core::archive::{self, CompressOptions, Format};
use ferret_core::worker::Cancel;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..25 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn setup() -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    let src = tmp.path().join("project");
    fs::create_dir_all(src.join("docs")).unwrap();
    fs::write(src.join("readme.md"), "# hello").unwrap();
    fs::write(src.join("docs/guide.txt"), "guide").unwrap();
    fs::create_dir_all(&root).unwrap();
    archive::compress(
        &[src],
        &root.join("project.zip"),
        &CompressOptions::default(),
        &Cancel::new(),
        &mut |_, _| {},
    )
    .unwrap();
    fs::write(root.join("notes.txt"), "n").unwrap();
    let dir = root.clone();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    (tmp, root, h)
}

#[test]
fn double_click_enters_the_archive_and_backspace_leaves() {
    let (_tmp, root, mut h) = setup();
    h.get_by_label("project.zip").click();
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    let zip = root.join("project.zip");
    assert_eq!(h.state().tab().location, Location::Archive(zip.clone(), String::new()));
    assert!(h.query_by_label("project").is_some(), "top folder listed");
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Open(zip.join("project")));
    settle(&mut h);
    assert_eq!(
        h.state().tab().location,
        Location::Archive(zip.clone(), "project".into())
    );
    let names: Vec<String> = h.state().tab().entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, ["docs", "readme.md"]);
    // Up twice: back to the archive top, then to its folder with the archive selected.
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowUp);
    settle(&mut h);
    assert_eq!(h.state().tab().location, Location::Archive(zip.clone(), String::new()));
    h.key_press_modifiers(Modifiers::ALT, Key::ArrowUp);
    settle(&mut h);
    assert_eq!(h.state().tab().location, Location::Dir(root.clone()));
    assert!(
        h.state().tab().selected.contains(&zip),
        "the archive is selected on the way out"
    );
}

#[test]
fn inside_an_archive_everything_is_read_only() {
    let (_tmp, root, mut h) = setup();
    let zip = root.join("project.zip");
    h.state_mut().navigate(Location::Archive(zip.clone(), "project".into()));
    settle(&mut h);
    h.get_by_label("readme.md").click();
    settle(&mut h);
    h.key_press(Key::Delete);
    settle(&mut h);
    h.key_press(Key::F2);
    settle(&mut h);
    assert!(h.state().tab().rename.is_none());
    assert!(zip.exists());
    // Opening a file extracts it to a temporary folder first.
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Open(zip.join("project/readme.md")));
    assert_eq!(
        h.state().last_archive_action,
        Some(ArchiveAction::OpenEntry {
            archive: zip.clone(),
            inner: "project/readme.md".into()
        })
    );
    // Extract Here on the selection goes next to the archive.
    h.state_mut().handle(&ctx, Command::ExtractHere);
    match h.state().last_archive_action.clone() {
        Some(ArchiveAction::Extract { archive, only, dest }) => {
            assert_eq!(archive, zip);
            assert_eq!(only, Some(vec!["project/readme.md".to_owned()]));
            assert_eq!(dest, root.join("project"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn compress_dialog_validates_and_starts() {
    let (_tmp, root, mut h) = setup();
    h.get_by_label("notes.txt").click();
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::CompressTo);
    settle(&mut h);
    assert!(h.state().archives.compress.is_some());
    h.get_by_label("TAR.GZ").click();
    settle(&mut h);
    h.state_mut().archives.compress.as_mut().unwrap().name = "a/b".into();
    h.get_all_by_label("Compress").last().unwrap().click();
    settle(&mut h);
    assert!(
        h.state().archives.compress.as_ref().unwrap().error.is_some(),
        "slashes refused"
    );
    h.state_mut().archives.compress.as_mut().unwrap().name = "bundle".into();
    h.get_all_by_label("Compress").last().unwrap().click();
    settle(&mut h);
    assert!(h.state().archives.compress.is_none());
    assert_eq!(h.state().last_compress, Some(root.join("bundle.tar.gz")));
    assert_eq!(archive::detect(&root.join("bundle.tar.gz")), Some(Format::TarGz));
}

#[test]
#[ignore = "visual; writes PNGs to TOUR_OUT"]
fn archive_screens() {
    let out = PathBuf::from(std::env::var("TOUR_OUT").unwrap());
    fs::create_dir_all(&out).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    let src = tmp.path().join("project");
    fs::create_dir_all(src.join("docs")).unwrap();
    fs::write(src.join("readme.md"), "# Hello\n\nInside a zip.").unwrap();
    fs::write(src.join("docs/guide.txt"), "guide ".repeat(200)).unwrap();
    fs::create_dir_all(&root).unwrap();
    archive::compress(
        &[src],
        &root.join("project.zip"),
        &CompressOptions::default(),
        &Cancel::new(),
        &mut |_, _| {},
    )
    .unwrap();
    let dir = root.clone();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    h.state_mut()
        .navigate(Location::Archive(root.join("project.zip"), "project".into()));
    settle(&mut h);
    h.get_by_label("readme.md").click();
    settle(&mut h);
    std::thread::sleep(Duration::from_millis(300));
    settle(&mut h);
    h.render().unwrap().save(out.join("a1-inside-zip.png")).unwrap();
    h.state_mut().navigate(Location::Dir(root.clone()));
    settle(&mut h);
    h.get_by_label("project.zip").click();
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::CompressTo);
    settle(&mut h);
    h.render().unwrap().save(out.join("a2-compress.png")).unwrap();
}
