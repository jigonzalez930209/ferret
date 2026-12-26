//! End-to-end headless UI tests covering all QA Round 2 fixes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::cleanup_ui::CleanupTab;
use ferret_app::commands::Command;
use ferret_app::preview::Body;
use ferret_app::updater::{DownloadHandle, DownloadProgress, UpdateAsset, UpdateManifest, UpdateState};
use ferret_core::preview::Preview;
use ferret_core::settings::ViewMode;
use ferret_plugins::PreviewBlock;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn setup() -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("note.txt"), "hello qa\n").unwrap();
    fs::write(
        root.join("notes.md"),
        "# Notes\n\nSee [Ferret](https://example.com) and https://docs.rs/ with ==highlighted==.\n",
    )
    .unwrap();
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
fn copy_path_button_and_shortcut_show_success_toast() {
    let (_tmp, _root, mut h) = setup();
    select(&mut h, "note.txt");
    h.get_by_label("Copy path").click();
    for _ in 0..5 {
        h.step();
    }
    assert!(
        h.query_by_label("Path copied").is_some(),
        "Copy path button must show confirmation toast"
    );

    // Trigger via command handler as well (Ctrl+Shift+C path).
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::CopyPath);
    for _ in 0..5 {
        h.step();
    }
    let toasts = h.query_all_by_label("Path copied").count();
    assert!(
        toasts >= 2,
        "expected confirmation toast from both Copy path button and CopyPath command, got {toasts}"
    );
}

#[test]
fn markdown_preview_renders_links_and_highlights_in_panel_and_lightbox() {
    let (_tmp, _root, mut h) = setup();
    select(&mut h, "notes.md");

    match h.state().preview.loaded.as_ref().map(|l| &l.body) {
        Some(Ok(Body::Plugin { blocks, .. })) => {
            let spans = blocks.iter().find_map(|b| match b {
                PreviewBlock::Paragraph { spans } => Some(spans),
                _ => None,
            });
            let spans = spans.expect("markdown paragraph block");
            assert!(
                spans
                    .iter()
                    .any(|s| s.text == "Ferret" && s.url.as_deref() == Some("https://example.com")),
                "expected clickable markdown link span"
            );
            assert!(
                spans
                    .iter()
                    .any(|s| s.text == "https://docs.rs/" && s.url.as_deref() == Some("https://docs.rs/")),
                "expected auto-linked bare URL span"
            );
            assert!(
                spans.iter().any(|s| s.text == "highlighted" && s.highlight),
                "expected highlighted span"
            );
        }
        Some(Ok(Body::Core(Preview::Text { lines, .. }))) => {
            let text: String = lines
                .iter()
                .map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                text.contains("[Ferret](https://example.com)"),
                "without the Markdown plugin the source is shown"
            );
        }
        _ => panic!("expected Markdown preview"),
    }

    assert!(h.query_by_label_contains("Ferret").is_some());
    assert!(h.query_by_label_contains("highlighted").is_some());

    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::TogglePreviewLightbox);
    settle(&mut h);
    assert!(h.state().preview.lightbox_open, "lightbox must open");
    assert!(
        h.query_all_by_label_contains("Ferret").count() >= 2,
        "clickable Ferret link must appear in both panel and lightbox"
    );
    assert!(
        h.query_all_by_label_contains("highlighted").count() >= 2,
        "highlighted text must appear in both panel and lightbox"
    );
}

#[test]
fn trash_cleanup_tab_opens_in_app() {
    let (_tmp, _root, mut h) = setup();
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Cleanup(CleanupTab::Trash));
    for _ in 0..5 {
        h.step();
    }
    assert!(h.state().cleanup.open, "cleanup dialog should open");
    assert_eq!(
        h.state().cleanup.tab,
        CleanupTab::Trash,
        "Trash tab must be active inside Ferret"
    );
}

#[test]
fn empty_grid_background_suppresses_pointing_hand_cursor() {
    let (_tmp, _root, mut h) = setup();
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::SetView(ViewMode::Grid));
    settle(&mut h);

    // Move pointer to empty grid space well below the 2 files.
    let empty_pos = egui::pos2(650.0, 720.0);
    h.hover_at(empty_pos);
    for _ in 0..4 {
        h.step();
    }
    let cursor = h.ctx.output(|o| o.cursor_icon);
    assert_eq!(
        cursor,
        egui::CursorIcon::Default,
        "empty grid background must not show pointing hand cursor"
    );
}

#[test]
fn update_dialog_shows_cached_download_and_retry_on_failure() {
    let (_tmp, _root, mut h) = setup();
    h.state_mut().update = Some(UpdateState::Failed(
        "The request timed out. Please check your internet connection and try again.".into(),
    ));
    for _ in 0..5 {
        h.step();
    }
    assert!(
        h.query_by_label("Retry").is_some(),
        "failed update dialog must offer a Retry button"
    );

    let progress = Arc::new(DownloadProgress::new(10 * 1024 * 1024));
    progress.set_downloaded(5 * 1024 * 1024);
    let (_tx, rx) = mpsc::channel();
    let manifest = UpdateManifest {
        version: "99.0.0".into(),
        notes: String::new(),
        channel: "stable".into(),
        assets: vec![UpdateAsset {
            name: format!(
                "ferret-rs-99.0.0-{}-{}.{}",
                std::env::consts::OS,
                if std::env::consts::ARCH == "aarch64" {
                    "aarch64"
                } else {
                    "x86_64"
                },
                if cfg!(target_os = "windows") { "zip" } else { "tar.gz" }
            ),
            url: "https://example.test/update".into(),
            sha256: "0000000000000000000000000000000000000000000000000000000000000000".into(),
            size: 10 * 1024 * 1024,
        }],
    };
    h.state_mut().update = Some(UpdateState::Available {
        manifest,
        manifest_url: "https://example.test/latest.json".into(),
        downloading: Some(DownloadHandle { rx, progress }),
    });
    for _ in 0..5 {
        h.step();
    }
    // With its brackets: a disk of the computer can be "50% used".
    assert!(
        h.query_by_label_contains("(50%)").is_some(),
        "downloading state must show real percentage progress"
    );
}
