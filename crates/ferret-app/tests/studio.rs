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
