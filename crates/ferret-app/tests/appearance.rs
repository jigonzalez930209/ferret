//! Text size, interface scale and the copier's auto-close, driven through the app.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;

fn harness(tmp: &Path, start: PathBuf) -> Harness<'static, App> {
    let config = tmp.join("config");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(config)));
    settle(&mut h);
    h
}

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..30 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

fn saved(tmp: &Path) -> ferret_core::settings::Settings {
    ferret_core::settings::load_from(&tmp.join("config/settings.toml"))
}

#[test]
fn text_size_scales_only_the_text_and_is_saved() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    let style = crisol::style::get(&h.ctx);
    assert_eq!(style.text_scale(), 1.0, "100 % by default");
    let base = style.font_size(13.0);

    let ctx = h.ctx.clone();
    h.state_mut().set_text_size(&ctx, 125);
    settle(&mut h);
    let style = crisol::style::get(&h.ctx);
    assert_eq!(style.text_scale(), 1.25);
    assert!(style.font_size(13.0) > base * 1.2);
    assert_eq!(h.ctx.zoom_factor(), 1.0, "text size leaves the interface scale alone");
    assert_eq!(ferret_app::fonts::size(&h.ctx, 12.0), style.font_size(12.0));
    // egui's own text styles (status bar, buttons, labels) follow too.
    let small = h.ctx.global_style().text_styles[&egui::TextStyle::Small].size;
    let ppp = h.ctx.pixels_per_point();
    let expected = ferret_app::fonts::snap_to_pixels(11.0 * 1.25, ppp);
    assert!(
        (small - expected).abs() < 0.01,
        "small text is {small}, expected {expected}"
    );
    assert_eq!(saved(tmp.path()).text_size, 125);

    // Larger text makes taller menu rows so labels are not clipped.
    assert!(ferret_app::menu::Menu::row_height(&h.ctx) >= ferret_app::fonts::size(&h.ctx, 12.5) * 1.8);
}

#[test]
fn interface_scale_zooms_everything_from_menu_keys_and_settings() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    assert_eq!(h.ctx.zoom_factor(), 1.0);

    run(&mut h, Command::ZoomIn);
    assert_eq!(h.state().settings.ui_scale, 110);
    assert!((h.ctx.zoom_factor() - 1.1).abs() < 1e-6);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Equals);
    settle(&mut h);
    assert_eq!(h.state().settings.ui_scale, 125);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Minus);
    settle(&mut h);
    assert_eq!(h.state().settings.ui_scale, 110);
    assert_eq!(saved(tmp.path()).ui_scale, 110);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num0);
    settle(&mut h);
    assert_eq!(h.state().settings.ui_scale, 100);
    assert_eq!(h.ctx.zoom_factor(), 1.0);

    // Held at both ends.
    for _ in 0..12 {
        run(&mut h, Command::ZoomOut);
    }
    assert_eq!(h.state().settings.ui_scale, 75);
    for _ in 0..12 {
        run(&mut h, Command::ZoomIn);
    }
    assert_eq!(h.state().settings.ui_scale, 200);
}

#[test]
fn scales_are_restored_on_the_next_start() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config/settings.toml");
    let settings = ferret_core::settings::Settings {
        text_size: 90,
        ui_scale: 150,
        ..Default::default()
    };
    ferret_core::settings::save_to(&settings, &path).unwrap();
    let h = harness(tmp.path(), tmp.path().to_path_buf());
    assert_eq!(crisol::style::get(&h.ctx).text_scale(), 0.9);
    assert!((h.ctx.zoom_factor() - 1.5).abs() < 1e-6);
}

#[test]
fn step_scale_walks_the_offered_scales() {
    use ferret_app::app::step_scale;
    assert_eq!(step_scale(100, 1), 110);
    assert_eq!(step_scale(100, -1), 90);
    assert_eq!(
        step_scale(105, 1),
        110,
        "an unlisted value moves to the next offered one"
    );
    assert_eq!(step_scale(105, -1), 100);
    assert_eq!(step_scale(200, 1), 200);
    assert_eq!(step_scale(75, -1), 75);
}

fn copy_once(h: &mut Harness<'_, App>, tmp: &Path, name: &str) {
    let src = tmp.join(format!("{name}.txt"));
    fs::write(&src, name).unwrap();
    let dest = tmp.join(format!("{name}-dest"));
    fs::create_dir(&dest).unwrap();
    h.state_mut().start_copy(ferret_copy::Op::Copy, vec![src], dest.clone());
    h.step();
    // A busy machine takes its time: what is waited for is the end, not a number of frames.
    let started = std::time::Instant::now();
    while !h.state().copies.iter().all(|c| c.finished()) {
        assert!(started.elapsed() < Duration::from_secs(30), "the copy did not end");
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
    assert!(dest.join(format!("{name}.txt")).exists());
}

/// Steps the harness for about `secs` of egui time.
fn wait(h: &mut Harness<'_, App>, secs: f64) {
    let start = h.ctx.input(|i| i.time);
    while h.ctx.input(|i| i.time) - start < secs {
        h.step();
    }
}

#[test]
fn a_clean_copy_closes_its_window_after_the_delay() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    h.state_mut().settings.copy.auto_close_secs = 1;
    copy_once(&mut h, tmp.path(), "clean");
    assert_eq!(h.state().copies.len(), 1, "still shown right after finishing");
    assert!(h.state().copies[0].finished_cleanly());
    wait(&mut h, 0.4);
    assert_eq!(h.state().copies.len(), 1, "not before the delay");
    wait(&mut h, 1.0);
    assert!(h.state().copies.is_empty(), "closed after the delay");
}

#[test]
fn never_keeps_the_copier_window_open() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    h.state_mut().settings.copy.auto_close_secs = 0;
    copy_once(&mut h, tmp.path(), "kept");
    wait(&mut h, 2.0);
    assert_eq!(h.state().copies.len(), 1);
}

#[test]
fn a_copy_with_failures_stays_open() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    h.state_mut().settings.copy.auto_close_secs = 1;
    copy_once(&mut h, tmp.path(), "partly");
    let copy = &mut h.state_mut().copies[0];
    copy.log.push("partly.txt: permission denied".into());
    assert!(!copy.finished_cleanly());
    wait(&mut h, 2.0);
    assert_eq!(h.state().copies.len(), 1, "errors keep the window for reading");
}

#[test]
fn the_accent_reaches_built_in_and_custom_themes() {
    use crisol::egui::Color32;
    use crisol::{Theme, ThemeId, theme};

    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    let ctx = h.ctx.clone();
    let brand = Color32::from_rgb(0xe0, 0x6c, 0x2b);
    h.state_mut().settings.accent = Some("#e06c2b".into());

    h.state_mut().set_custom_theme(&ctx, "ferret-dark");
    h.state_mut().apply_appearance(&ctx);
    let loaded = h
        .state()
        .custom_themes
        .iter()
        .find(|t| t.id == "ferret-dark")
        .unwrap()
        .clone();
    let expected = ferret_app::themes::to_crisol(&loaded).with_accent(brand);
    let current = theme::current(&ctx);
    assert_eq!(current.accent, expected.accent, "Ferret Dark keeps the chosen accent");
    assert_eq!(current.link, expected.link);
    assert_eq!(current.selection, expected.selection);
    assert_eq!(current.background, expected.background, "the rest of the theme stays");

    h.state_mut().set_builtin_theme(&ctx, ThemeId::GithubLight);
    h.state_mut().apply_appearance(&ctx);
    assert_eq!(theme::current(&ctx).accent, Theme::light().with_accent(brand).accent);
}

#[test]
fn all_themes_switch_cleanly_across_views_and_map_modes() {
    use crisol::{Theme, ThemeId, theme};
    use ferret_app::map::MapMode;
    use ferret_core::settings::ViewMode;

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("workspace");
    fs::create_dir_all(root.join("alpha/nested")).unwrap();
    fs::write(root.join("alpha/nested/data.bin"), vec![1u8; 50_000]).unwrap();
    fs::write(root.join("readme.md"), "# Hello").unwrap();

    let mut h = harness(tmp.path(), root.clone());
    // Select the "alpha" folder to trigger folder preview.
    h.state_mut().tab_mut().selected.insert(root.join("alpha"));
    settle(&mut h);

    // Custom 3-bubble icon rasterizes cleanly.
    let ctx = h.ctx.clone();
    assert!(h.state_mut().icons.texture_sized(&ctx, "bubbles", 16.0).is_some());

    // Every built-in ThemeId switches cleanly with is_dark() parity.
    for id in ThemeId::ALL {
        h.state_mut().set_builtin_theme(&ctx, id);
        settle(&mut h);
        let expected_dark = Theme::for_id(id).is_dark();
        assert_eq!(h.state().is_dark(), expected_dark, "dark parity for {id:?}");
        assert_eq!(
            theme::current(&ctx).is_dark(),
            expected_dark,
            "active ctx parity for {id:?}"
        );
        assert_eq!(saved(tmp.path()).theme, h.state().theme.theme_setting());
    }

    // Bundled custom themes ("ferret-dark", "ferret-light") switch cleanly and pass accessibility checks.
    for custom_id in ["ferret-dark", "ferret-light"] {
        h.state_mut().set_custom_theme(&ctx, custom_id);
        settle(&mut h);
        let loaded = h
            .state()
            .custom_themes
            .iter()
            .find(|t| t.id == custom_id)
            .unwrap()
            .clone();
        let expected_dark = loaded.file.dark;
        assert_eq!(h.state().is_dark(), expected_dark, "custom dark parity for {custom_id}");
        assert!(
            theme::current(&ctx).accessibility_issues().is_empty(),
            "accessibility issues for {custom_id}"
        );
        assert_eq!(saved(tmp.path()).theme, format!("custom:{custom_id}"));

        // Render across all 4 Map modes in both light & dark custom themes without panics.
        h.state_mut().handle(&ctx, Command::SetView(ViewMode::Map));
        for mode in [MapMode::Treemap, MapMode::Rings, MapMode::Icicle, MapMode::Bubbles] {
            h.state_mut().map_mode = mode;
            h.step();
        }
        h.state_mut().handle(&ctx, Command::SetView(ViewMode::List));
    }
}

#[test]
fn session_tabs_sidebar_and_map_mode_restore_on_restart() {
    use ferret_app::map::MapMode;
    let tmp = tempfile::tempdir().unwrap();
    let dir_a = tmp.path().join("alpha");
    let dir_b = tmp.path().join("beta");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();

    {
        let mut h = harness(tmp.path(), dir_a.clone());
        run(&mut h, Command::OpenInNewTab(dir_b.clone()));
        run(&mut h, Command::ToggleSidebar);
        h.state_mut().map_mode = MapMode::Rings;
        h.state_mut().sync_session_state();
        h.state_mut().save_settings();
        settle(&mut h);
    }

    let s = saved(tmp.path());
    assert_eq!(s.open_tabs.len(), 2);
    assert_eq!(s.active_tab, 1);
    assert!(!s.sidebar_open);
    assert_eq!(s.map_mode, "rings");

    let config = tmp.path().join("config");
    let mut h2 = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, None, Some(config)));
    settle(&mut h2);
    let st = h2.state();
    assert_eq!(st.tabs.len(), 2);
    assert_eq!(st.active, 1);
    assert!(!st.sidebar);
    assert_eq!(st.map_mode, MapMode::Rings);
    assert_eq!(st.tab().location.dir(), Some(dir_b.as_path()));
}

#[test]
fn tab_productivity_command_palette_and_marketplace_open() {
    use ferret_app::app::SettingsPage;
    use ferret_app::plugins::PluginTab;

    let tmp = tempfile::tempdir().unwrap();
    let dir_a = tmp.path().join("one");
    let dir_b = tmp.path().join("two");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();

    let mut h = harness(tmp.path(), dir_a.clone());
    run(&mut h, Command::DuplicateTab);
    assert_eq!(h.state().tabs.len(), 2);

    run(&mut h, Command::OpenInNewTab(dir_b.clone()));
    assert_eq!(h.state().tabs.len(), 3);
    assert_eq!(h.state().active, 2);

    run(&mut h, Command::PrevTab);
    assert_eq!(h.state().active, 1);
    run(&mut h, Command::NextTab);
    assert_eq!(h.state().active, 2);

    run(&mut h, Command::CloseCurrentTab);
    assert_eq!(h.state().tabs.len(), 2);
    run(&mut h, Command::ReopenClosedTab);
    assert_eq!(h.state().tabs.len(), 3);
    assert_eq!(h.state().tab().location.dir(), Some(dir_b.as_path()));

    run(&mut h, Command::CommandPalette);
    assert!(h.state().palette_open);
    run(&mut h, Command::CommandPalette);
    assert!(!h.state().palette_open);

    run(&mut h, Command::OpenMarketplace);
    assert!(h.state().settings_open);
    assert_eq!(h.state().settings_page, SettingsPage::Plugins);
    assert_eq!(h.state().plugin_catalog.tab, PluginTab::Marketplace);
}

/// The buttons of a card appear with the pointer over it: nothing else may move.
#[test]
fn marketplace_cards_keep_their_place() {
    use ferret_app::plugins::CatalogEntry;

    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness(tmp.path(), tmp.path().to_path_buf());
    let entry = |id: &str| CatalogEntry {
        id: id.into(),
        name: format!("The {id}"),
        version: "2.0.0".into(),
        description: format!("About {id}."),
        extensions: vec!["abc".into()],
        assets: Default::default(),
        source: (id == "last").then(|| "https://ana.dev/plugins.json".to_owned()),
    };
    let dir = tmp.path().join("old");
    fs::create_dir_all(&dir).unwrap();
    let manifest = "id = \"old\"\nname = \"The old\"\nversion = \"2.0.0\"\napi = 1\ncommand = [\"x\"]\n";
    fs::write(dir.join("plugin.toml"), manifest).unwrap();
    h.state_mut().plugins = vec![ferret_plugins::Plugin::load(&dir).unwrap()];
    h.state_mut().plugin_catalog.fetched_once = true;
    h.state_mut().plugin_catalog.entries = ["new", "old", "last"].map(entry).into();
    run(&mut h, Command::OpenMarketplace);
    let places = |h: &Harness<'_, App>| {
        ["About new.", "About old.", "About last.", "Installed"].map(|l| h.get_all_by_label(l).next().unwrap().rect())
    };
    settle(&mut h);
    let before = places(&h);
    for (n, over) in ["About new.", "About old."].into_iter().enumerate() {
        h.get_by_label(over).hover();
        settle(&mut h);
        assert_eq!(places(&h), before, "with the pointer on {over}");
        if let Some(out) = std::env::var_os("FERRET_SHOTS") {
            let file = Path::new(&out).join(format!("marketplace-{n}.png"));
            h.render().unwrap().save(file).unwrap();
        }
    }
    // One of another catalog says so, and a wrong key is explained.
    assert!(
        h.query_all_by_label("Not official: https://ana.dev/plugins.json")
            .next()
            .is_some()
    );
    h.get_by_label("Catalogs of others").scroll_to_me();
    settle(&mut h);
    h.get_by_label("Catalogs of others").click();
    settle(&mut h);
    settle(&mut h);
    h.get_by_label("Add Catalog").scroll_to_me();
    settle(&mut h);
    h.get_by_label("Add Catalog").click();
    settle(&mut h);
    assert!(h.query_all_by_label("Catalog URL must use HTTPS").next().is_some());
    let wrong = h.state_mut().add_plugin_catalog("https://ana.dev/plugins.json", "abc");
    assert!(wrong.unwrap_err().contains("64"));
    if let Some(out) = std::env::var_os("FERRET_SHOTS") {
        h.render().unwrap().save(Path::new(&out).join("catalogs.png")).unwrap();
    }
}
