//! Query filter, color labels and smart collections.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use ferret_app::App;
use ferret_app::commands::Command;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn make_app(dir: PathBuf, config: PathBuf) -> Harness<'static, App> {
    Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)))
}

fn visible(h: &Harness<'_, App>) -> Vec<String> {
    let t = h.state().tab();
    let mut v: Vec<String> = (0..t.visible.len())
        .filter_map(|i| t.visible_entry(i).map(|e| e.name.clone()))
        .collect();
    v.sort();
    v
}

#[test]
fn query_filter_labels_and_collections() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::write(root.join("a.txt"), "x").unwrap();
    fs::write(root.join("b.txt"), vec![0u8; 5000]).unwrap();
    fs::write(root.join("c.md"), "x").unwrap();
    fs::write(root.join("sub/deep.txt"), "x").unwrap();
    let mut h = make_app(root.clone(), tmp.path().join("config/ferret-rs"));
    settle(&mut h);
    let ctx = h.ctx.clone();

    h.state_mut().tab_mut().filter = "ext:txt".into();
    h.state_mut().tab_mut().refilter();
    assert_eq!(visible(&h), ["a.txt", "b.txt"]);
    h.state_mut().tab_mut().filter = "ext:txt size:>1kb".into();
    h.state_mut().tab_mut().refilter();
    assert_eq!(visible(&h), ["b.txt"]);
    h.state_mut().tab_mut().filter = "kind:folder".into();
    h.state_mut().tab_mut().refilter();
    assert_eq!(visible(&h), ["sub"]);

    // Label two files red; tag:red finds them.
    h.state_mut().tab_mut().filter.clear();
    h.state_mut().tab_mut().refilter();
    h.state_mut().tab_mut().selected = [root.join("a.txt"), root.join("c.md")].into_iter().collect();
    h.state_mut().handle(&ctx, Command::SetLabel(Some("red".into())));
    settle(&mut h);
    h.state_mut().tab_mut().filter = "tag:red".into();
    h.state_mut().tab_mut().refilter();
    assert_eq!(visible(&h), ["a.txt", "c.md"]);

    // A saved filter becomes a smart collection that searches below its folder.
    h.state_mut().tab_mut().filter = "ext:txt".into();
    h.state_mut().handle(&ctx, Command::SaveFilterAsCollection);
    assert_eq!(h.state().settings.collections.len(), 1);
    h.state_mut().handle(&ctx, Command::RunCollection(0));
    settle(&mut h);
    let found: Vec<String> = h
        .state()
        .tab()
        .search
        .as_ref()
        .map(|s| s.results.iter().map(|e| e.name.clone()).collect())
        .unwrap_or_default();
    assert!(found.contains(&"deep.txt".to_owned()), "recursive: {found:?}");
    assert!(!found.contains(&"c.md".to_owned()));
}
