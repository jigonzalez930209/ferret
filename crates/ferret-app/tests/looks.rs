//! Pictures of the everyday screens, to look at them: `FERRET_SHOTS=<folder> cargo test
//! -p ferret-app --test looks -- --ignored`. Needs a GPU or a software Vulkan driver.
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
use ferret_app::tab::Location;
use ferret_core::settings::{ViewMode, Workspace};

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..12 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

#[test]
#[ignore = "writes pictures"]
fn everyday_screens() {
    let out = PathBuf::from(std::env::var("FERRET_SHOTS").expect("FERRET_SHOTS"));
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Projects");
    for d in ["design/icons", "backup", "music", "src/bin"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    for (n, size) in [
        ("notes.md", 900),
        ("budget.csv", 12_000),
        ("photo.jpg", 340_000),
        ("main.rs", 2_400),
        ("todo.txt", 80),
    ] {
        fs::write(root.join(n), vec![b'x'; size]).unwrap();
    }
    fs::write(root.join("backup/notes.md"), "x").unwrap();
    for dark in [false, true] {
        let (dir, cfg) = (root.clone(), tmp.path().join(format!("cfg-{dark}")));
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .wgpu()
            .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
        let ctx = h.ctx.clone();
        let theme = if dark {
            crisol::ThemeId::GithubDark
        } else {
            crisol::ThemeId::GithubLight
        };
        h.state_mut().set_builtin_theme(&ctx, theme);
        h.state_mut().settings.toggle_pinned_place(&root.join("music"));
        h.state_mut().settings.place_icons.insert(
            root.join("music").to_string_lossy().into_owned(),
            ("music".into(), "#e5534b".into()),
        );
        settle(&mut h);
        let shot = |h: &mut Harness<'_, App>, name: &str| {
            settle(h);
            let name = format!("{name}-{}.png", if dark { "dark" } else { "light" });
            h.render().unwrap().save(out.join(name)).unwrap();
        };
        h.state_mut().tab_mut().selected = ["notes.md", "budget.csv", "photo.jpg"]
            .iter()
            .map(|n| root.join(n))
            .collect();
        shot(&mut h, "list");
        h.state_mut().handle(&ctx, Command::SetView(ViewMode::Columns));
        shot(&mut h, "columns");
        h.state_mut().handle(&ctx, Command::SetView(ViewMode::List));
        h.state_mut().tab_mut().selected.clear();
        h.state_mut()
            .handle(&ctx, Command::ApplyWorkspace(Box::new(Workspace::builtin()[3].clone())));
        settle(&mut h);
        h.state_mut()
            .handle(&ctx, Command::OpenInOtherPane(root.join("backup")));
        settle(&mut h);
        h.state_mut().handle(&ctx, Command::CompareWithNextTab);
        shot(&mut h, "compare");
        h.state_mut().handle(&ctx, Command::ToggleSplit);
        h.state_mut()
            .handle(&ctx, Command::Go(Location::Dir(root.join("music"))));
        shot(&mut h, "empty");
        h.state_mut()
            .handle(&ctx, Command::Go(Location::Dir(root.join("gone"))));
        shot(&mut h, "missing");
        h.state_mut().handle(&ctx, Command::Go(Location::Dir(root.clone())));
        h.state_mut().handle(&ctx, Command::Welcome);
        shot(&mut h, "welcome");
        h.state_mut().welcome_step = None;
        h.state_mut().handle(&ctx, Command::CheatSheet);
        shot(&mut h, "cheatsheet");
        h.state_mut().cheat_sheet_open = false;
        h.state_mut().handle(&ctx, Command::Guide);
        shot(&mut h, "guide");
        h.state_mut().guide_open = None;
        h.state_mut().handle(&ctx, Command::PlaceIcon(root.join("music")));
        shot(&mut h, "icons");
        h.state_mut().icon_picker = None;
        h.state_mut().settings.advanced_settings = dark;
        for (page, name) in [
            (SettingsPage::Appearance, "set-appearance"),
            (SettingsPage::Behavior, "set-behavior"),
            (SettingsPage::General, "set-general"),
            (SettingsPage::Shortcuts, "set-shortcuts"),
        ] {
            h.state_mut().settings_open = true;
            h.state_mut().settings_page = page;
            shot(&mut h, name);
        }
        let tokens = crisol::theme::current(&ctx);
        h.state_mut().settings.advanced_settings = true;
        h.state_mut().theme_draft = Some(ferret_app::theme_editor::Draft::from_theme("Mine", &tokens, None));
        h.state_mut().settings_page = SettingsPage::Appearance;
        settle(&mut h);
        h.get_by_label("Preview: Before").scroll_to_me();
        shot(&mut h, "theme-editor");
        h.get_by_label("File icons").scroll_to_me();
        h.state_mut().settings.plain_icons = true;
        h.state_mut().apply_appearance(&ctx);
        shot(&mut h, "type");
        h.state_mut().settings_open = false;
        h.state_mut().tab_mut().selected = [root.join("notes.md"), root.join("src")].into();
        h.state_mut().handle(&ctx, Command::Attributes);
        shot(&mut h, "attributes");
    }
}
