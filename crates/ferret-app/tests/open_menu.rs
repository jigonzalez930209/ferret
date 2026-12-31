//! The menu of a file stays with it when the list changes underneath.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_core::settings::ViewMode;

fn wait_rows(h: &mut Harness<'_, App>, count: usize) {
    for _ in 0..1000 {
        h.step();
        if h.state().tab().visible.len() == count {
            h.run_steps(5);
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the list does not have {count} files");
}

#[test]
fn a_file_that_arrives_does_not_take_the_menu() {
    for view in [ViewMode::List, ViewMode::Grid, ViewMode::Columns] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("files");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("letter.txt"), "x").unwrap();
        fs::copy(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/icon-256.png"),
            root.join("photo.png"),
        )
        .unwrap();
        let (cfg, start) = (tmp.path().join("cfg"), root.clone());
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg)));
        let ctx = h.ctx.clone();
        wait_rows(&mut h, 2);
        h.state_mut().handle(&ctx, Command::SetView(view));
        h.run_steps(5);
        let photo = h
            .get_all_by_label("photo.png")
            .find(|n| n.rect().left() < 1000.0)
            .unwrap();
        photo.click_secondary();
        h.run_steps(5);
        assert!(h.query_by_label("Edit the picture").is_some(), "{view:?}: no menu");
        // What is of pictures opens at the side, with the pointer over it.
        assert!(h.query_by_label("Rotate Right").is_none(), "{view:?}");
        h.get_by_label("Edit the picture").hover();
        h.run_steps(8);
        assert!(h.query_by_label("Rotate Right").is_some(), "{view:?}: it does not open");

        // As a download that ends. Its place is before the others.
        fs::write(root.join("album.txt"), "x").unwrap();
        h.state_mut().handle(&ctx, Command::Refresh);
        wait_rows(&mut h, 3);
        assert!(
            h.query_by_label("Edit the picture").is_some(),
            "{view:?}: the menu is now that of another file"
        );
        assert_eq!(h.state().tab().selected_paths(), [root.join("photo.png")]);
    }
}
