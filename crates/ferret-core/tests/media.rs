//! Video frames and details through the real ffmpeg tools (skipped when missing).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::process::Command;

use ferret_core::media;

#[test]
fn video_frame_duration_and_streams() {
    if !media::has_tool("ffmpeg") || !media::has_tool("ffprobe") {
        eprintln!("ffmpeg not installed: skipped");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("clip.mp4");
    let ok = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=3:size=320x240:rate=10",
        ])
        .args(["-metadata", "title=Test clip", "-pix_fmt", "yuv420p"])
        .arg(&video)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    let (frame, duration) = media::thumbnail_any(&video, 128).unwrap();
    assert_eq!((frame.width, frame.height), (128, 96), "aspect kept");
    assert!((duration.unwrap() - 3.0).abs() < 0.2, "{duration:?}");
    let info = media::info(&video).unwrap();
    let text = info.to_text();
    assert!(text.contains("Size: 320 × 240"), "{text}");
    assert!(text.contains("Title: Test clip"), "{text}");
    assert!(text.contains("Frame rate: 10 fps"), "{text}");
}

#[test]
fn audio_details() {
    if !media::has_tool("ffmpeg") || !media::has_tool("ffprobe") {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let audio = tmp.path().join("tone.wav");
    assert!(
        Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
            .args(["-metadata", "artist=Ferret"])
            .arg(&audio)
            .status()
            .unwrap()
            .success()
    );
    let info = media::info(&audio).unwrap();
    assert!((info.duration.unwrap() - 2.0).abs() < 0.1);
    assert!(info.to_text().contains("Sample rate: 44100 Hz"), "{}", info.to_text());
}
