//! Undo, typing on the list, split folders, search and folder memory, driven as a user
//! would: keys, clicks and the files on disk.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui::{self, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::tab::Location;
use ferret_core::entry::SortKey;
use ferret_core::settings::Typing;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..25 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn until(h: &mut Harness<'_, App>, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..400 {
        h.step();
        if done(h.state()) {
            return settle(h);
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    panic!("timed out: {what}");
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

fn key(h: &mut Harness<'_, App>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

fn type_text(h: &mut Harness<'_, App>, text: &str) {
    for c in text.chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.step();
        h.step();
    }
}

fn setup() -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(root.join("target/deep")).unwrap();
    fs::create_dir_all(root.join("backup")).unwrap();
    for n in ["alpha.txt", "beta.txt", "bravo.md", "zeta 2024.txt"] {
        fs::write(root.join(n), n).unwrap();
    }
    fs::write(root.join("target/deep/notes.txt"), "the needle is here").unwrap();
    let h = open(&tmp, &root);
    (tmp, root, h)
}

fn open(tmp: &tempfile::TempDir, root: &Path) -> Harness<'static, App> {
    let (dir, cfg) = (root.to_path_buf(), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    h.state_mut().settings.show_preview = false;
    settle(&mut h);
    h
}

fn select(h: &mut Harness<'_, App>, root: &Path, names: &[&str]) {
    h.state_mut().tab_mut().selected = names.iter().map(|n| root.join(n)).collect();
}

fn selected(h: &Harness<'_, App>) -> Vec<String> {
    let names = h.state().tab().selected_paths();
    names
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_move_is_undone_redone_and_survives_a_restart() {
    let (tmp, root, mut h) = setup();
    select(&mut h, &root, &["alpha.txt", "beta.txt"]);
    run(&mut h, Command::SetLabel(Some("red".into())));
    run(&mut h, Command::Cut);
    run(&mut h, Command::PasteInto(root.join("backup")));
    until(&mut h, "move", |a| a.journal.undo.len() == 2);
    assert!(root.join("backup/alpha.txt").exists() && !root.join("alpha.txt").exists());
    let label = |h: &Harness<'_, App>, p: PathBuf| h.state().settings.file_labels.get(&*p.to_string_lossy()).cloned();
    assert_eq!(label(&h, root.join("backup").join("alpha.txt")).as_deref(), Some("red"));

    // Another run of Ferret can still take it back, with Ctrl+Z.
    drop(h);
    let mut h = open(&tmp, &root);
    key(&mut h, Modifiers::COMMAND, Key::Z);
    until(&mut h, "undo", |a| a.journal.redo.len() == 1);
    assert!(root.join("alpha.txt").exists() && root.join("beta.txt").exists());
    assert_eq!(label(&h, root.join("alpha.txt")).as_deref(), Some("red"));
    run(&mut h, Command::Redo);
    until(&mut h, "redo", |a| a.journal.redo.is_empty());
    assert!(root.join("backup/beta.txt").exists());

    // Undoing twice more also takes the labels back.
    run(&mut h, Command::Undo);
    until(&mut h, "undo", |a| a.journal.redo.len() == 1);
    run(&mut h, Command::Undo);
    assert_eq!(label(&h, root.join("alpha.txt")), None);
}

#[test]
fn a_copy_over_something_is_not_offered_to_undo() {
    let (_tmp, root, mut h) = setup();
    fs::write(root.join("backup/alpha.txt"), "old").unwrap();
    h.state_mut().settings.copy.conflict = ferret_core::settings::ConflictPolicy::Overwrite;
    select(&mut h, &root, &["alpha.txt"]);
    run(&mut h, Command::Copy);
    run(&mut h, Command::PasteInto(root.join("backup")));
    until(&mut h, "copy", |a| a.copies.iter().all(|c| c.finished()));
    assert_eq!(fs::read_to_string(root.join("backup/alpha.txt")).unwrap(), "alpha.txt");
    assert!(h.state().journal.undo.is_empty());
}

#[test]
fn typing_selects_filters_or_runs_shortcuts() {
    let (_tmp, root, mut h) = setup();
    type_text(&mut h, "br");
    assert_eq!(selected(&h), ["bravo.md"]);
    std::thread::sleep(Duration::from_millis(20));
    h.state_mut().tab_mut().selected.clear();
    for _ in 0..80 {
        h.step();
    }
    // Digits and spaces belong to the name once it has begun, and are labels otherwise.
    type_text(&mut h, "zeta 2");
    assert_eq!(selected(&h), ["zeta 2024.txt"]);
    assert!(h.state().settings.file_labels.is_empty());

    h.state_mut().settings.typing = Typing::Vim;
    for _ in 0..80 {
        h.step();
    }
    type_text(&mut h, "gg");
    assert_eq!(selected(&h), ["backup"]);
    type_text(&mut h, "j");
    assert_eq!(selected(&h), ["target"]);
    type_text(&mut h, "l");
    settle(&mut h);
    assert_eq!(h.state().tab().location, Location::Dir(root.join("target")));
    type_text(&mut h, "h");
    settle(&mut h);
    type_text(&mut h, "gp");
    assert_eq!(h.state().tab().location, Location::MyPc);

    run(&mut h, Command::Go(Location::Dir(root.clone())));
    h.state_mut().settings.typing = Typing::Filter;
    for _ in 0..80 {
        h.step();
    }
    type_text(&mut h, "b");
    settle(&mut h);
    type_text(&mut h, "eta");
    settle(&mut h);
    assert_eq!(h.state().tab().filter, "beta");
}

#[test]
fn backspace_and_single_click_follow_the_settings() {
    let (_tmp, root, mut h) = setup();
    h.state_mut().settings.single_click = true;
    h.get_by_label("target").click();
    settle(&mut h);
    assert_eq!(h.state().tab().location, Location::Dir(root.join("target")));
    run(&mut h, Command::Go(Location::Dir(root.join("target/deep"))));
    run(&mut h, Command::Go(Location::Dir(root.join("backup"))));
    h.state_mut().settings.backspace_back = true;
    key(&mut h, Modifiers::NONE, Key::Backspace);
    assert_eq!(h.state().tab().location, Location::Dir(root.join("target/deep")));
    h.state_mut().settings.backspace_back = false;
    key(&mut h, Modifiers::NONE, Key::Backspace);
    assert_eq!(h.state().tab().location, Location::Dir(root.join("target")));
}

#[test]
fn split_folders_compare_update_follow_and_swap() {
    let (_tmp, root, mut h) = setup();
    fs::create_dir_all(root.join("backup/target")).unwrap();
    fs::write(root.join("backup/extra.txt"), "x").unwrap();
    // The backup of a parent folder cannot be inside it: use two siblings.
    let (left, right) = (root.join("target"), root.join("backup/target"));
    run(&mut h, Command::Go(Location::Dir(left.clone())));
    run(&mut h, Command::OpenInOtherPane(right.clone()));
    assert!(h.state().other.is_some());
    // Few frames: each one is a quarter of a second for the message's own clock.
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::CompareWithNextTab);
    h.step();
    h.step();
    assert!(h.query_by_label_contains("1 only here, 0 only there").is_some());
    let marks = &h.state().compared.as_ref().unwrap().marks;
    assert_eq!(marks[&left.join("deep")], ferret_core::compare::Diff::OnlyLeft);

    run(&mut h, Command::SyncToOther);
    until(&mut h, "plan", |a| a.sync.as_ref().is_some_and(|s| s.plan.is_some()));
    h.get_by_label("Update").click();
    until(&mut h, "copied", |a| {
        a.sync.is_none() && !a.copies.is_empty() && a.copies.iter().all(|c| c.finished())
    });
    assert_eq!(
        fs::read_to_string(right.join("deep/notes.txt")).unwrap(),
        "the needle is here"
    );

    // Both panes move together.
    run(&mut h, Command::ToggleSyncPanes);
    run(&mut h, Command::Go(Location::Dir(left.join("deep"))));
    let other = |h: &Harness<'_, App>| h.state().other.as_ref().unwrap().tabs[0].location.clone();
    assert_eq!(other(&h), Location::Dir(right.join("deep")));
    run(&mut h, Command::Up);
    assert_eq!(other(&h), Location::Dir(right.clone()));

    let side = h.state().focused_right();
    key(&mut h, Modifiers::COMMAND, Key::U);
    assert_ne!(h.state().focused_right(), side, "the folders changed sides");
    assert_eq!(h.state().tab().location, Location::Dir(left));

    run(&mut h, Command::NewTab);
    run(&mut h, Command::MoveTabToOtherPane(1));
    assert_eq!(h.state().other.as_ref().unwrap().tabs.len(), 2);
    assert_eq!(h.state().tabs.len(), 1);
}

#[test]
fn search_inside_files_shows_the_folder_and_removable_filters() {
    let (_tmp, root, mut h) = setup();
    key(&mut h, Modifiers::COMMAND, Key::F);
    h.event(egui::Event::Text("ext:txt content:needle".into()));
    settle(&mut h);
    key(&mut h, Modifiers::NONE, Key::Enter);
    until(&mut h, "search", |a| a.tab().search.as_ref().is_some_and(|s| s.done));
    assert_eq!(h.state().tab().visible.len(), 1);
    h.get_by_label(".txt  ×").click();
    settle(&mut h);
    assert_eq!(h.state().tab().filter, "content:needle");
    until(&mut h, "search", |a| a.tab().search.as_ref().is_some_and(|s| s.done));
    run(&mut h, Command::Reveal(root.join("target/deep/notes.txt")));
    assert_eq!(h.state().tab().location, Location::Dir(root.join("target/deep")));
    assert_eq!(selected(&h), ["notes.txt"]);
}

#[test]
fn a_folder_keeps_its_own_order_until_forgotten() {
    let (_tmp, root, mut h) = setup();
    run(&mut h, Command::ToggleFolderSort);
    run(&mut h, Command::SortBy(SortKey::Modified));
    assert_eq!(h.state().sort().key, SortKey::Modified);
    assert_eq!(h.state().settings.sort_key, SortKey::Name, "the general order stays");
    assert!(h.query_by_label_contains("Own view").is_some());
    run(&mut h, Command::Go(Location::Dir(root.join("target"))));
    assert_eq!(h.state().sort().key, SortKey::Name);
    run(&mut h, Command::Up);
    run(&mut h, Command::ForgetFolder);
    assert_eq!(h.state().sort().key, SortKey::Name);
}

#[test]
fn path_bar_completes_and_lists_neighbours() {
    let (_tmp, root, mut h) = setup();
    run(&mut h, Command::EditPath);
    let typed = format!("{}{}tar", root.display(), std::path::MAIN_SEPARATOR);
    h.state_mut().path_edit = Some(typed);
    settle(&mut h);
    key(&mut h, Modifiers::NONE, Key::Tab);
    let text = h.state().path_edit.clone().unwrap();
    assert_eq!(PathBuf::from(text), root.join("target"));
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(h.state().tab().location, Location::Dir(root.join("target")));

    h.get_by_label(&format!("Folders in {}", root.display())).click();
    settle(&mut h);
    h.get_by_label("backup").click();
    settle(&mut h);
    assert_eq!(h.state().tab().location, Location::Dir(root.join("backup")));
}

#[test]
fn chip_empty_states_and_history() {
    let (_tmp, root, mut h) = setup();
    select(&mut h, &root, &["alpha.txt", "beta.txt", "bravo.md"]);
    for _ in 0..30 {
        h.step();
    }
    let chip = h
        .get_all_by_role(egui::accesskit::Role::Button)
        .find(|n| format!("{n:?}").contains("3 selected"))
        .expect("the chip is there");
    chip.click();
    settle(&mut h);
    assert!(h.query_by_label("2 × .txt").is_some());
    h.get_by_label("Clear Selection").click();
    settle(&mut h);
    assert!(h.state().tab().selected.is_empty());

    for _ in 0..3 {
        run(&mut h, Command::Go(Location::Dir(root.join("backup"))));
        run(&mut h, Command::Go(Location::Dir(root.clone())));
    }
    assert_eq!(h.state().frequent_folders(1), [root.join("backup")]);
    run(&mut h, Command::ClearHistory);
    assert!(h.state().frequent_folders(5).is_empty());

    run(&mut h, Command::Go(Location::Dir(root.join("gone"))));
    assert!(h.query_by_label("Go to the Folder Above").is_some());
}

#[test]
fn dragging_across_a_split_moves_the_file() {
    let (_tmp, root, mut h) = setup();
    run(&mut h, Command::OpenInOtherPane(root.join("backup")));
    settle(&mut h);
    // By its name: from the rest of the row a box is drawn.
    let from = h.get_by_label("alpha.txt").rect().left_center() + egui::vec2(45.0, 0.0);
    let to = egui::pos2(1150.0, 600.0);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    let press = |pressed, pos| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(press(true, from));
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        h.step();
    }
    h.step();
    h.event(press(false, to));
    h.step();
    until(&mut h, "the drop", |_| root.join("backup/alpha.txt").exists());
    assert!(!root.join("alpha.txt").exists(), "same drive: it moves");
}

#[test]
fn rename_rules_are_saved_and_names_edited_as_text() {
    let (_tmp, root, mut h) = setup();
    select(&mut h, &root, &["alpha.txt", "beta.txt"]);
    run(&mut h, Command::Rename);
    {
        let batch = h.state_mut().batch_rename.as_mut().unwrap();
        batch.rules.template = "{name}-{n:02}".into();
        batch.preset_name = "Numbered".into();
    }
    settle(&mut h);
    h.get_by_label("Save Rules").click();
    settle(&mut h);
    assert_eq!(h.state().settings.rename_presets[0].name, "Numbered");
    h.state_mut().batch_rename.as_mut().unwrap().rules = Default::default();
    settle(&mut h);
    h.get_by_label("Numbered").click();
    settle(&mut h);
    h.get_by_label("As text").click();
    settle(&mut h);
    let batch = h.state_mut().batch_rename.as_mut().unwrap();
    assert!(batch.text.as_ref().unwrap().starts_with("alpha-01"), "{:?}", batch.text);
    batch.text = Some("one.txt".into());
    settle(&mut h);
    assert!(h.query_by_label_contains("keep one per line").is_some());
    h.state_mut().batch_rename.as_mut().unwrap().text = Some("one.txt\ntwo.txt".into());
    settle(&mut h);
    h.get_by_label("Rename 2 files").click();
    settle(&mut h);
    assert!(root.join("one.txt").exists() && root.join("two.txt").exists());
}

#[test]
fn a_folder_is_not_pasted_inside_itself() {
    let (_tmp, root, mut h) = setup();
    h.state_mut().tab_mut().selected = [root.join("target"), root.join("alpha.txt")].into_iter().collect();
    run(&mut h, Command::Copy);
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::PasteInto(root.join("target/deep")));
    // Before it goes away.
    h.run_steps(2);
    assert!(
        h.query_all_by_label_contains("cannot be put inside itself")
            .next()
            .is_some()
    );
    until(&mut h, "the file is copied", |_| {
        root.join("target/deep/alpha.txt").is_file()
    });
    // The rest is copied, and nothing starts when there is no rest.
    let copies = h.state().copies.len();
    h.state_mut().tab_mut().selected = [root.join("target")].into_iter().collect();
    run(&mut h, Command::Copy);
    run(&mut h, Command::PasteInto(root.join("target")));
    assert!(h.state().copies.len() <= copies);
    assert!(!root.join("target/target").exists());
}

#[test]
fn the_status_bar_has_no_text_over_another() {
    let (_tmp, root, mut h) = setup();
    h.state_mut().tab_mut().selected = [root.join("alpha.txt")].into_iter().collect();
    let mut there = Vec::new();
    for width in [1600.0, 1000.0, 900.0, 820.0, 740.0, 660.0, 600.0] {
        h.set_size(egui::vec2(width, 700.0));
        settle(&mut h);
        let selected = h.get_by_label_contains("1 selected").rect();
        let hints = h.query_by_label_contains("Ctrl+K Commands").map(|n| n.rect());
        assert!(hints.is_none_or(|r| selected.right() < r.left()), "{width}");
        there.push(hints.is_some());
    }
    assert!(there[0] && !there[6], "{there:?}");
}

#[test]
fn the_keyboard_goes_into_the_settings() {
    let (_tmp, _root, mut h) = setup();
    run(&mut h, Command::Settings);
    type_text(&mut h, "motion");
    settle(&mut h);
    assert!(h.query_by_label("Reduce motion").is_some());
    assert!(h.query_by_label("Follow the system light / dark mode").is_none());
}

#[test]
fn what_is_done_with_files_is_in_the_palette() {
    let (_tmp, root, mut h) = setup();
    run(&mut h, Command::CommandPalette);
    type_text(&mut h, "new fol");
    key(&mut h, Modifiers::NONE, Key::Enter);
    type_text(&mut h, "from the palette");
    key(&mut h, Modifiers::NONE, Key::Enter);
    until(&mut h, "the folder", |_| root.join("from the palette").is_dir());
}

#[test]
fn the_copy_key_takes_the_selected_text_or_the_files() {
    let (_tmp, root, mut h) = setup();
    h.state_mut().settings.show_preview = true;
    select(&mut h, &root, &["beta.txt"]);
    settle(&mut h);
    // Here each press and each release takes a quarter of a second.
    h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 0.6);
    // The rightmost one is in the previewer, and not in the list.
    let title = |h: &Harness<'_, App>, name: &str| {
        let all = h.query_all_by_label(name).map(|n| n.rect());
        all.max_by(|a, b| a.left().total_cmp(&b.left())).unwrap()
    };
    let button = |h: &mut Harness<'_, App>, pos: egui::Pos2, pressed: bool| {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    };
    let click = |h: &mut Harness<'_, App>, at: egui::Pos2, times: usize| {
        h.event(egui::Event::PointerMoved(at));
        h.step();
        for _ in 0..times {
            button(h, at, true);
            button(h, at, false);
            h.step();
        }
    };
    // Whether text was copied with the key.
    let copy = |h: &mut Harness<'_, App>| {
        h.state_mut().clipboard = None;
        h.event(egui::Event::Copy);
        let mut text = false;
        for _ in 0..5 {
            h.step();
            let commands = &h.output().platform_output.commands;
            // Without the clipboard of the system, the files go as their paths.
            text |= commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if !t.contains("files")));
        }
        (text, h.state().clipboard.is_some())
    };
    assert_eq!(copy(&mut h), (false, true), "nothing selected");
    let at = title(&h, "beta.txt").left_center() + egui::vec2(8.0, 0.0);
    click(&mut h, at, 2);
    assert_eq!(copy(&mut h), (true, false), "a word selected");
    settle(&mut h);
    click(&mut h, at, 1);
    assert_eq!(copy(&mut h), (false, true), "only the cursor in it");
    settle(&mut h);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    button(&mut h, at, true);
    h.step();
    let end = at + egui::vec2(30.0, 0.0);
    h.event(egui::Event::PointerMoved(end));
    h.step();
    button(&mut h, end, false);
    h.step();
    assert_eq!(copy(&mut h), (true, false), "some letters, by dragging");
    settle(&mut h);
    click(&mut h, at, 2);
    select(&mut h, &root, &["alpha.txt"]);
    settle(&mut h);
    assert_eq!(copy(&mut h), (false, true), "another file");
}

fn folder_preview(app: &App) -> Option<usize> {
    use ferret_app::preview::Body;
    use ferret_core::preview::Preview;
    match app.preview.loaded.as_ref()?.body.as_ref().ok()? {
        Body::Core(Preview::Folder { entries, .. }) => Some(entries.len()),
        _ => None,
    }
}

/// Issue 54: a new folder looked empty in the previewer after copying files into it.
#[test]
fn the_previewer_sees_what_arrives_in_a_folder() {
    let (_tmp, root, mut h) = setup();
    h.state_mut().settings.show_preview = true;
    let folder = root.join("backup");
    h.state_mut().tab_mut().selected = [folder.clone()].into_iter().collect();
    until(&mut h, "the empty folder", |a| folder_preview(a) == Some(0));

    // Copied by Ferret.
    h.state_mut()
        .start_copy(ferret_copy::Op::Copy, vec![root.join("alpha.txt")], folder.clone());
    until(&mut h, "what Ferret copied", |a| folder_preview(a) == Some(1));

    // Written by another program.
    fs::write(folder.join("other.txt"), "x").unwrap();
    until(&mut h, "what another program wrote", |a| folder_preview(a) == Some(2));

    // And a text that is saved again.
    h.state_mut().tab_mut().selected = [root.join("beta.txt")].into_iter().collect();
    until(&mut h, "the text", |a| {
        a.preview.loaded.as_ref().is_some_and(|l| l.props.size == 8)
    });
    fs::write(root.join("beta.txt"), "longer than before").unwrap();
    until(&mut h, "the text saved again", |a| {
        a.preview.loaded.as_ref().is_some_and(|l| l.props.size == 18)
    });
}

/// Issue 56: when the trash does not take something, it is offered to delete it, and asked.
#[test]
fn what_the_trash_refuses_can_be_deleted_after_asking() {
    let (_tmp, root, mut h) = setup();
    let file = root.join("alpha.txt");
    run(&mut h, Command::DeleteThese(vec![file.clone()]));
    assert!(file.exists(), "nothing is deleted before asking");
    h.get_by_label("Delete permanently?");
    h.get_by_label("Delete").click();
    until(&mut h, "it is deleted", |_| !file.exists());
}

/// What other programs do is seen, and what one was doing is not disturbed.
#[test]
fn a_folder_that_changes_outside_does_not_disturb() {
    let (_tmp, root, mut h) = setup();
    let has = |a: &App, name: &str| a.tab().entries.iter().any(|e| e.name == name);
    let row = h.state().tab().row_of(&root.join("beta.txt"));
    let tab = h.state_mut().tab_mut();
    tab.selected = [root.join("beta.txt")].into_iter().collect();
    tab.cursor = row;
    fs::write(root.join("aaa.txt"), "x").unwrap();
    until(&mut h, "one that comes", |a| has(a, "aaa.txt"));
    assert_eq!(selected(&h), ["beta.txt"]);
    let tab = h.state().tab();
    assert_eq!(
        tab.cursor,
        tab.row_of(&root.join("beta.txt")),
        "the cursor goes with its file"
    );
    fs::write(root.join("beta.txt"), "longer than before").unwrap();
    until(&mut h, "a new size", |a| {
        a.tab().entries.iter().any(|e| e.name == "beta.txt" && e.size == 18)
    });

    // While a name is being written nothing moves, and it is seen afterwards.
    run(&mut h, Command::Rename);
    assert!(h.state().tab().rename.is_some());
    fs::remove_file(root.join("aaa.txt")).unwrap();
    for _ in 0..80 {
        h.step();
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(h.state().tab().rename.is_some());
    assert!(has(h.state(), "aaa.txt"));
    h.state_mut().tab_mut().rename = None;
    until(&mut h, "one that has gone", |a| !has(a, "aaa.txt"));

    // Also in the pane that is not in front.
    run(&mut h, Command::ToggleSplit);
    let other = h.state().other.as_ref().map(|o| o.tabs[o.active].location.clone());
    assert_eq!(other, Some(Location::Dir(root.clone())));
    fs::write(root.join("both.txt"), "x").unwrap();
    until(&mut h, "both panes", |a| {
        let there = a
            .other
            .as_ref()
            .is_some_and(|o| o.tabs[o.active].entries.iter().any(|e| e.name == "both.txt"));
        there && has(a, "both.txt")
    });
}

/// Copies to the same drive go one after another, the last can be put first, and what
/// failed is tried again alone.
#[test]
fn copies_wait_for_their_turn() {
    use ferret_core::settings::{ConflictPolicy, Turns};
    let (tmp, root, mut h) = setup();
    h.state_mut().settings.copy.turns = Turns::Always;
    h.state_mut().settings.copy.conflict = ConflictPolicy::Ask;
    h.state_mut().settings.copy.auto_close_secs = 0;
    let to = |name: &str| {
        let dir = tmp.path().join(name);
        fs::create_dir(&dir).unwrap();
        dir
    };
    let (one, two, three) = (to("one"), to("two"), to("three"));
    // The first one asks, and stays until it is answered.
    fs::write(one.join("alpha.txt"), "old").unwrap();
    // The drives of the computer come late when it is busy, and here any will do.
    let drive = ferret_core::places::Volume {
        label: "Disk".into(),
        mount: tmp.path().to_path_buf(),
        fs_type: "ext4".into(),
        total: 1,
        free: 1,
        is_removable: false,
        kind: Default::default(),
        device: None,
        unmounted: false,
    };
    for dest in [&one, &two, &three] {
        h.state_mut().volumes = vec![drive.clone()];
        h.state_mut()
            .start_copy(ferret_copy::Op::Copy, vec![root.join("alpha.txt")], dest.clone());
    }
    until(&mut h, "the question", |a| {
        a.copies.iter().any(|c| c.conflict.is_some())
    });
    let waiting = |a: &App| -> Vec<bool> { a.copies.iter().map(|c| c.waiting).collect() };
    assert_eq!(waiting(h.state()), [false, true, true]);
    assert_eq!(h.state().copies[1].fraction(), 0.0, "nothing is done yet");
    assert!(!two.join("alpha.txt").exists());
    h.state_mut().copies[2].put_first();
    h.step();
    assert_eq!(h.state().copies[1].dest, three);
    h.state_mut().copies[0].resolve_for_test(ferret_copy::Resolution::Overwrite);
    until(&mut h, "all of them", |a| a.copies.iter().all(|c| c.finished()));
    assert!(two.join("alpha.txt").exists() && three.join("alpha.txt").exists());

    // Two at once when it is said so.
    h.state_mut().settings.copy.turns = Turns::Never;
    h.state_mut()
        .start_copy(ferret_copy::Op::Copy, vec![root.join("beta.txt")], two.clone());
    assert!(!h.state().copies.last().unwrap().waiting);
    until(&mut h, "the last", |a| a.copies.iter().all(|c| c.finished()));
}

#[cfg(unix)]
#[test]
fn what_failed_in_a_copy_is_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let (tmp, root, mut h) = setup();
    let locked = root.join("target/deep/notes.txt");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&locked).is_ok() {
        return; // Nothing is locked for root.
    }
    h.state_mut().settings.copy.retries = 0;
    h.state_mut().settings.copy.auto_close_secs = 0;
    let dest = tmp.path().join("dest");
    fs::create_dir(&dest).unwrap();
    h.state_mut()
        .start_copy(ferret_copy::Op::Copy, vec![root.join("target")], dest.clone());
    until(&mut h, "the end", |a| a.copies.iter().any(|c| c.finished()));
    assert_eq!(h.state().copies[0].summary.as_ref().unwrap().failed, 1);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
    h.get_by_label("Try Again").click();
    until(&mut h, "the second time", |_| {
        dest.join("target/deep/notes.txt").exists()
    });
    let copies = &h.state().copies;
    assert_eq!((copies.len(), copies[0].files.len()), (1, 1), "only what failed");
}
