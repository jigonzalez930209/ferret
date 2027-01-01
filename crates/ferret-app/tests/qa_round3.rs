//! What the third round of QA found, in the real app: the player, hidden files, the
//! details panel, Clean Up and the New button.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::time::Duration;

use crisol::egui::{self, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn wait(h: &mut Harness<'_, App>, mut done: impl FnMut(&App) -> bool) {
    for _ in 0..400 {
        if done(h.state()) {
            return;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out");
}

fn select(h: &mut Harness<'_, App>, name: &str) {
    h.get_all_by_label(name).next().unwrap().click();
    settle(h);
}

fn ffmpeg(args: &[&str], out: &Path) -> bool {
    let made = Process::new("ffmpeg")
        .args(["-v", "error"])
        .args(args)
        .arg(out)
        .status();
    made.is_ok_and(|s| s.success())
}

/// A shortcut to `C:\Guides\start.html`, as Windows writes them.
fn shortcut() -> Vec<u8> {
    let target = b"C:\\Guides\\start.html\0";
    let mut out = vec![0u8; 0x4c];
    out[0] = 0x4c;
    out[0x14] = 2;
    let end = 0x1c + target.len() as u32;
    for n in [end, 0x1c, 1, 0, 0x1c, 0, end - 1] {
        out.extend(n.to_le_bytes());
    }
    out.extend(target);
    out
}

fn setup(wgpu: bool) -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(root.join("private")).unwrap();
    fs::write(root.join("private/diary.txt"), "dear diary").unwrap();
    fs::write(root.join("seen.txt"), "seen").unwrap();
    fs::write(root.join("Guide.lnk"), shortcut()).unwrap();
    let mut ini = vec![0xff, 0xfe];
    ini.extend(
        "[.ShellClassInfo]\r\nIconResource=a.dll,-183\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes),
    );
    fs::write(root.join("desktop.ini"), ini).unwrap();
    image::RgbaImage::from_pixel(300, 200, image::Rgba([200, 90, 40, 255]))
        .save(root.join("photo.png"))
        .unwrap();
    if ferret_core::media::has_tool("ffmpeg") {
        let video = [
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=20:size=640x270:rate=10",
            "-pix_fmt",
            "yuv420p",
        ];
        assert!(ffmpeg(&video, &root.join("film.mp4")));
        let sound = ["-f", "lavfi", "-i", "sine=duration=20", "-metadata", "title=Una nota"];
        assert!(ffmpeg(&sound, &root.join("song.flac")));
    }
    let dir = root.clone();
    let cfg = tmp.path().join("cfg");
    if std::env::var_os("SHOT_LIGHT").is_some() {
        fs::create_dir_all(&cfg).unwrap();
        fs::write(
            cfg.join("settings.toml"),
            "theme = \"github-light\"\npreview_width = 400\n",
        )
        .unwrap();
    }
    let mut builder = Harness::builder().with_size(egui::vec2(1400.0, 900.0));
    if wgpu {
        builder = builder.wgpu();
    }
    let mut h = builder.build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    h.state_mut().settings.volume = 0;
    settle(&mut h);
    (tmp, root, h)
}

fn plays(file: &str) -> bool {
    ferret_core::player::can_play(Path::new(file)).is_ok()
}

#[test]
fn files_are_hidden_in_ferret_and_shown_again() {
    let (_tmp, root, mut h) = setup(false);
    let ctx = h.ctx.clone();
    let private = root.join("private");
    select(&mut h, "private");
    h.state_mut().handle(&ctx, Command::HideSelection);
    settle(&mut h);
    assert!(h.query_by_label("private").is_none());
    assert!(private.is_dir(), "nothing changes on the disk");
    // Nor does a search find what is inside.
    h.state_mut().handle(&ctx, Command::ToggleHidden);
    settle(&mut h);
    assert!(h.query_by_label("private").is_some());
    let entry = h
        .state()
        .tab()
        .entries
        .iter()
        .find(|e| e.path == private)
        .cloned()
        .unwrap();
    assert!(entry.hidden);
    // It stays hidden with another name, and stops when asked.
    let moved = root.join("secret");
    fs::rename(&private, &moved).unwrap();
    ferret_core::hidden::follow_move(&mut h.state_mut().settings.hidden_items, &private, &moved);
    assert!(h.state().settings.hidden_items.contains(&moved));
    h.state_mut().handle(&ctx, Command::SetHidden(vec![moved], false));
    h.state_mut().handle(&ctx, Command::ToggleHidden);
    settle(&mut h);
    assert!(h.query_by_label("secret").is_some());
}

#[test]
fn sound_video_and_pictures_open_in_ferret() {
    let (_tmp, root, mut h) = setup(false);
    // Also with the previewer closed.
    h.state_mut().settings.show_preview = false;
    settle(&mut h);
    let mut files = vec!["photo.png"];
    if plays("film.mp4") {
        files.extend(["film.mp4", "song.flac"]);
    }
    for file in files {
        select(&mut h, file);
        h.key_press(Key::Enter);
        settle(&mut h);
        assert!(h.state().image_lightbox_active(), "{file}");
        assert_eq!(h.state().preview.path.as_deref(), Some(root.join(file).as_path()));
        if file != "photo.png" {
            assert!(h.state().playback.is_playing(), "{file}");
            assert!(h.query_by_label("Position").is_some() && h.query_by_label("Volume").is_some());
            h.key_press(Key::Space);
            settle(&mut h);
            assert!(!h.state().playback.is_playing(), "Space pauses");
            assert!(h.state().preview.lightbox_open);
            h.key_press(Key::Space);
            settle(&mut h);
        }
        h.key_press(Key::Escape);
        settle(&mut h);
        assert!(!h.state().preview.lightbox_open && !h.state().playback.is_playing());
    }
    assert!(!h.state().opens_here(&root.join("seen.txt")));
    h.state_mut().settings.open_media_here = false;
    assert!(!h.state().opens_here(&root.join("photo.png")));
}

#[test]
fn escape_pauses_the_video_of_the_previewer() {
    let (_tmp, root, mut h) = setup(false);
    if !plays("film.mp4") {
        return;
    }
    let film = root.join("film.mp4");
    select(&mut h, "film.mp4");
    wait(&mut h, |a| a.preview.loaded.is_some());
    settle(&mut h);
    assert!(h.query_by_label("Picture").is_some(), "its preview");
    h.state_mut().toggle_play(&film);
    wait(&mut h, |a| a.playback.picture_of(&film).is_some());
    settle(&mut h);
    assert!(h.query_by_label("Picture").is_none(), "only the video is seen");
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(!h.state().playback.is_playing());
    assert!(h.query_by_label("Play").is_some());
}

#[test]
fn the_panel_speaks_to_people() {
    let (_tmp, _root, mut h) = setup(false);
    select(&mut h, "Guide.lnk");
    assert!(h.query_by_label_contains("Shortcut · ").is_some());
    assert!(h.query_by_label("C:\\Guides\\start.html").is_some());
    for noise in ["x-ms-shortcut", "0000000", "rw-", "Permissions", "Checksums"] {
        assert!(h.query_by_label_contains(noise).is_none(), "{noise}");
    }
    select(&mut h, "desktop.ini");
    assert!(
        h.query_by_label_contains("IconResource=a.dll").is_some(),
        "UTF-16 is text"
    );
    assert!(h.query_by_label("Settings › Plugins").is_some());
    let size = ferret_core::format::size(92);
    assert!(
        h.query_all_by_label_contains(&size).count() <= 2,
        "once here, once in the list"
    );
}

#[test]
fn clean_up_is_offered_only_when_turned_on() {
    let (_tmp, _root, mut h) = setup(false);
    let has = |h: &Harness<'_, App>| format!("{:?}", h.state().file_menu().entries).contains("Clean Up");
    assert!(!has(&h));
    h.state_mut().settings.cleanup_tools = true;
    assert!(has(&h));
}

/// `SHOT_OUT=/dir cargo test --test qa_round3 -- --ignored`.
#[test]
#[ignore]
fn screens() {
    let out = PathBuf::from(std::env::var("SHOT_OUT").unwrap_or_else(|_| "/tmp".into()));
    let (_tmp, root, mut h) = setup(true);
    if std::env::var_os("SHOT_ES").is_some() {
        ferret_core::i18n::set(ferret_core::i18n::Language::Spanish);
    }
    let ctx = h.ctx.clone();
    let shot = |h: &mut Harness<'_, App>, name: &str| {
        settle(h);
        h.render().unwrap().save(out.join(format!("{name}.png"))).unwrap();
    };
    for (file, name) in [("Guide.lnk", "lnk"), ("desktop.ini", "ini"), ("film.mp4", "film")] {
        select(&mut h, file);
        shot(&mut h, name);
    }
    h.state_mut().settings.volume = 60;
    h.state_mut().toggle_play(&root.join("film.mp4"));
    settle(&mut h);
    settle(&mut h);
    shot(&mut h, "film-playing");
    h.key_press(Key::Escape);
    for (file, name) in [("film.mp4", "film-full"), ("song.flac", "song-full")] {
        select(&mut h, file);
        h.key_press(Key::Enter);
        settle(&mut h);
        shot(&mut h, name);
        h.key_press(Key::Escape);
        settle(&mut h);
    }
    select(&mut h, "seen.txt");
    h.state_mut().handle(&ctx, Command::HideSelection);
    shot(&mut h, "hide");
    select(&mut h, "Guide.lnk");
    h.state_mut().handle(&ctx, Command::Details);
    shot(&mut h, "details");
}

#[test]
fn a_picture_of_another_folder_opens_in_ferret() {
    let (_tmp, root, mut h) = setup(false);
    let ctx = h.ctx.clone();
    let inside = root.join("private/inside.png");
    fs::copy(root.join("photo.png"), &inside).unwrap();
    // As the preview of a folder or the recent files of My PC ask for it.
    h.state_mut().handle(&ctx, Command::Open(inside.clone()));
    wait(&mut h, |app| app.image_lightbox_active());
    assert_eq!(h.state().preview.path.as_deref(), Some(inside.as_path()));
}

#[test]
fn a_video_shows_the_subtitle_beside_it_and_offers_its_sound_tracks() {
    let (_tmp, root, mut h) = setup(false);
    let film = root.join("film.mkv");
    let made = ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=320x240:d=20:r=10",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=d=20",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=d=20",
            "-map",
            "0",
            "-map",
            "1",
            "-map",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-metadata:s:a:0",
            "language=spa",
            "-metadata:s:a:1",
            "language=eng",
        ],
        &film,
    );
    if !made || ferret_core::player::can_play(&film).is_err() {
        return;
    }
    fs::write(
        root.join("film.es.srt"),
        "1\n00:00:00,000 --> 00:00:19,000\nHola mundo\n",
    )
    .unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Refresh);
    settle(&mut h);
    select(&mut h, "film.mkv");
    for _ in 0..200 {
        if h.query_by_label("Play").is_some() {
            break;
        }
        settle(&mut h);
    }
    h.get_by_label("Play").click();
    wait(&mut h, |app| app.playback.said() == Some("Hola mundo"));
    let tracks = h.state().playback.tracks();
    let sounds: Vec<&str> = tracks.sounds.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(sounds, ["spa", "eng"]);
    settle(&mut h);
    assert!(h.query_by_label("Audio track").is_some() && h.query_by_label("Subtitles").is_some());
    if let Ok(out) = std::env::var("FERRET_SHOTS") {
        let _ = h.render().map(|i| i.save(format!("{out}/subtitles.png")));
    }
}
