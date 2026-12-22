//! Every help window, in light and dark; with `FERRET_SHOTS=folder` it saves pictures.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::path::Path;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..12 {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn shot(h: &mut Harness<'_, App>, name: &str) {
    settle(h);
    if let Some(out) = std::env::var_os("FERRET_SHOTS") {
        h.render()
            .unwrap()
            .save(Path::new(&out).join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
fn every_help_window_in_both_themes() {
    for (dark, theme) in [
        (true, crisol::ThemeId::GithubDark),
        (false, crisol::ThemeId::GithubLight),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let (root, cfg) = (tmp.path().join("files"), tmp.path().join("cfg"));
        std::fs::create_dir_all(root.join("music")).unwrap();
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
        let ctx = h.ctx.clone();
        h.state_mut().set_builtin_theme(&ctx, theme);
        settle(&mut h);
        let n = |s: &str| format!("{}-{s}", if dark { "dark" } else { "light" });
        for step in 0..4 {
            h.state_mut().welcome_step = Some(step);
            shot(&mut h, &n(&format!("welcome{step}")));
        }
        h.state_mut().welcome_step = None;
        for page in std::iter::once(None).chain((0..13).map(Some)) {
            h.state_mut().guide_open = Some(ferret_app::help::Guide::at(page));
            shot(&mut h, &n(&page.map_or("guidemap".into(), |p| format!("guide{p}"))));
        }
        h.state_mut().guide_open = None;
        for (command, name) in [
            (Command::CheatSheet, "keys"),
            (Command::Feedback, "feedback"),
            (Command::Diagnostics, "report"),
            (Command::About, "about"),
            (Command::UndoHistory, "undo"),
            (
                Command::Cleanup(ferret_app::cleanup_ui::CleanupTab::Duplicates),
                "cleanup",
            ),
        ] {
            h.state_mut().handle(&ctx, command);
            shot(&mut h, &n(name));
            let app = h.state_mut();
            app.cheat_sheet_open = false;
            app.feedback = None;
            app.diagnostics = None;
            app.about_open = false;
            app.undo_history_open = false;
        }
    }
}

/// Clicking through the help, in a small window and with large letters.
#[test]
fn the_map_leads_to_the_pages() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, cfg) = (tmp.path().join("files"), tmp.path().join("cfg"));
    std::fs::create_dir_all(&root).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(820.0, 600.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Guide);
    shot(&mut h, "small-guidemap");
    h.get_by_label("Views: List, grid, columns and map").click();
    settle(&mut h);
    assert_eq!(h.state().guide_open.as_ref().unwrap().page, Some(4));
    shot(&mut h, "small-guide4");
    // Next and back along the routes.
    h.get_by_label("Search  →").click();
    settle(&mut h);
    assert_eq!(h.state().guide_open.as_ref().unwrap().page, Some(7));
    h.get_by_label("Map").click();
    settle(&mut h);
    assert_eq!(h.state().guide_open.as_ref().unwrap().page, None);
    // Something to try closes the guide and does it.
    h.state_mut().guide_open.as_mut().unwrap().page = Some(10);
    settle(&mut h);
    h.get_by_label("Every Shortcut").click();
    settle(&mut h);
    assert!(h.state().guide_open.is_none() && h.state().cheat_sheet_open);
    shot(&mut h, "small-keys");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(!h.state().cheat_sheet_open);

    h.state_mut().set_text_size(&ctx, 150);
    for step in 0..4 {
        h.state_mut().welcome_step = Some(step);
        shot(&mut h, &format!("large-welcome{step}"));
        let screen = ctx.content_rect();
        let next = h.get_by_label(if step == 3 { "Start" } else { "Next" }).rect();
        assert!(screen.contains_rect(next), "step {step}: {next:?}");
    }
    h.state_mut().welcome_step = None;
    h.state_mut().handle(&ctx, Command::Guide);
    shot(&mut h, "large-guidemap");
}

/// Each installed plugin has its page, with its own help or with what its manifest says.
#[test]
fn installed_plugins_have_their_page() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, cfg) = (tmp.path().join("files"), tmp.path().join("cfg"));
    std::fs::create_dir_all(&root).unwrap();
    let plugin = |id: &str, rest: &str| {
        let dir = tmp.path().join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = format!("id = \"{id}\"\nname = \"The {id}\"\nversion = \"1.2\"\n{rest}");
        std::fs::write(dir.join("plugin.toml"), manifest).unwrap();
        dir
    };
    let helped = plugin(
        "helped",
        "api = 1\ncommand = [\"x\"]\n[[previewers]]\nextensions = [\"abc\"]\n",
    );
    let help = "# Its title\n\nHow to use the zebra. [Views](/explorer/views)\n";
    std::fs::write(helped.join("help.md"), help).unwrap();
    let bare = plugin(
        "bare",
        "description = \"Counts giraffes.\"\napi = 1\ncommand = [\"x\"]\n[[actions]]\nid = \"go\"\ntitle = \"Count them\"\n",
    );
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    let ctx = h.ctx.clone();
    h.state_mut().plugins = vec![
        ferret_plugins::Plugin::load(&helped).unwrap(),
        ferret_plugins::Plugin::load(&bare).unwrap(),
    ];
    h.state_mut().handle(&ctx, Command::Guide);
    settle(&mut h);
    h.get_by_label("The helped: .abc").scroll_to_me();
    settle(&mut h);
    shot(&mut h, "plugin-map");
    h.get_by_label("The helped: .abc").click();
    settle(&mut h);
    assert!(h.query_by_label_contains("How to use the zebra").is_some());
    assert!(
        h.query_by_label_contains("Its title").is_none(),
        "the title is there once"
    );
    shot(&mut h, "plugin-helped");
    h.get_by_label("Switch On").click();
    settle(&mut h);
    assert_eq!(h.state().settings.enabled_plugins, ["helped"]);
    h.get_by_label("Switch Off").click();
    settle(&mut h);
    assert!(h.state().settings.enabled_plugins.is_empty());
    // The one without help, by searching.
    h.state_mut().guide_open.as_mut().unwrap().query = "giraffes".into();
    settle(&mut h);
    h.get_by_label("The bare").click();
    settle(&mut h);
    assert!(h.query_by_label_contains("Counts giraffes").is_some());
    shot(&mut h, "plugin-bare");
    // Uninstalled while its page is open: back to the page about plugins.
    h.state_mut().rediscover_plugins();
    settle(&mut h);
    let page = h.state().guide_open.as_ref().unwrap().page.unwrap();
    assert_eq!(ferret_app::help::PAGES[page].0, "Plugins");
}

/// Pictures of the help of the official plugins: `FERRET_PLUGIN_PATH` is their folder.
#[test]
#[ignore = "needs the official plugins: scripts/test-official-plugins.sh"]
fn official_plugins_bring_their_help() {
    let folder = std::path::PathBuf::from(std::env::var_os("FERRET_PLUGIN_PATH").expect("FERRET_PLUGIN_PATH"));
    let mut plugins: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| ferret_plugins::Plugin::load(&e.unwrap().path()).unwrap())
        .collect();
    plugins.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    let tmp = tempfile::tempdir().unwrap();
    let (root, cfg) = (tmp.path().join("files"), tmp.path().join("cfg"));
    std::fs::create_dir_all(&root).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    let ctx = h.ctx.clone();
    let count = plugins.len();
    h.state_mut().plugins = plugins;
    let first = ferret_app::help::PAGES.len();
    for language in ["en", "es"] {
        ferret_core::i18n::set(ferret_core::i18n::Language::from_code(language).unwrap());
        for p in &h.state().plugins {
            let (id, help) = (&p.manifest.id, p.help(language));
            let help = help.unwrap_or_else(|| panic!("{id} has no help"));
            assert_eq!(
                help.contains("## Qué ves") || help.contains("## Primeros pasos"),
                language == "es",
                "{id}"
            );
        }
        h.state_mut().guide_open = None;
        h.state_mut().handle(&ctx, Command::Guide);
        shot(&mut h, &format!("official-{language}-map"));
        for n in 0..count {
            h.state_mut().guide_open.as_mut().unwrap().page = Some(first + n);
            shot(&mut h, &format!("official-{language}-{n}"));
        }
    }
    ferret_core::i18n::set(ferret_core::i18n::Language::from_code("en").unwrap());
}
