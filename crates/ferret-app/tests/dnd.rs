//! End-to-end drag-and-drop tests using `egui_kittest`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::dnd::{CompletedDrop, DropAction};

#[derive(Debug)]
struct TestDroppedFile(PathBuf);

impl egui::DroppedFile for TestDroppedFile {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn make_app(dir: PathBuf, config: PathBuf) -> Harness<'static, App> {
    Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)))
}

#[test]
fn external_drop_on_starred_adds_without_removing_existing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("workspace");
    let folder_a = root.join("alpha");
    let folder_b = root.join("beta");
    fs::create_dir_all(&folder_a).unwrap();
    fs::create_dir_all(&folder_b).unwrap();

    let config = tmp.path().join("config/ferret-rs");
    let mut settings = ferret_core::settings::Settings::default();
    settings.favorites.push(folder_a.clone());
    ferret_core::settings::save_to(&settings, &config.join("settings.toml")).unwrap();

    let mut h = make_app(root, config);
    settle(&mut h);

    let starred_center = h.get_by_label("Starred").rect().center();
    let raw = h.input_mut();
    raw.events.push(egui::Event::PointerMoved(starred_center));
    raw.dropped_files.push(Arc::new(TestDroppedFile(folder_b.clone())));
    settle(&mut h);

    assert!(h.state().settings.is_favorite(&folder_a));
    assert!(h.state().settings.is_favorite(&folder_b));
}

#[test]
fn pin_place_accepts_folders_and_rejects_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("workspace");
    let folder = root.join("projects");
    let file = root.join("notes.txt");
    fs::create_dir_all(&folder).unwrap();
    fs::write(&file, b"hello").unwrap();

    let config = tmp.path().join("config/ferret-rs");
    let mut h = make_app(root, config);
    settle(&mut h);

    // File should be rejected.
    h.state_mut().execute_drop(CompletedDrop {
        action: DropAction::PinPlace,
        paths: vec![file.clone()],
        copy: false,
    });
    assert!(!h.state().settings.is_pinned_place(&file));

    // Folder should be pinned.
    h.state_mut().execute_drop(CompletedDrop {
        action: DropAction::PinPlace,
        paths: vec![folder.clone()],
        copy: false,
    });
    assert!(h.state().settings.is_pinned_place(&folder));
}

#[test]
fn drop_move_and_copy_into_subfolder() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("workspace");
    let dest = root.join("dest");
    let file_move = root.join("move_me.txt");
    let file_copy = root.join("copy_me.txt");
    fs::create_dir_all(&dest).unwrap();
    fs::write(&file_move, b"move").unwrap();
    fs::write(&file_copy, b"copy").unwrap();

    let config = tmp.path().join("config/ferret-rs");
    let mut h = make_app(root, config);
    settle(&mut h);

    h.state_mut().execute_drop(CompletedDrop {
        action: DropAction::MoveInto(dest.clone()),
        paths: vec![file_move.clone()],
        copy: false,
    });
    settle(&mut h);
    assert!(!file_move.exists());
    assert!(dest.join("move_me.txt").exists());

    h.state_mut().execute_drop(CompletedDrop {
        action: DropAction::MoveInto(dest.clone()),
        paths: vec![file_copy.clone()],
        copy: true,
    });
    settle(&mut h);
    assert!(file_copy.exists());
    assert!(dest.join("copy_me.txt").exists());
}

#[test]
fn cross_window_drag_moves_file_to_other_window_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let dir_a = tmp.path().join("win_a");
    let dir_b = tmp.path().join("win_b");
    let file = dir_a.join("shared.txt");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();
    fs::write(&file, b"across").unwrap();

    let config = tmp.path().join("config/ferret-rs");
    let mut win_a = make_app(dir_a, config.clone());
    let mut win_b = make_app(dir_b.clone(), config);
    settle(&mut win_a);
    settle(&mut win_b);

    // Window A starts a local drag and releases outside its own viewport.
    let ctx_a = win_a.ctx.clone();
    win_a.state_mut().dnd.start_local(&ctx_a, vec![file.clone()]);
    win_a.step();
    let raw_a = win_a.input_mut();
    raw_a.events.push(egui::Event::PointerMoved(egui::pos2(-50.0, -50.0)));
    raw_a.events.push(egui::Event::PointerButton {
        pos: egui::pos2(-50.0, -50.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    win_a.step();

    // Window B polls the bus (simulating a different PID) and receives the drop inside its window.
    win_b.state_mut().dnd.poll_bus_sync(std::process::id().wrapping_add(1));
    win_b
        .input_mut()
        .events
        .push(egui::Event::PointerMoved(egui::pos2(600.0, 400.0)));
    settle(&mut win_b);

    assert!(!file.exists());
    assert!(dir_b.join("shared.txt").exists());
}

#[test]
fn reorder_pinned_places_via_command_and_drop() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("workspace");
    let a = root.join("alpha");
    let b = root.join("beta");
    let c = root.join("gamma");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::create_dir_all(&c).unwrap();

    let config = tmp.path().join("config/ferret-rs");
    let settings = ferret_core::settings::Settings {
        pinned_places: vec![a.clone(), b.clone(), c.clone()],
        ..Default::default()
    };
    ferret_core::settings::save_to(&settings, &config.join("settings.toml")).unwrap();

    let mut h = make_app(root, config);
    settle(&mut h);

    let defaults: Vec<PathBuf> = h.state().user_places.iter().map(|p| p.path.clone()).collect();

    // Move alpha down by 1 via Command.
    let ctx = h.ctx.clone();
    h.state_mut().handle(
        &ctx,
        ferret_app::commands::Command::MovePinnedPlace {
            path: a.clone(),
            delta: 1,
        },
    );
    let ordered = h.state().settings.ordered_place_paths(&defaults);
    let pos = |p: &PathBuf| ordered.iter().position(|x| x == p).unwrap();
    assert!(pos(&b) < pos(&a) && pos(&a) < pos(&c));

    // Reorder gamma before the very first place (even above Desktop/Downloads/etc.)!
    if let Some(first_default) = defaults.first() {
        h.state_mut().execute_drop(CompletedDrop {
            action: DropAction::ReorderPinned {
                target: first_default.clone(),
                after: false,
            },
            paths: vec![c.clone()],
            copy: false,
        });
        let ordered = h.state().settings.ordered_place_paths(&defaults);
        assert_eq!(ordered.first(), Some(&c));
    }

    // Reorder alpha before beta via DropAction::ReorderPinned.
    h.state_mut().execute_drop(CompletedDrop {
        action: DropAction::ReorderPinned {
            target: b.clone(),
            after: false,
        },
        paths: vec![a.clone()],
        copy: false,
    });
    let ordered = h.state().settings.ordered_place_paths(&defaults);
    let pos = |p: &PathBuf| ordered.iter().position(|x| x == p).unwrap();
    assert!(pos(&a) < pos(&b));
}

#[test]
fn alt_tab_focus_loss_preserves_cross_window_drag() {
    let tmp = tempfile::tempdir().unwrap();
    let dir_a = tmp.path().join("win_a");
    let dir_b = tmp.path().join("win_b");
    let file = dir_a.join("handoff.txt");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();
    fs::write(&file, b"alt-tab").unwrap();

    let config = tmp.path().join("config/ferret-rs");
    let mut win_a = make_app(dir_a, config.clone());
    let mut win_b = make_app(dir_b.clone(), config);
    settle(&mut win_a);
    settle(&mut win_b);

    // Window A starts a local drag, then loses focus (simulating Alt+Tab).
    let ctx_a = win_a.ctx.clone();
    win_a.state_mut().dnd.start_local(&ctx_a, vec![file.clone()]);
    win_a.step();
    win_a.input_mut().focused = false;
    win_a.step();

    // Window B polls the bus (different PID), receives the handoff session, and clicks to drop.
    win_b.state_mut().dnd.poll_bus_sync(std::process::id().wrapping_add(1));
    assert!(
        win_b.state().dnd.remote_session.as_ref().is_some_and(|s| s.handoff),
        "handoff session must survive focus loss"
    );

    let raw_b = win_b.input_mut();
    raw_b.focused = true;
    raw_b.events.push(egui::Event::PointerMoved(egui::pos2(600.0, 400.0)));
    raw_b.events.push(egui::Event::PointerButton {
        pos: egui::pos2(600.0, 400.0),
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    win_b.step();
    let raw_b = win_b.input_mut();
    raw_b.events.push(egui::Event::PointerButton {
        pos: egui::pos2(600.0, 400.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    settle(&mut win_b);

    assert!(!file.exists());
    assert!(dir_b.join("handoff.txt").exists());
}

#[test]
fn alt_tab_implicit_grab_release_in_source_window_drops_into_focused_target() {
    let tmp = tempfile::tempdir().unwrap();
    let dir_a = tmp.path().join("win_a");
    let dir_b = tmp.path().join("win_b");
    let file = dir_a.join("grab.txt");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_b).unwrap();
    fs::write(&file, b"grab").unwrap();

    let config = tmp.path().join("config/ferret-rs");
    let mut win_a = make_app(dir_a, config.clone());
    let mut win_b = make_app(dir_b.clone(), config);
    settle(&mut win_a);
    settle(&mut win_b);

    // Window A starts dragging, then loses focus via WindowFocused(false) (Alt+Tab).
    let ctx_a = win_a.ctx.clone();
    win_a.state_mut().dnd.start_local(&ctx_a, vec![file.clone()]);
    win_a.step();
    let raw_a = win_a.input_mut();
    raw_a.focused = false;
    raw_a.events.push(egui::Event::WindowFocused(false));
    win_a.step();

    // Implicit pointer grab on Wayland/X11 delivers the mouse-up to Window A!
    let raw_a = win_a.input_mut();
    raw_a.focused = false;
    raw_a.events.push(egui::Event::PointerButton {
        pos: egui::pos2(200.0, 200.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    win_a.step();

    // Window B is focused and polls the bus (even without a pointer move inside Window B).
    win_b.state_mut().dnd.poll_bus_sync(std::process::id().wrapping_add(1));
    win_b.input_mut().focused = true;
    settle(&mut win_b);

    assert!(!file.exists());
    assert!(dir_b.join("grab.txt").exists());
}
