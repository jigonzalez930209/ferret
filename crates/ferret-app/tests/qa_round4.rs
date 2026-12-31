//! What the fourth round of QA found, in the real app.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::Path;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::tab::Location;
use ferret_core::entry::{SortDir, SortKey};
use ferret_core::group::GroupBy;
use ferret_core::settings::ViewMode;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn open(tmp: &Path, start: &Path) -> Harness<'static, App> {
    let cfg = tmp.join("cfg");
    let dir = start.to_path_buf();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1100.0, 1000.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    h
}

#[test]
fn the_columns_reach_the_bottom_of_the_window() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(root.join("sub")).unwrap();
    for i in 0..80 {
        fs::write(root.join(format!("f{i:03}.txt")), "x").unwrap();
        fs::write(root.join(format!("sub/g{i:03}.txt")), "x").unwrap();
    }
    let mut h = open(tmp.path(), &root);
    h.state_mut().tab_mut().view = ViewMode::Columns;
    settle(&mut h);
    h.get_all_by_label("sub").next().unwrap().click();
    settle(&mut h);
    for column in ["f", "g"] {
        let lowest = (0..80)
            .flat_map(|i| {
                h.query_all_by_label(&format!("{column}{i:03}.txt"))
                    .map(|n| n.rect())
                    .collect::<Vec<_>>()
            })
            // The previewer lists the same folder, further to the right.
            .filter(|r| r.left() < 750.0)
            .map(|r| r.bottom())
            .fold(0.0, f32::max);
        assert!(lowest > 940.0, "{column}: the rows end at {lowest}");
    }
}

fn set(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

#[test]
fn each_folder_is_found_as_it_was_left() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    let (downloads, documents, music) = (root.join("Downloads"), root.join("Documents"), root.join("Music"));
    for dir in [&downloads, &documents, &music] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("a.txt"), "a").unwrap();
    }
    let mut h = open(tmp.path(), &downloads);
    let go = |h: &mut Harness<'_, App>, dir: &Path| set(h, Command::Go(Location::Dir(dir.into())));
    let seen = |h: &mut Harness<'_, App>| {
        let app = h.state();
        (app.tab().view, app.sort().key, app.sort().dir, app.tab().group_by)
    };
    set(&mut h, Command::SortBy(SortKey::Modified));
    set(&mut h, Command::SetView(ViewMode::Photos));
    go(&mut h, &documents);
    let usual = (ViewMode::List, SortKey::Name, SortDir::Asc, GroupBy::None);
    assert_eq!(seen(&mut h), usual, "nothing of Downloads goes with it");
    set(&mut h, Command::SortBy(SortKey::Size));
    set(&mut h, Command::GroupBy(GroupBy::Kind));
    go(&mut h, &downloads);
    let left = (ViewMode::Photos, SortKey::Modified, SortDir::Asc, GroupBy::None);
    assert_eq!(seen(&mut h), left);
    go(&mut h, &documents);
    assert_eq!(
        seen(&mut h),
        (ViewMode::List, SortKey::Size, SortDir::Asc, GroupBy::Kind)
    );

    // The map by size is remembered too, and only where it was chosen.
    go(&mut h, &music);
    set(&mut h, Command::SetView(ViewMode::Map));
    go(&mut h, &documents);
    assert_eq!(h.state().tab().view, ViewMode::List);
    go(&mut h, &music);
    assert_eq!(h.state().tab().view, ViewMode::Map);

    // Back to the usual, nothing is kept of the folder.
    set(&mut h, Command::SetView(ViewMode::List));
    assert!(!h.state().settings.has_profile(&music));
    assert_eq!(h.state().settings.view, ViewMode::List);
    assert_eq!(h.state().settings.sort_key, SortKey::Name);
}

#[test]
fn closing_the_last_tab_opens_my_pc() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path(), tmp.path());
    set(&mut h, Command::CloseCurrentTab);
    let tabs = &h.state().tabs;
    assert_eq!((tabs.len(), &tabs[0].location), (1, &Location::MyPc));
    set(&mut h, Command::CloseCurrentTab);
    assert_eq!(h.state().tabs.len(), 1, "My PC stays");
}

#[test]
fn a_toolbar_button_is_dragged_to_another_place() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path(), tmp.path());
    // Room for the view buttons.
    h.state_mut().settings.show_preview = false;
    settle(&mut h);
    let place = |h: &Harness<'_, App>, id: &str| {
        let items = h.state().settings.toolbar_items();
        items.iter().position(|i| i.0 == id).unwrap()
    };
    assert!(place(&h, "view_switcher") < place(&h, "previewer"));
    let from = h.get_by_label("Previewer (Space)").rect().center();
    let to = h.get_by_label("List (Ctrl+1)").rect().center();
    h.drag_at(from);
    h.step();
    h.hover_at(to);
    h.step();
    h.drop_at(to);
    settle(&mut h);
    assert!(place(&h, "previewer") < place(&h, "view_switcher"));
    // A click is still a click.
    h.get_by_label("Grid (Ctrl+2)").click();
    settle(&mut h);
    assert_eq!(h.state().tab().view, ViewMode::Grid);
}
