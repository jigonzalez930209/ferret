//! Settings driven like a user: clicks and key presses on the real widgets.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::path::PathBuf;
use std::time::Duration;

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::app::SettingsPage;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..12 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn make_app(dir: PathBuf, config: PathBuf) -> Harness<'static, App> {
    Harness::builder()
        .with_size(egui::vec2(1280.0, 2600.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)))
}

/// Scrolls the widget into view (as a user would), then clicks it. With several
/// matches the last one wins: the settings dialog is drawn after the window behind it.
fn click(h: &mut Harness<'_, App>, label: &str) {
    h.get_all_by_label(label).last().expect(label).scroll_to_me();
    settle(h);
    h.get_all_by_label(label).last().expect(label).click();
    settle(h);
}

fn open(h: &mut Harness<'_, App>, page: SettingsPage) {
    h.state_mut().settings_open = true;
    h.state_mut().settings_page = page;
    h.state_mut().settings.advanced_settings = true;
    settle(h);
}

#[test]
fn rebind_a_shortcut_with_real_keys_and_detect_conflicts() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = make_app(tmp.path().to_path_buf(), tmp.path().join("cfg"));
    settle(&mut h);
    open(&mut h, SettingsPage::Shortcuts);

    // Click "Ctrl+Q" (Quit), press Ctrl+J: rebound and saved.
    click(&mut h, "Ctrl+Q");
    settle(&mut h);
    assert!(h.query_by_label("Press keys…").is_some(), "the button waits for keys");
    h.key_press_modifiers(Modifiers::COMMAND, Key::J);
    settle(&mut h);
    assert_eq!(
        h.state().settings.keybindings.get("quit").map(String::as_str),
        Some("Ctrl+J")
    );
    assert!(h.query_by_label("Ctrl+J").is_some());

    // Try to give Quit the key of New tab: refused with a message.
    click(&mut h, "Ctrl+J");
    settle(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::T);
    settle(&mut h);
    assert_eq!(
        h.state().settings.keybindings.get("quit").map(String::as_str),
        Some("Ctrl+J")
    );
    assert!(h.query_by_label_contains("already used by").is_some());

    // Esc cancels capture; Reset restores the default.
    click(&mut h, "Ctrl+J");
    settle(&mut h);
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(h.query_by_label("Press keys…").is_none());
    assert!(
        h.state().settings_open,
        "Esc cancels the capture without closing Settings"
    );
    click(&mut h, "Reset");
    settle(&mut h);
    assert!(!h.state().settings.keybindings.contains_key("quit"));
}

#[test]
fn preset_preview_then_apply() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = make_app(tmp.path().to_path_buf(), tmp.path().join("cfg"));
    settle(&mut h);
    open(&mut h, SettingsPage::General);
    click(&mut h, "Power user");
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Density: default -> compact").is_some(),
        "diff is shown before applying"
    );
    assert_eq!(h.state().settings.density, "default", "nothing changes before Apply");
    click(&mut h, "Apply");
    settle(&mut h);
    assert_eq!(h.state().settings.density, "compact");
    assert!(h.state().settings.show_hidden && h.state().settings.list_zebra);
}

#[test]
fn theme_editor_fix_contrast_and_save_by_clicks() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = tmp.path().join("cfg");
    let mut h = make_app(tmp.path().to_path_buf(), cfg.clone());
    settle(&mut h);
    open(&mut h, SettingsPage::Appearance);
    click(&mut h, "New theme from current");
    settle(&mut h);
    assert!(h.state().theme_draft.is_some());
    h.state_mut()
        .theme_draft
        .as_mut()
        .unwrap()
        .colors
        .insert("text".into(), [20, 20, 20]);
    settle(&mut h);
    assert!(h.query_by_label_contains("Text on Background").is_some());
    click(&mut h, "Fix contrast");
    settle(&mut h);
    assert!(h.state().theme_draft.as_ref().unwrap().failures().is_empty());
    click(&mut h, "Undo");
    settle(&mut h);
    assert_eq!(h.state().theme_draft.as_ref().unwrap().colors["text"], [20, 20, 20]);
    click(&mut h, "Redo");
    settle(&mut h);
    click(&mut h, "Save");
    settle(&mut h);
    assert!(h.state().theme_draft.is_none());
    assert!(cfg.join("themes/my-theme.toml").exists(), "saved to the themes folder");
    assert_eq!(h.state().settings.theme, "custom:my-theme", "and applied");
}

#[test]
fn layout_switches_and_corner_select_by_clicks() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = make_app(tmp.path().to_path_buf(), tmp.path().join("cfg"));
    settle(&mut h);
    open(&mut h, SettingsPage::General);
    // The long editors wait under their titles.
    assert!(h.query_by_label("Terminal").is_none());
    click(&mut h, "Toolbar");
    click(&mut h, "Terminal");
    click(&mut h, "Shortcut hints");
    settle(&mut h);
    assert!(h.state().settings.toolbar.terminal);
    assert!(!h.state().settings.status_bar.hints);
    click(&mut h, "Reset layout");
    settle(&mut h);
    assert!(!h.state().settings.toolbar.terminal && h.state().settings.status_bar.hints);
    open(&mut h, SettingsPage::Appearance);
    click(&mut h, "Flat (no shadows)");
    settle(&mut h);
    assert!(h.state().settings.flat_shadows);
}

#[test]
fn import_theme_by_pasting_previewing_and_installing() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = tmp.path().join("cfg");
    let mut h = make_app(tmp.path().to_path_buf(), cfg.clone());
    settle(&mut h);
    open(&mut h, SettingsPage::Appearance);
    click(&mut h, "Import…");
    let text = "name = \"Sunset\"\ndark = true\n[colors]\naccent = \"#ff8800\"\n";
    h.get_all_by_role(egui::accesskit::Role::MultilineTextInput)
        .last()
        .unwrap()
        .focus();
    settle(&mut h);
    h.event(egui::Event::Paste(text.into()));
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Preview: \"Sunset\" (dark)").is_some(),
        "previewed before install"
    );
    assert!(!cfg.join("themes/sunset.toml").exists(), "nothing written yet");
    click(&mut h, "Install theme");
    assert!(cfg.join("themes/sunset.toml").exists());
    assert!(h.state().custom_themes.iter().any(|t| t.file.name == "Sunset"));
}

#[test]
fn smart_collection_in_sidebar_runs_and_is_removed_by_clicks() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("r");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/report.pdf"), "x").unwrap();
    let mut h = make_app(root.clone(), tmp.path().join("cfg"));
    settle(&mut h);
    h.state_mut()
        .settings
        .collections
        .push(ferret_core::settings::Collection {
            name: "PDFs".into(),
            query: "ext:pdf".into(),
            root: Some(root.clone()),
        });
    settle(&mut h);
    click(&mut h, "PDFs");
    settle(&mut h);
    let found: Vec<String> = h
        .state()
        .tab()
        .search
        .as_ref()
        .map(|s| s.results.iter().map(|e| e.name.clone()).collect())
        .unwrap_or_default();
    assert_eq!(found, ["report.pdf"]);
    h.get_by_label("PDFs").click_secondary();
    settle(&mut h);
    click(&mut h, "Remove Collection");
    assert!(h.state().settings.collections.is_empty());
}

#[test]
fn eject_button_and_menu_on_usb_cards_and_copy_mount_point() {
    use ferret_core::places::{DriveKind, Volume};
    let tmp = tempfile::tempdir().unwrap();
    let usb = tmp.path().join("usb");
    std::fs::create_dir_all(&usb).unwrap();
    let mut h = make_app(tmp.path().to_path_buf(), tmp.path().join("cfg"));
    settle(&mut h);
    h.state_mut().volumes = vec![
        Volume {
            label: "STICK".into(),
            mount: usb.clone(),
            fs_type: "vfat".into(),
            total: 1 << 30,
            free: 1 << 29,
            is_removable: true,
            kind: DriveKind::Usb,
            ..Default::default()
        },
        Volume {
            label: "Disk".into(),
            mount: "/".into(),
            fs_type: "ext4".into(),
            total: 1 << 40,
            free: 1 << 39,
            is_removable: false,
            kind: DriveKind::Ssd,
            ..Default::default()
        },
    ];
    settle(&mut h);
    // Only the USB card has an eject button.
    assert_eq!(h.get_all_by_label_contains("Eject ").count(), 1);
    h.get_by_label_contains("Eject ").click();
    settle(&mut h);
    assert_eq!(
        h.state().last_eject.as_deref(),
        Some(usb.as_path()),
        "sidebar button ejects the USB"
    );

    // My PC: the card button and the context menu entry, plus Copy Mount Point.
    h.state_mut().last_eject = None;
    h.state_mut().navigate(ferret_app::tab::Location::MyPc);
    settle(&mut h);
    assert_eq!(h.get_all_by_label_contains("Eject ").count(), 2, "sidebar + My PC card");
    h.get_all_by_label_contains("Eject ").last().unwrap().click();
    settle(&mut h);
    assert_eq!(h.state().last_eject.as_deref(), Some(usb.as_path()));
    // The card's name is painted text, not a widget: right-click the card body
    // to the left of its eject button.
    let eject = h.get_all_by_label_contains("Eject ").last().unwrap().rect();
    let at = egui::pos2(eject.left() - 120.0, eject.center().y);
    h.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    settle(&mut h);
    click(&mut h, "Copy Mount Point");
    // The menu closes after the click: the entry was found and handled.
    assert!(h.query_by_label("Copy Mount Point").is_none());
}

#[test]
fn clicking_an_unmounted_usb_mounts_it_instead_of_opening_dev() {
    use ferret_core::places::{DriveKind, Volume};
    let tmp = tempfile::tempdir().unwrap();
    let mut h = make_app(tmp.path().to_path_buf(), tmp.path().join("cfg"));
    settle(&mut h);
    let before = h.state().tab().location.clone();
    h.state_mut().volumes = vec![Volume {
        label: "les".into(),
        mount: "/dev/sdz".into(),
        fs_type: "ntfs".into(),
        total: 62_000_000_000,
        is_removable: true,
        kind: DriveKind::Usb,
        device: Some("/dev/sdz".into()),
        unmounted: true,
        ..Default::default()
    }];
    settle(&mut h);
    // The card shows it is not mounted yet and still offers Eject (power off).
    assert_eq!(h.get_all_by_label_contains("Eject ").count(), 1);
    let eject = h.get_by_label_contains("Eject ").rect();
    let at = egui::pos2(eject.left() - 80.0, eject.center().y);
    h.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    settle(&mut h);
    assert_eq!(
        h.state().last_mount.as_deref(),
        Some(std::path::Path::new("/dev/sdz")),
        "mounts on click"
    );
    assert_eq!(h.state().tab().location, before, "never navigates into /dev");
}

#[test]
fn hidden_copy_lives_bottom_left_and_comes_back_on_click() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("a.txt");
    let dst = tmp.path().join("out");
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(&src, "new").unwrap();
    std::fs::write(dst.join("a.txt"), "old").unwrap(); // a conflict keeps the job waiting
    let mut h = make_app(tmp.path().to_path_buf(), tmp.path().join("cfg"));
    settle(&mut h);
    h.state_mut().start_copy(ferret_copy::Op::Copy, vec![src], dst.clone());
    settle(&mut h);
    click(&mut h, "Hide");
    assert!(h.state().copies[0].hidden);
    let card = h.get_by_label("Show the transfer").rect();
    let screen = h.ctx.content_rect();
    assert!(
        card.left() < 40.0 && card.bottom() > screen.bottom() - 120.0,
        "bottom-left: {card:?}"
    );
    h.get_by_label("Show the transfer").click();
    settle(&mut h);
    assert!(!h.state().copies[0].hidden, "click brings it back");
    click(&mut h, "Skip");
    for _ in 0..50 {
        settle(&mut h);
        if h.state().copies.first().is_none_or(|c| c.finished()) {
            break;
        }
    }
    assert_eq!(std::fs::read_to_string(dst.join("a.txt")).unwrap(), "old");
}

/// The settings are as tall on every page, and whatever is searched in them.
#[test]
fn the_settings_keep_their_size_while_searching() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, config) = (tmp.path().to_path_buf(), tmp.path().join("cfg"));
    let small = egui::vec2(700.0, 460.0);
    // Also with large letters and everything in sight: long names must not widen it.
    for (screen, scale, all) in [
        (egui::vec2(1280.0, 1000.0), 100, false),
        (small, 100, false),
        (small, 125, true),
    ] {
        let (dir, config) = (dir.clone(), config.clone());
        let mut h = Harness::builder()
            .with_size(screen)
            .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)));
        h.state_mut().settings.text_size = scale;
        h.state_mut().settings.advanced_settings = all;
        let ctx = h.ctx.clone();
        h.state_mut().apply_appearance(&ctx);
        settle(&mut h);
        open(&mut h, SettingsPage::General);
        let size = |h: &Harness<'_, App>| {
            let area = h.ctx.memory(|m| m.area_rect(egui::Id::unique("ferret-settings")));
            area.expect("the settings").size()
        };
        let first = size(&h);
        assert!(first.y <= screen.y - 16.0, "{first:?} in {screen:?}");
        let mut seen = Vec::new();
        for (query, tag) in [
            ("e", "ferret-settings-query"),
            ("zzzz", "ferret-settings-query"),
            ("", "ferret-settings-query"),
            ("a", "shortcut-search"),
            ("zzzz", "shortcut-search"),
            ("", "shortcut-search"),
        ] {
            if tag == "shortcut-search" {
                h.state_mut().settings_page = SettingsPage::Shortcuts;
            }
            h.ctx
                .data_mut(|d| d.insert_temp(egui::Id::unique(tag), query.to_owned()));
            settle(&mut h);
            seen.push((tag, query, size(&h)));
        }
        for (name, page) in [
            ("appearance", SettingsPage::Appearance),
            ("plugins", SettingsPage::Plugins),
            ("copy", SettingsPage::Copy),
            ("behavior", SettingsPage::Behavior),
        ] {
            h.state_mut().settings_page = page;
            settle(&mut h);
            seen.push(("page", name, size(&h)));
        }
        let wrong: Vec<_> = seen.iter().filter(|s| (s.2 - first).length() > 0.5).collect();
        assert!(wrong.is_empty(), "{first:?} in {screen:?}: {wrong:?}");
    }
}

#[test]
fn every_choice_of_the_copy_engine_has_its_name_in_sight() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = make_app(tmp.path().to_path_buf(), tmp.path().join("cfg"));
    settle(&mut h);
    open(&mut h, SettingsPage::Copy);
    for name in [
        "Checksum",
        "When a file exists",
        "Buffer",
        "Close when done",
        "Speed limit",
    ] {
        assert!(h.get_all_by_label(name).count() >= 2, "{name}: written and on its box");
    }
}
