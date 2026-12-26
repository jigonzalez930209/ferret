//! Previewer tools in the real app: search, Load more, HTML source toggle, hex
//! viewer, checksums and the two-file diff (Alt+D).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::preview::Body;
use ferret_core::preview::Preview;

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
    let long: String = (0..30_000).map(|i| format!("line {i} of the log\n")).collect();
    fs::write(root.join("big.log"), long).unwrap();
    fs::write(root.join("a.txt"), "alpha\nhello world\ngamma\n").unwrap();
    fs::write(root.join("b.txt"), "alpha\nhello there\ngamma\ndelta\n").unwrap();
    fs::write(
        root.join("page.html"),
        "<h1>Welcome</h1><p>Some <b>text</b></p><script>x()</script>",
    )
    .unwrap();
    let mut bin = vec![0u8; 10_000];
    bin[0x1f00] = 0xab;
    fs::write(root.join("data.bin"), bin).unwrap();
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

fn text_lines(h: &Harness<'_, App>) -> usize {
    match h.state().preview.loaded.as_ref().map(|l| &l.body) {
        Some(Ok(Body::Core(Preview::Text { lines, .. }))) => lines.len(),
        _ => 0,
    }
}

#[test]
fn search_and_load_more_in_a_long_text() {
    let (_tmp, _root, mut h) = setup();
    select(&mut h, "big.log");
    let first = text_lines(&h);
    assert!(first > 0 && first < 30_000, "only the start is read: {first}");
    // Search opens from the previewer's button and finds lines.
    h.get_by_label("Find in preview (Ctrl+F over the preview)").click();
    settle(&mut h);
    h.state_mut().preview_tools.search = Some("line 1500 ".into());
    settle(&mut h);
    assert!(h.query_by_label("1/1").is_some(), "one match counted");
    // Load more reads further into the file.
    h.get_by_label("Load more").scroll_to_me();
    settle(&mut h);
    h.get_by_label("Load more").scroll_to_me();
    settle(&mut h);
    h.get_by_label("Load more").click();
    settle(&mut h);
    settle(&mut h);
    eprintln!(
        "opts={:?} lines={} first={first}",
        h.state().preview.opts,
        text_lines(&h)
    );
    assert!(text_lines(&h) > first, "more lines after Load more");
}

#[test]
fn html_renders_and_toggles_to_source() {
    let (_tmp, _root, mut h) = setup();
    select(&mut h, "page.html");
    match h.state().preview.loaded.as_ref().map(|l| &l.body) {
        Some(Ok(Body::Core(Preview::Text { lines, .. }))) => {
            let text: String = lines
                .iter()
                .map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                text.contains("<h1>Welcome</h1>"),
                "without the HTML plugin the source is shown"
            );
        }
        Some(Ok(Body::Plugin { blocks, .. })) => {
            assert!(
                blocks.iter().any(|b| format!("{b:?}").contains("Welcome")),
                "HTML plugin renders the heading"
            );
            assert!(
                !blocks.iter().any(|b| format!("{b:?}").contains("x()")),
                "scripts dropped"
            );
        }
        _ => panic!("HTML preview missing"),
    }
    h.get_by_label("Show source").click();
    settle(&mut h);
    assert!(text_lines(&h) > 0, "source view is plain text");
    assert!(h.query_by_label("Show rendered").is_some());
}

#[test]
fn hex_viewer_jumps_to_an_offset_and_checksums_verify() {
    let (_tmp, root, mut h) = setup();
    select(&mut h, "data.bin");
    assert!(
        h.query_by_label_contains("00000000  00").is_none(),
        "bytes are for who asks for them"
    );
    h.get_by_label("Show its bytes").click();
    h.state_mut().preview_tools.hex_offset = 0x1f00;
    settle(&mut h);
    assert!(
        h.query_by_label_contains("00001f00  ab 00").is_some(),
        "the page at 0x1f00 is shown"
    );
    h.get_by_label("Hide its bytes").click();
    settle(&mut h);
    assert!(h.query_by_label_contains("ab 00").is_none());
    // Checksums are in the details, away from the previewer.
    assert!(h.query_by_label("Checksums").is_none());
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, ferret_app::commands::Command::Details);
    settle(&mut h);
    h.get_by_label("Compute SHA-256").click();
    for _ in 0..10 {
        settle(&mut h);
    }
    let sha = ferret_core::props::hash_file(
        &root.join("data.bin"),
        ferret_core::props::HashAlgo::Sha256,
        &ferret_core::worker::Cancel::new(),
        |_| {},
    )
    .unwrap();
    h.state_mut().details.as_mut().unwrap().verify = sha.to_uppercase();
    settle(&mut h);
    assert!(h.query_by_label("Match").is_some());
    h.state_mut().details.as_mut().unwrap().verify = "bmnb".into();
    settle(&mut h);
    assert!(h.query_by_label("No match").is_some());
}

#[test]
fn a_copied_checksum_is_compared_with_one_click() {
    let (_tmp, root, mut h) = setup();
    select(&mut h, "data.bin");
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, ferret_app::commands::Command::Details);
    settle(&mut h);
    let blake = ferret_core::props::hash_file(
        &root.join("data.bin"),
        ferret_core::props::HashAlgo::Blake3,
        &ferret_core::worker::Cancel::new(),
        |_| {},
    )
    .unwrap();
    for (copied, answer) in [
        (format!("{}  other\n{blake}  data.bin\n", "0".repeat(64)), "Match"),
        ("a".repeat(64), "No match"),
        (
            "hello".to_owned(),
            "What you copied has no SHA-256 or BLAKE3 checksum for this file.",
        ),
    ] {
        h.get_by_label("Compare with the copied one").click();
        h.step();
        h.event(egui::Event::Paste(copied));
        for _ in 0..100 {
            settle(&mut h);
            if h.query_by_label(answer).is_some() {
                break;
            }
        }
        assert!(h.query_by_label(answer).is_some(), "{answer}");
    }
    assert!(root.join("data.bin").is_file(), "the paste did not reach the folder");
}

#[test]
fn alt_d_compares_two_selected_files() {
    let (_tmp, _root, mut h) = setup();
    select(&mut h, "a.txt");
    let b = h
        .state()
        .tab()
        .entries
        .iter()
        .find(|e| e.name == "b.txt")
        .unwrap()
        .path
        .clone();
    h.state_mut().tab_mut().selected.insert(b);
    settle(&mut h);
    assert_eq!(h.state().tab().selected.len(), 2);
    h.key_press_modifiers(Modifiers::ALT, Key::D);
    settle(&mut h);
    assert!(h.query_by_label("+2").is_some(), "two lines added");
    assert!(h.query_by_label("-1").is_some(), "one line removed");
    h.get_by_label("Side by side").click();
    settle(&mut h);
    assert!(h.state().preview_tools.diff.as_ref().is_some_and(|d| d.side_by_side));
}

/// Screenshots for a visual check: `SHOT_OUT=/dir cargo test --test preview_tools -- --ignored`.
#[test]
#[ignore]
fn preview_tool_screens() {
    let out = PathBuf::from(std::env::var("SHOT_OUT").unwrap_or_else(|_| "/tmp".into()));
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    let code: String = (0..400)
        .map(|i| format!("fn step_{i}(x: u32) -> u32 {{ x + {i} }}\n"))
        .collect();
    fs::write(root.join("main.rs"), code).unwrap();
    fs::write(
        root.join("old.rs"),
        "fn a() {\n    let x = 1;\n    println!(\"{x}\");\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("new.rs"),
        "fn a() {\n    let x = 2;\n    println!(\"{x}\");\n    done();\n}\n",
    )
    .unwrap();
    fs::write(
        root.join("data.bin"),
        (0..=255u8).cycle().take(9000).collect::<Vec<_>>(),
    )
    .unwrap();
    let dir = root.clone();
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .wgpu()
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    select(&mut h, "main.rs");
    h.state_mut().preview_tools.search = Some("step_12".into());
    settle(&mut h);
    h.render().unwrap().save(out.join("pv-search.png")).unwrap();
    select(&mut h, "data.bin");
    h.get_by_label("Show its bytes").click();
    for _ in 0..6 {
        settle(&mut h);
    }
    h.render().unwrap().save(out.join("pv-hex.png")).unwrap();
    select(&mut h, "new.rs");
    let old = root.join("old.rs");
    h.state_mut().tab_mut().selected.insert(old);
    h.key_press_modifiers(Modifiers::ALT, Key::D);
    settle(&mut h);
    h.render().unwrap().save(out.join("pv-diff.png")).unwrap();
    h.get_by_label("Side by side").click();
    settle(&mut h);
    h.render().unwrap().save(out.join("pv-diff-sbs.png")).unwrap();
}
