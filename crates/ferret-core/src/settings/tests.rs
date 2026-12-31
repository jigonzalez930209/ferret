use std::fs;
use std::path::{Path, PathBuf};

use crate::entry::{SortDir, SortKey};

use super::io::portable_next_to;
use super::*;

#[test]
fn round_trip_and_fallbacks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cfg/settings.toml");
    assert_eq!(load_from(&path), Settings::default());
    let mut s = Settings {
        theme: "dracula".into(),
        show_hidden: true,
        ..Settings::default()
    };
    s.folder_views.insert("/tmp".into(), ViewMode::Grid);
    s.toggle_favorite(Path::new("/home"));
    s.copy.conflict = ConflictPolicy::Rename;
    s.updates.auto = false;
    s.updates.manifest_url = "https://example.test/latest.json".into();
    save_to(&s, &path).unwrap();
    let back = load_from(&path);
    assert_eq!(back, s);
    assert_eq!(back.view_for(Path::new("/tmp")), ViewMode::Grid);
    assert!(back.is_favorite(Path::new("/home")));
    fs::write(&path, "theme = 3\n[[[broken").unwrap();
    assert_eq!(load_from(&path), Settings::default());
    fs::write(&path, "show_hidden = true\n").unwrap();
    assert!(load_from(&path).show_hidden);
}

#[test]
fn text_size_and_scale_default_to_100_and_stay_in_range() {
    let defaults = Settings::default();
    assert_eq!((defaults.text_size, defaults.ui_scale), (100, 100));
    assert_eq!((defaults.text_scale(), defaults.ui_zoom()), (1.0, 1.0));
    let wild = Settings {
        text_size: 400,
        ui_scale: 10,
        ..Settings::default()
    };
    assert_eq!(wild.text_scale(), 1.5);
    assert_eq!(wild.ui_zoom(), 0.75);
    for size in TEXT_SIZES {
        let s = Settings {
            text_size: size,
            ..Settings::default()
        };
        assert_eq!(s.text_scale(), f32::from(size) / 100.0);
    }
    // A settings file written before these options existed keeps the defaults.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    fs::write(&path, "theme = \"dracula\"\n").unwrap();
    let old = load_from(&path);
    assert_eq!((old.text_size, old.ui_scale), (100, 100));
    let saved = Settings {
        text_size: 125,
        ui_scale: 150,
        ..Settings::default()
    };
    save_to(&saved, &path).unwrap();
    assert_eq!(load_from(&path), saved);
}

#[test]
fn session_fields_round_trip_and_clamp() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let saved = Settings {
        window_pos: Some([120, -40]),
        window_size: Some([1440, 900]),
        window_maximized: true,
        sidebar_open: false,
        sidebar_width: 40,
        preview_width: 9000,
        map_mode: "rings".into(),
        open_tabs: vec![
            SavedTab {
                location: PathBuf::from("/tmp"),
                view: ViewMode::Grid,
                pinned: false,
                color: None,
            },
            SavedTab {
                location: PathBuf::from("/var"),
                view: ViewMode::Map,
                pinned: false,
                color: None,
            },
        ],
        active_tab: 1,
        ..Settings::default()
    };
    assert_eq!(saved.sidebar_width_f32(), MIN_PANEL_WIDTH);
    assert_eq!(saved.preview_width_f32(), MAX_PANEL_WIDTH);
    save_to(&saved, &path).unwrap();
    assert_eq!(load_from(&path), saved);
}

#[test]
fn pinned_places_toggle_and_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut settings = Settings::default();
    let folder = PathBuf::from("/tmp/projects");
    assert!(!settings.is_pinned_place(&folder));
    settings.toggle_pinned_place(&folder);
    assert!(settings.is_pinned_place(&folder));
    save_to(&settings, &path).unwrap();
    let loaded = load_from(&path);
    assert!(loaded.is_pinned_place(&folder));
    settings.toggle_pinned_place(&folder);
    assert!(!settings.is_pinned_place(&folder));
}

#[test]
fn shift_and_reorder_pinned_places_and_favorites() {
    let mut settings = Settings::default();
    let a = PathBuf::from("/tmp/a");
    let b = PathBuf::from("/tmp/b");
    let c = PathBuf::from("/tmp/c");
    settings.pinned_places = vec![a.clone(), b.clone(), c.clone()];
    settings.favorites = vec![a.clone(), b.clone(), c.clone()];

    assert!(!settings.shift_pinned_place(&a, -1));
    assert!(settings.shift_pinned_place(&a, 1));
    assert_eq!(settings.pinned_places, vec![b.clone(), a.clone(), c.clone()]);

    assert!(settings.reorder_pinned_place(&c, &b, false));
    assert_eq!(settings.pinned_places, vec![c.clone(), b.clone(), a.clone()]);

    assert!(settings.reorder_pinned_place(&c, &a, true));
    assert_eq!(settings.pinned_places, vec![b.clone(), a.clone(), c.clone()]);

    assert!(settings.shift_favorite(&c, -2));
    assert_eq!(settings.favorites, vec![c.clone(), a.clone(), b.clone()]);

    assert!(settings.reorder_favorite(&c, &b, true));
    assert_eq!(settings.favorites, vec![a, b, c]);
}

#[test]
fn unified_places_order_mixes_defaults_and_pinned_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let docs = PathBuf::from("/home/u/Documents");
    let dl = PathBuf::from("/home/u/Downloads");
    let desk = PathBuf::from("/home/u/Desktop");
    let defaults = vec![docs.clone(), dl.clone(), desk.clone()];

    let proj = PathBuf::from("/home/u/projects");
    let mut settings = Settings {
        pinned_places: vec![proj.clone()],
        ..Settings::default()
    };
    assert_eq!(
        settings.ordered_place_paths(&defaults),
        vec![docs.clone(), dl.clone(), desk.clone(), proj.clone()]
    );

    // Move pinned folder before Documents (top of the list) and move Desktop before Downloads.
    assert!(settings.reorder_place(&defaults, &proj, &docs, false));
    assert!(settings.shift_place(&defaults, &desk, -1));
    assert_eq!(
        settings.ordered_place_paths(&defaults),
        vec![proj.clone(), docs.clone(), desk.clone(), dl.clone()]
    );

    save_to(&settings, &path).unwrap();
    let loaded = load_from(&path);
    assert_eq!(loaded.ordered_place_paths(&defaults), vec![proj, docs, desk, dl]);
}

#[test]
fn options_go_back_to_their_default() {
    let mut s = Settings::default();
    s.density = "compact".into();
    s.accent = Some("#ff0000".into());
    s.show_hidden = !s.show_hidden;
    let keys = ["density", "accent", "theme"];
    assert_eq!(s.changed(&keys), ["density", "accent"]);
    let back = s.with_defaults(&keys);
    assert!(back.changed(&keys).is_empty());
    assert_eq!(back.show_hidden, s.show_hidden, "the rest stays");
}

#[test]
fn toolbar_order_survives_unknown_and_missing_items() {
    let mut s = Settings::default();
    assert_eq!(s.toolbar_items().len(), TOOLBAR.len());
    s.move_toolbar_item(0, 4);
    assert_eq!(s.toolbar_items()[4].0, "navigation");
    s.toolbar_order = vec!["gone".into(), "previewer".into(), "previewer".into()];
    let ids: Vec<_> = s.toolbar_items().iter().map(|i| i.0).collect();
    assert_eq!(ids.len(), TOOLBAR.len(), "{ids:?}");
    for (id, _) in TOOLBAR {
        s.set_toolbar_item(id, true);
        assert!(s.toolbar_items().iter().any(|i| i.0 == id && i.2));
        s.set_toolbar_item(id, false);
        assert_eq!(s.toolbar_items().iter().any(|i| i.0 == id && i.2), id == "path");
    }
}

#[test]
fn sidebar_sections_move() {
    let mut s = Settings::default();
    s.move_section("devices", -9);
    assert_eq!(s.sections()[0], "devices");
    s.section_order = vec!["x".into(), "starred".into(), "starred".into()];
    assert_eq!(s.sections().len(), SECTIONS.len());
}

#[test]
fn old_files_migrate_and_broken_ones_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    fs::write(&path, "theme = \"dracula\"\n[folder_views]\n\"/pics\" = \"grid\"\n").unwrap();
    let (s, problem) = load_checked(&path);
    assert_eq!(problem, None);
    assert_eq!((s.theme.as_str(), s.schema, s.welcomed), ("dracula", SCHEMA, true));
    assert_eq!(
        s.view_for(Path::new("/pics")),
        ViewMode::Grid,
        "views migrate losslessly"
    );
    assert!(dir.path().join("settings.toml.v1.bak").exists());

    fs::write(&path, "show_hidden = true\ntext_size = \"big\"\n").unwrap();
    let (s, problem) = load_checked(&path);
    assert_eq!(s, Settings::default());
    let problem = problem.unwrap();
    assert!(problem.contains("line 2") && problem.contains("text_size"), "{problem}");
    assert!(dir.path().join("settings.toml.broken").exists());
}

#[test]
fn a_bundle_moves_preferences_and_not_paths() {
    let dir = tempfile::tempdir().unwrap();
    let themes = dir.path().join("themes");
    fs::create_dir(&themes).unwrap();
    fs::write(themes.join("mine.toml"), "name = \"Mine\"").unwrap();
    let mut s = Settings {
        text_size: 125,
        favorites: vec!["/secret".into()],
        indexed_folders: vec!["/secret".into()],
        ..Settings::default()
    };
    s.folder_views.insert("/secret".into(), ViewMode::Grid);
    let file = dir.path().join("ferret-settings.toml");
    Bundle::collect(&s, Some(&themes)).save(&file).unwrap();
    assert!(!fs::read_to_string(&file).unwrap().contains("secret"));
    let bundle = Bundle::load(&file).unwrap();
    assert_eq!(bundle.themes["mine"], "name = \"Mine\"");
    let mut other = Settings {
        favorites: vec!["/mine".into()],
        ..Settings::default()
    };
    other.import(bundle.settings);
    assert_eq!(other.text_size, 125);
    assert_eq!(other.favorites, [PathBuf::from("/mine")]);
    fs::write(&file, "name = \"x\"").unwrap();
    assert!(Bundle::load(&file).is_err());
    fs::write(&file, "ferret_profile = 1\n[themes]\n\"../x\" = \"\"").unwrap();
    assert!(Bundle::load(&file).is_err());
}

#[test]
fn folder_order_and_forget() {
    let mut s = Settings::default();
    let dir = Path::new("/downloads");
    s.folder_sorts.insert(
        "/downloads".into(),
        FolderSort {
            key: SortKey::Modified,
            dir: SortDir::Desc,
        },
    );
    assert_eq!(s.sort_for(Some(dir)).key, SortKey::Modified);
    assert_eq!(s.sort_for(None).key, SortKey::Name);
    assert!(s.has_profile(dir));
    s.forget_folder(dir);
    assert!(!s.has_profile(dir));
}

#[test]
fn old_settings_files_get_default_layout() {
    let s: Settings = toml::from_str("theme = \"dracula\"\n").unwrap();
    assert!(s.toolbar.navigation && !s.toolbar.terminal);
    assert!(s.status_bar.free_space && s.sidebar_sections.devices);
    let s: Settings = toml::from_str("[toolbar]\nfilter = false\n").unwrap();
    assert!(!s.toolbar.filter && s.toolbar.view_switcher);
}

#[test]
fn view_is_inherited_by_subfolders_until_they_choose() {
    let mut s = Settings::default();
    s.apply_view_to_subfolders(Path::new("/photos"), ViewMode::Grid);
    assert_eq!(s.view_for(Path::new("/photos/2024/trip")), ViewMode::Grid);
    assert_eq!(s.view_for(Path::new("/docs")), ViewMode::List);
    s.folder_views.insert("/photos/2024".into(), ViewMode::Columns);
    assert_eq!(s.view_for(Path::new("/photos/2024")), ViewMode::Columns);
    assert_eq!(s.view_for(Path::new("/photos/2023")), ViewMode::Grid);
}

#[test]
fn a_folder_next_to_the_program_makes_it_portable() {
    let dir = tempfile::tempdir().unwrap();
    let (stick, mount) = (dir.path().join("stick"), dir.path().join("mount"));
    let data = stick.join(PORTABLE);
    fs::create_dir_all(&stick).unwrap();
    let exe = stick.join("ferret-rs");
    assert_eq!(portable_next_to(&exe, None), None);
    fs::create_dir(&data).unwrap();
    assert_eq!(portable_next_to(&exe, None), Some(data.clone()));
    // An AppImage: next to its file, and only when it is this one.
    let image = Some((mount.clone(), stick.join("Ferret.AppImage")));
    assert_eq!(
        portable_next_to(&mount.join("usr/bin/ferret-rs"), image.clone()),
        Some(data)
    );
    assert_eq!(portable_next_to(Path::new("/usr/bin/ferret-rs"), image), None);
}
