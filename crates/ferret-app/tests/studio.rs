//! Themes by the hour, fonts, text sizes, plain icons, permissions and conflicts.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::app::SettingsPage;
use ferret_app::commands::Command;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..12 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn click(h: &mut Harness<'_, App>, label: &str) {
    h.get_all_by_label(label).last().expect(label).scroll_to_me();
    settle(h);
    h.get_all_by_label(label).last().expect(label).click();
    settle(h);
}

fn setup() -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(root.join("sub")).unwrap();
    for n in ["a.pdf", "b.txt"] {
        fs::write(root.join(n), n).unwrap();
    }
    let (dir, cfg) = (root.clone(), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 1600.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    h.state_mut().settings.advanced_settings = true;
    (tmp, root, h)
}

#[test]
fn themes_change_with_the_hour_but_respect_a_choice() {
    let (_tmp, _root, mut h) = setup();
    let ctx = h.ctx.clone();
    let app = h.state_mut();
    app.set_custom_theme(&ctx, "ferret-light");
    app.apply_schedule(&ctx, 23 * 60);
    assert_eq!(app.settings.theme, "custom:ferret-dark");
    // Picked by hand at night: it stays until the morning.
    app.set_custom_theme(&ctx, "ferret-light");
    app.apply_schedule(&ctx, 23 * 60 + 5);
    assert_eq!(app.settings.theme, "custom:ferret-light");
    app.set_custom_theme(&ctx, "ferret-dark");
    app.apply_schedule(&ctx, 9 * 60);
    assert_eq!(app.settings.theme, "custom:ferret-light");
}

#[test]
fn fonts_sizes_and_icons_apply_at_once() {
    let (_tmp, _root, mut h) = setup();
    let ctx = h.ctx.clone();
    let place = |h: &Harness<'_, App>| h.get_by_label("Home").rect().height();
    let before = place(&h);
    let app = h.state_mut();
    app.settings.sidebar_text = 150;
    app.settings.plain_icons = true;
    app.settings.icon_colors.insert("pdf".into(), "#e5534b".into());
    // A family that is not installed must not leave the window without letters.
    app.settings.ui_font = "No Such Font".into();
    app.apply_appearance(&ctx);
    settle(&mut h);
    assert!(place(&h) > before * 1.2, "{} {before}", place(&h));
    assert!(h.query_by_label("a.pdf").is_some());
    if let Some(name) = ferret_app::fonts::families(false).first() {
        h.state_mut().settings.ui_font = name.clone();
        h.state_mut().apply_appearance(&ctx);
        settle(&mut h);
    }
}

#[test]
fn a_custom_theme_is_duplicated_shaded_and_saved() {
    let (_tmp, _root, mut h) = setup();
    h.state_mut().settings_open = true;
    h.state_mut().settings_page = SettingsPage::Appearance;
    settle(&mut h);
    h.get_by_label("Ferret Dark").scroll_to_me();
    settle(&mut h);
    h.get_by_label("Ferret Dark").click_secondary();
    settle(&mut h);
    click(&mut h, "Duplicate and Edit");
    assert!(h.query_by_label("Preview: Draft").is_some());
    let draft = h.state_mut().theme_draft.as_mut().unwrap();
    assert_eq!(draft.name, "Ferret Dark copy");
    let before = draft.colors["selection"];
    draft.colors.insert("accent".into(), [0xe0, 0x40, 0x40]);
    click(&mut h, "Shades from Accent");
    assert_ne!(h.state().theme_draft.as_ref().unwrap().colors["selection"], before);
    click(&mut h, "Save");
    assert_eq!(h.state().settings.theme, "custom:ferret-dark-copy");
}

#[test]
fn permissions_dates_and_mistakes() {
    let (_tmp, root, mut h) = setup();
    let ctx = h.ctx.clone();
    h.state_mut().tab_mut().selected = [root.join("a.pdf"), root.join("b.txt")].into();
    h.state_mut().handle(&ctx, Command::Attributes);
    settle(&mut h);
    click(&mut h, "Change");
    assert!(h.query_by_label_contains("Nothing to change").is_some());
    h.state_mut().attributes.as_mut().unwrap().modified = "yesterday".into();
    click(&mut h, "Change");
    assert!(h.query_by_label_contains("is not a date").is_some());
    h.state_mut().attributes.as_mut().unwrap().modified = "2021-04-05 06:07".into();
    if ferret_core::platform::FULL_PERMISSIONS {
        click(&mut h, "Others can read: Same");
        click(&mut h, "Others can read: Yes");
    }
    click(&mut h, "Change");
    for _ in 0..100 {
        h.step();
        if h.state().attributes.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let meta = fs::metadata(root.join("a.pdf")).unwrap();
    let when = ferret_core::attributes::parse_time("2021-04-05 06:07").unwrap();
    assert_eq!(meta.modified().unwrap(), when);
    if ferret_core::platform::FULL_PERMISSIONS {
        assert_eq!(ferret_core::platform::mode(&meta) & 0o004, 0);
    }
}

#[test]
fn a_page_goes_back_to_its_defaults() {
    let (_tmp, _root, mut h) = setup();
    let app = h.state_mut();
    app.settings.density = "compact".into();
    app.settings.card_corners = "sharp".into();
    app.settings.show_hidden = true;
    app.settings_open = true;
    app.settings_page = SettingsPage::Appearance;
    settle(&mut h);
    click(&mut h, "Changed on this page (2)");
    click(&mut h, "Reset Density");
    assert_eq!(h.state().settings.density, "default");
    assert_eq!(h.state().settings.card_corners, "sharp");
    click(&mut h, "Reset This Page");
    assert_eq!(h.state().settings.card_corners, "");
    assert!(h.state().settings.show_hidden, "another page's option stays");
}

#[test]
fn dropped_themes_are_installed_and_bad_ones_explained() {
    let (tmp, _root, mut h) = setup();
    let ctx = h.ctx.clone();
    let (good, bad) = (tmp.path().join("sea.toml"), tmp.path().join("bad.toml"));
    fs::write(&good, "name = \"Sea\"\ndark = true\n[colors]\naccent = \"#00aaff\"\n").unwrap();
    fs::write(&bad, "name = \"Bad\"\n[colors]\naccent = \"blue\"\n").unwrap();
    h.state_mut().install_theme_files(&ctx, &[bad, good]);
    assert_eq!(h.state().settings.theme, "custom:sea");
    h.step();
    h.step();
    assert!(h.query_by_label_contains("line 3: accent").is_some());
}

#[test]
fn the_welcome_shows_themes_sizes_and_places() {
    let (_tmp, _root, mut h) = setup();
    h.state_mut().welcome_step = Some(0);
    settle(&mut h);
    click(&mut h, "Ferret Light");
    assert_eq!(h.state().settings.theme, "custom:ferret-light");
    click(&mut h, "Next");
    click(&mut h, "Next");
    click(&mut h, "Compact");
    assert_eq!(h.state().settings.density, "compact");
    click(&mut h, "Next");
    click(&mut h, "Start");
    assert!(h.state().settings.welcomed);
}

#[test]
fn layouts_and_separators() {
    let (_tmp, _root, mut h) = setup();
    let ctx = h.ctx.clone();
    for w in ferret_core::settings::Workspace::builtin() {
        h.state_mut().handle(&ctx, Command::ApplyWorkspace(Box::new(w.clone())));
        settle(&mut h);
        assert_eq!(h.state().other.is_some(), w.split, "{}", w.name);
        assert_eq!(h.state().settings.show_preview, w.preview, "{}", w.name);
    }
    for id in ["separator", "spacer"] {
        h.state_mut().settings.set_toolbar_item(id, true);
        for _ in 0..16 {
            h.state_mut().settings.move_toolbar_item(16, 0);
        }
    }
    settle(&mut h);
}

fn until(h: &mut Harness<'_, App>, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..400 {
        h.step();
        if done(h.state()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out: {what}");
}

#[test]
fn instant_search_finds_what_changed_too() {
    let (_tmp, root, mut h) = setup();
    fs::write(root.join("sub/plan-1.txt"), "x").unwrap();
    h.state_mut().set_indexed(&root, true);
    until(&mut h, "index", |a| !a.indexing_now());
    fs::write(root.join("sub/plan-2.txt"), "x").unwrap();
    let find = |h: &mut Harness<'_, App>, at: PathBuf| {
        let folder = ferret_app::tab::IndexedFolder {
            file: ferret_core::index::file_for(&root.parent().unwrap().join("cfg/index"), &root),
            options: ferret_core::index::Options {
                exclude: Vec::new(),
                max_names: 1000,
                contents: false,
            },
            root: root.clone(),
        };
        assert!(folder.file.is_file());
        let waker = ferret_core::worker::noop_waker();
        h.state_mut().navigate(ferret_app::tab::Location::Dir(at));
        h.state_mut()
            .tab_mut()
            .start_search("plan".into(), false, false, Some(folder), &waker);
        until(h, "search", |a| a.tab().search.as_ref().is_some_and(|s| s.done));
        h.state().tab().search.as_ref().unwrap().results.len()
    };
    // While the system tells what changes, that takes a moment to come.
    let since = std::time::Instant::now();
    while find(&mut h, root.clone()) != 2 {
        assert!(since.elapsed() < Duration::from_secs(2));
    }
    assert_eq!(find(&mut h, root.join("sub")), 2);
    h.state_mut().set_indexed(&root, false);
    assert!(h.state().settings.indexed_folders.is_empty());
}

#[test]
fn files_go_in_and_out_of_an_archive_by_dragging() {
    use ferret_app::archive_ui::ArchiveAction;
    use ferret_app::dnd::{CompletedDrop, DropAction, action_accepts};
    let (_tmp, root, mut h) = setup();
    let zip = root.join("pack.zip");
    let cancel = ferret_core::worker::Cancel::new();
    let options = Default::default();
    ferret_core::archive::compress(&[root.join("a.pdf")], &zip, &options, &cancel, &mut |_, _| {}).unwrap();
    let mut drop = |action: DropAction, path: PathBuf| {
        let paths = vec![path];
        assert!(action_accepts(&action, &paths));
        h.state_mut().execute_drop(CompletedDrop {
            action,
            paths,
            copy: false,
        });
        h.state().last_archive_action.clone()
    };
    let into = DropAction::AddToArchive(zip.clone(), String::new());
    assert!(matches!(
        drop(into, root.join("b.txt")),
        Some(ArchiveAction::Add { .. })
    ));
    let out = drop(DropAction::MoveInto(root.join("sub")), zip.join("a.pdf"));
    assert_eq!(
        out,
        Some(ArchiveAction::Take {
            archive: zip.clone(),
            entries: vec!["a.pdf".into()],
            dest: root.join("sub"),
        })
    );
    assert!(!action_accepts(
        &DropAction::AddToArchive(zip.clone(), String::new()),
        &[zip]
    ));
}

/// Every kind of file has its filled icon.
#[test]
fn filled_icons_are_drawn() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(root.join("folder")).unwrap();
    for name in ["a.bin", "b.png", "c.mp4", "d.mp3", "e.zip", "f.rs", "g.pdf"] {
        fs::write(root.join(name), "x").unwrap();
    }
    let config = tmp.path().join("config");
    fs::create_dir_all(&config).unwrap();
    let look = "schema = 2\nplain_icons = true\nfilled_icons = true\nview = \"list\"\n";
    fs::write(config.join("settings.toml"), look).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(900.0, 500.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(config)));
    for _ in 0..25 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    let image = h.render().unwrap();
    // The middle of a filled folder is painted; with lines it is empty.
    let row = h.get_by_label("folder").rect();
    let scale = image.width() as f32 / 900.0;
    let mut painted = 0;
    for dx in 0..24 {
        let x = ((row.left() + 22.0 + dx as f32) * scale) as u32;
        let y = ((row.center().y + 2.0) * scale) as u32;
        let p = image.get_pixel(x, y);
        painted += u32::from(p[2] > 120);
    }
    assert!(painted >= 10, "{painted}");
    if let Some(dir) = std::env::var_os("FERRET_SHOTS") {
        image.save(std::path::Path::new(&dir).join("filled.png")).unwrap();
    }
}
