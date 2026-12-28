//! What is reached with Tab has a name, on every screen: a screen reader has nothing else to say.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::collections::BTreeSet;
use std::fs;
use std::time::Duration;

use crisol::egui::{self, Role, accesskit::Action};
use egui_kittest::Harness;
use egui_kittest::kittest::NodeT;
use ferret_app::App;
use ferret_app::app::SettingsPage;
use ferret_app::commands::Command;
use ferret_app::tab::Location;
use ferret_core::settings::ViewMode;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..12 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// Those of a screen without a name, by what they are and where.
fn nameless(h: &Harness<'_, App>, screen: &str, found: &mut BTreeSet<String>) {
    let named = |text: Option<String>| text.is_some_and(|t| t.chars().any(char::is_alphanumeric));
    let mut seen = 0;
    for node in h.root().children_recursive() {
        let n = node.accesskit_node();
        let data = n.data();
        let bars = matches!(n.role(), Role::ScrollBar | Role::Window);
        if !data.supports_action(Action::Focus) || n.is_hidden() || bars {
            continue;
        }
        seen += 1;
        // The bar of the window, of crisol, has its own way.
        let title = n.role() == Role::Unknown && node.rect().top() < 4.0;
        // What a label says is its value.
        if title || (n.role() == Role::Label && named(n.value())) {
            continue;
        }
        if !named(n.label()) && !named(data.placeholder().map(str::to_owned)) {
            let r = node.rect();
            found.insert(format!(
                "{screen}: {:?} {:?} at {:.0},{:.0} of {:.0}x{:.0}",
                n.role(),
                n.label().or(n.value()),
                r.left(),
                r.top(),
                r.width(),
                r.height()
            ));
        }
    }
    assert!(seen > 3, "{screen}: nothing to reach");
}

#[test]
fn everything_that_is_reached_has_a_name() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(root.join("folder/inner")).unwrap();
    for n in ["alpha.txt", "beta.txt", "gamma.md", "folder/one.txt"] {
        fs::write(root.join(n), n.repeat(20)).unwrap();
    }
    let picture = image::RgbImage::from_pixel(60, 40, image::Rgb([200, 90, 40]));
    picture.save(root.join("picture.png")).unwrap();
    let (dir, cfg) = (root.clone(), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    settle(&mut h);
    let ctx = h.ctx.clone();
    let mut found = BTreeSet::new();
    let mut all = |h: &mut Harness<'_, App>, name: &str| {
        settle(h);
        nameless(h, name, &mut found);
    };
    for view in [ViewMode::List, ViewMode::Grid, ViewMode::Columns, ViewMode::Map] {
        h.state_mut().handle(&ctx, Command::SetView(view));
        all(&mut h, &format!("{view:?}"));
    }
    h.state_mut().handle(&ctx, Command::SetView(ViewMode::List));
    h.state_mut().settings.show_preview = true;
    for file in ["alpha.txt", "gamma.md", "picture.png", "folder"] {
        h.state_mut().tab_mut().selected = [root.join(file)].into_iter().collect();
        settle(&mut h);
        all(&mut h, file);
    }
    h.state_mut().tab_mut().selected = [root.join("picture.png")].into_iter().collect();
    settle(&mut h);
    h.state_mut().handle(&ctx, Command::TogglePreviewLightbox);
    all(&mut h, "lightbox");
    h.state_mut().handle(&ctx, Command::TogglePreviewLightbox);
    h.state_mut().handle(&ctx, Command::ToggleSplit);
    all(&mut h, "split");
    h.state_mut().handle(&ctx, Command::ToggleSplit);
    h.state_mut().navigate(Location::MyPc);
    all(&mut h, "my pc");
    h.state_mut().navigate(Location::Dir(root.clone()));
    h.state_mut().settings_open = true;
    use SettingsPage::{Appearance, Behavior, Copy, General, Plugins, Shortcuts};
    for page in [Appearance, Behavior, Copy, General, Plugins, Shortcuts] {
        h.state_mut().settings_page = page;
        all(&mut h, &format!("settings {page:?}"));
    }
    h.state_mut().settings_open = false;
    settle(&mut h);
    let both = [root.join("alpha.txt"), root.join("beta.txt")];
    h.state_mut().tab_mut().selected = both.into_iter().collect();
    for command in [
        Command::CommandPalette,
        Command::BatchRename,
        Command::CompareFiles,
        Command::CompressTo,
        Command::Attributes,
        Command::Details,
        Command::AutomationRules,
        Command::UndoHistory,
        Command::ConnectServer(None),
        Command::CustomizeToolbar,
        Command::SaveWorkspace,
        Command::CheatSheet,
        Command::About,
        Command::Guide,
        Command::Welcome,
        Command::Feedback,
        Command::Diagnostics,
    ] {
        let name = format!("{command:?}");
        h.state_mut().handle(&ctx, command);
        all(&mut h, &name);
        for _ in 0..2 {
            h.key_press(egui::Key::Escape);
            settle(&mut h);
        }
    }
    let list: Vec<_> = found.into_iter().collect();
    assert!(list.is_empty(), "{} without a name:\n{}", list.len(), list.join("\n"));
}

/// What a screen reader has in focus.
fn told(h: &Harness<'_, App>) -> String {
    let all: Vec<_> = h.root().children_recursive().collect();
    let on = all.iter().find(|n| n.accesskit_node().is_focused());
    let node = on.map(|n| n.accesskit_node());
    node.and_then(|n| n.label().or(n.value())).unwrap_or_default()
}

#[test]
fn the_file_of_the_cursor_and_the_command_of_the_palette_are_said() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    for n in ["alpha.txt", "beta.txt"] {
        fs::write(root.join(n), n).unwrap();
    }
    let cfg = tmp.path().join("cfg");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(root), Some(cfg)));
    settle(&mut h);
    for file in ["alpha.txt", "beta.txt"] {
        h.key_press(egui::Key::ArrowDown);
        settle(&mut h);
        assert!(told(&h).contains(file), "{file}: {}", told(&h));
    }
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::CommandPalette);
    settle(&mut h);
    let first = told(&h);
    h.key_press(egui::Key::ArrowDown);
    settle(&mut h);
    assert!(
        !first.is_empty() && !told(&h).is_empty() && told(&h) != first,
        "{first}"
    );
}

/// The tests have it by themselves, so only this sees that the program lost it.
#[test]
fn the_program_is_built_with_what_screen_readers_read() {
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains(r#"features = ["accesskit"]"#));
}
