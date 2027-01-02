//! The drawer, the folders that open while dragging, and the search in the file menus.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crisol::egui::{self, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_app::tab::Location;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..12 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn until(h: &mut Harness<'_, App>, what: &str, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(20), "never: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn open(tmp: &Path, dir: &Path) -> Harness<'static, App> {
    let (dir, config) = (dir.to_path_buf(), tmp.join("config/ferret-rs"));
    let mut settings = ferret_core::settings::load_from(&config.join("settings.toml"));
    settings.show_preview = false;
    settings.welcomed = true;
    ferret_core::settings::save_to(&settings, &config.join("settings.toml")).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(config)));
    settle(&mut h);
    h
}

fn write(path: PathBuf, text: &str) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

fn go(h: &mut Harness<'_, App>, dir: &Path) {
    let ctx = h.ctx.clone();
    h.state_mut()
        .handle(&ctx, Command::Go(Location::Dir(dir.to_path_buf())));
    settle(h);
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

fn select(h: &mut Harness<'_, App>, path: &Path) {
    let tab = h.state_mut().tab_mut();
    tab.selected.clear();
    tab.selected.insert(path.to_path_buf());
}

fn at(h: &Harness<'_, App>, label: &str) -> Pos2 {
    h.get_by_label(label).rect().center()
}

fn button(h: &mut Harness<'_, App>, pos: Pos2, pressed: bool) {
    h.input_mut().events.push(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
}

fn to(h: &mut Harness<'_, App>, pos: Pos2) {
    h.input_mut().events.push(egui::Event::PointerMoved(pos));
    h.step();
}

/// Presses on a file and begins to drag it.
fn drag(h: &mut Harness<'_, App>, label: &str) {
    // A slow computer may still be listing the folder.
    for _ in 0..600 {
        if h.query_by_label(label).is_some() {
            break;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    // By its name: from the empty part of the row a box is drawn to select.
    let from = h.get_by_label(label).rect().left_center() + egui::vec2(40.0, 0.0);
    to(h, from);
    button(h, from, true);
    to(h, from + egui::vec2(12.0, 6.0));
    to(h, from + egui::vec2(20.0, 10.0));
    assert!(h.state().dnd.is_active(), "{label} is dragged");
}

#[test]
fn gathered_from_two_folders_and_copied_to_another() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    let one = write(work.join("a/one.txt"), "one");
    let two = write(work.join("b/two.txt"), "two");
    let dest = work.join("dest");
    fs::create_dir_all(&dest).unwrap();
    let mut h = open(tmp.path(), &work.join("a"));
    select(&mut h, &one);
    run(&mut h, Command::AddToDrawer);
    go(&mut h, &work.join("b"));
    select(&mut h, &two);
    run(&mut h, Command::AddToDrawer);
    // Twice is once.
    run(&mut h, Command::AddToDrawer);
    assert_eq!(h.state().settings.drawer, [one.clone(), two.clone()]);
    go(&mut h, &dest);
    h.get_by_label("Copy All Here").click();
    until(&mut h, "both copied", |_| {
        dest.join("one.txt").exists() && dest.join("two.txt").exists()
    });
    until(&mut h, "the copy ends", |a| a.copies.iter().all(|c| c.finished()));
    assert!(one.exists() && two.exists());
    assert_eq!(h.state().settings.drawer.len(), 2, "a copy leaves them there");

    // It is there in the next session.
    let again = open(tmp.path(), &dest);
    assert_eq!(again.state().settings.drawer.len(), 2);
    assert!(again.query_by_label("In the drawer: one.txt").is_some());
}

#[test]
fn what_is_moved_leaves_the_drawer_and_a_rename_is_followed() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    let one = write(work.join("a/one.txt"), "one");
    let two = write(work.join("a/two.txt"), "two");
    let dest = work.join("dest");
    fs::create_dir_all(&dest).unwrap();
    let mut h = open(tmp.path(), &work.join("a"));
    for path in [&one, &two] {
        select(&mut h, path);
        run(&mut h, Command::AddToDrawer);
    }
    h.get_by_label("Take two.txt out of the drawer").click();
    settle(&mut h);
    assert_eq!(h.state().settings.drawer, std::slice::from_ref(&one));
    go(&mut h, &dest);
    run(&mut h, Command::DrawerMoveHere);
    until(&mut h, "it leaves the drawer", |a| a.settings.drawer.is_empty());
    assert!(!one.exists() && dest.join("one.txt").exists());
    assert!(two.exists());
}

#[test]
fn files_dropped_on_the_drawer_stay_where_they_are() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    let one = write(work.join("one.txt"), "one");
    let mut h = open(tmp.path(), &work);
    assert!(!h.state().settings.drawer_open);
    drag(&mut h, "one.txt");
    settle(&mut h);
    // It offers itself below the files.
    let drawer = egui::pos2(700.0, 712.0);
    to(&mut h, drawer);
    to(&mut h, drawer);
    button(&mut h, drawer, false);
    settle(&mut h);
    assert_eq!(h.state().settings.drawer, std::slice::from_ref(&one));
    assert!(h.state().settings.drawer_open && one.exists());
}

#[test]
fn held_over_a_folder_it_opens_until_the_one_wanted() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    let deep = work.join("alpha/beta/gamma");
    fs::create_dir_all(&deep).unwrap();
    let one = write(work.join("one.txt"), "one");
    let mut h = open(tmp.path(), &work);
    drag(&mut h, "one.txt");
    let alpha = at(&h, "alpha");
    to(&mut h, alpha);
    until(&mut h, "alpha opens", |a| a.dnd.open_folders() == [work.join("alpha")]);
    settle(&mut h);
    // Its only folder is its first row; the next one opens beside it.
    let row = h.state().dnd.place_of(&work.join("alpha/beta")).expect("beta is shown");
    to(&mut h, row);
    until(&mut h, "beta opens", |a| a.dnd.open_folders().len() == 2);
    settle(&mut h);
    let row = h.state().dnd.place_of(&deep).expect("gamma is shown");
    to(&mut h, row);
    to(&mut h, row);
    button(&mut h, row, false);
    until(&mut h, "it is moved", |_| deep.join("one.txt").exists());
    assert!(!one.exists());
    settle(&mut h);
    assert!(h.state().dnd.open_folders().is_empty(), "all closes");
}

#[test]
fn folders_do_not_open_when_it_is_off() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    fs::create_dir_all(work.join("alpha/beta")).unwrap();
    write(work.join("one.txt"), "one");
    let mut h = open(tmp.path(), &work);
    h.state_mut().settings.spring_ms = 0;
    drag(&mut h, "one.txt");
    let alpha = at(&h, "alpha");
    to(&mut h, alpha);
    for _ in 0..12 {
        h.step();
    }
    assert!(h.state().dnd.open_folders().is_empty());
}

fn menu_of(h: &mut Harness<'_, App>, label: &str) {
    h.get_by_label(label).click_secondary();
    settle(h);
}

fn type_text(h: &mut Harness<'_, App>, text: &str) {
    h.input_mut().events.push(egui::Event::Text(text.into()));
    settle(h);
}

#[test]
fn typing_in_a_file_menu_finds_an_action() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    write(work.join("one.txt"), "one");
    write(work.join("paper.txt"), "two");
    let mut h = open(tmp.path(), &work);
    menu_of(&mut h, "one.txt");
    assert!(h.query_by_label("Compress…").is_some());
    type_text(&mut h, "drawer");
    assert!(h.query_by_label("Compress…").is_none());
    assert!(h.query_by_label("Add to the Drawer").is_some());
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().settings.drawer, [work.join("one.txt")]);
    // What was typed was not for the list, and the next menu begins without it.
    assert!(h.state().tab().selected.contains(&work.join("one.txt")));
    menu_of(&mut h, "paper.txt");
    assert!(h.query_by_label("Compress…").is_some());
    type_text(&mut h, "zzz");
    assert!(h.query_by_label("No action with that name").is_some());
}

#[test]
fn the_search_of_a_menu_is_a_box_that_an_input_method_writes_in() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    write(work.join("one.txt"), "one");
    let mut h = open(tmp.path(), &work);
    menu_of(&mut h, "one.txt");
    let field = "Type to find an action";
    assert!(h.get_by_label(field).is_focused(), "it is ready to write in");
    h.get_by_label(field).click();
    settle(&mut h);
    assert!(h.get_by_label(field).is_focused(), "and clicking in it keeps the menu");
    // As Wayland with an input method does it: no key by key.
    h.event(egui::Event::Ime(egui::ImeEvent::Commit("drawer".into())));
    settle(&mut h);
    assert!(h.query_by_label("Compress…").is_none());
    assert!(h.query_by_label("Add to the Drawer").is_some());
    h.key_press(egui::Key::Backspace);
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(h.state().settings.drawer, [work.join("one.txt")]);
}

#[test]
fn a_menu_shortened_by_a_search_grows_back() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    write(work.join("one.txt"), "one");
    let mut h = open(tmp.path(), &work);
    menu_of(&mut h, "one.txt");
    type_text(&mut h, "drawer");
    for _ in 0.."drawer".len() {
        h.key_press(egui::Key::Backspace);
        settle(&mut h);
    }
    // The last one is in sight again, so the pointer reaches it.
    h.get_by_label("Details…").click();
    settle(&mut h);
    assert!(h.state().details.is_some(), "the menu stayed short");
}

#[test]
fn the_compress_window_ends_under_its_buttons() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    write(work.join("one.txt"), "one");
    let mut h = open(tmp.path(), &work);
    menu_of(&mut h, "one.txt");
    h.get_by_label("Compress…").click();
    settle(&mut h);
    let id = egui::Id::unique("ferret-compress");
    let window = h.ctx.memory(|m| m.area_rect(id)).unwrap();
    let button = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Compress")
        .rect();
    let below = window.bottom() - button.bottom();
    assert!(below < 30.0, "a band of {below} points under the buttons");
}

#[test]
fn a_floating_window_closes_with_esc_and_with_a_click_outside() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    write(work.join("one.txt"), "one");
    let mut h = open(tmp.path(), &work);
    let compress = |h: &mut Harness<'_, App>| {
        menu_of(h, "one.txt");
        h.get_by_label("Compress…").click();
        settle(h);
        assert!(h.state().archives.compress.is_some());
    };
    let press = |h: &mut Harness<'_, App>, pos: egui::Pos2| {
        h.hover_at(pos);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            h.step();
        }
        settle(h);
    };
    compress(&mut h);
    let inside = h.get_by_label("Compression").rect().center();
    press(&mut h, inside);
    assert!(h.state().archives.compress.is_some(), "a click inside keeps it");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.state().archives.compress.is_none());
    compress(&mut h);
    press(&mut h, egui::pos2(20.0, 500.0));
    assert!(h.state().archives.compress.is_none(), "a click outside closes it");
}

#[test]
fn a_pinned_action_goes_first() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    write(work.join("one.txt"), "one");
    let mut h = open(tmp.path(), &work);
    let first = |h: &Harness<'_, App>| {
        let entry = h.state().tab().visible_entry(0).cloned().unwrap();
        let menu = h
            .state()
            .item_menu_def(&entry)
            .pinned_first(&h.state().settings.menu_pins);
        match &menu.entries[0] {
            ferret_app::menu::Entry::Item { label, .. } => label.clone(),
            other => panic!("{other:?}"),
        }
    };
    assert_ne!(first(&h), "Compress…");
    menu_of(&mut h, "one.txt");
    let compress = at(&h, "Compress…");
    to(&mut h, compress);
    settle(&mut h);
    h.get_by_label("Pin Compress… at the top").click();
    settle(&mut h);
    assert_eq!(h.state().settings.menu_pins, ["CompressTo"]);
    assert_eq!(first(&h), "Compress…");
    menu_of(&mut h, "one.txt");
    h.get_by_label("Unpin Compress…").click();
    settle(&mut h);
    assert!(h.state().settings.menu_pins.is_empty());
}

#[test]
fn the_menu_is_changed_and_goes_back() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    write(work.join("one.txt"), "one");
    let mut h = open(tmp.path(), &work);
    let layout = &mut h.state_mut().settings.menu_layout;
    layout.hidden.insert("CompressTo".into());
    layout.more.insert("CopyPath".into());
    menu_of(&mut h, "one.txt");
    assert!(h.query_by_label("Compress…").is_none() && h.query_by_label("Copy Path").is_none());
    h.get_by_label("More…").click();
    settle(&mut h);
    assert!(h.query_by_label("Copy Path").is_some(), "the menu grows, and stays");
    assert!(h.query_by_label("Compress…").is_none());
    type_text(&mut h, "compress");
    assert!(h.query_by_label("Compress…").is_some(), "what is hidden is found");
    h.key_press(egui::Key::Escape);
    settle(&mut h);

    menu_of(&mut h, "one.txt");
    h.get_by_label("Change the Right-Click Menu").click();
    settle(&mut h);
    let label = |h: &Harness<'_, App>, name: &str| h.query_all_by_label(name).next().is_some();
    assert!(h.state().settings_open && label(&h, "Move Compress… earlier"));
    h.get_by_label("Move Compress… earlier").click_accesskit();
    settle(&mut h);
    let order = h.state().settings.menu_layout.order.clone();
    let at = |id: &str| order.iter().position(|o| o == id).unwrap();
    assert!(order.len() > 20 && at("CompressTo") > 0, "{order:?}");
    h.get_by_label("Menu as It Came").click_accesskit();
    settle(&mut h);
    assert_eq!(h.state().settings.menu_layout, Default::default());
}

/// A reader of the screen, or a program that moves the mouse, has a hold of the rows.
#[test]
fn the_rows_are_the_same_when_the_drawer_comes_and_goes() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    write(work.join("one.txt"), "one");
    let mut h = open(tmp.path(), &work);
    let row = |h: &Harness<'_, App>| h.get_by_label("one.txt").accesskit_node().id();
    let before = row(&h);
    h.state_mut().settings.drawer_open = true;
    settle(&mut h);
    assert_eq!(row(&h), before);
    h.state_mut().settings.drawer_open = false;
    settle(&mut h);
    assert_eq!(row(&h), before);
}

#[test]
fn the_buttons_do_not_run_into_each_other_in_a_narrow_window() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = open(tmp.path(), tmp.path());
    h.state_mut().settings.show_preview = true;
    for width in [720.0, 800.0, 900.0, 1000.0, 1280.0] {
        h.set_size(egui::vec2(width, 700.0));
        settle(&mut h);
        let new = h.get_by_label("New").rect();
        if let Some(menu) = h.query_by_label("Filter by kind, date, size…") {
            assert!(menu.rect().left() >= new.right(), "{width}: {:?} {new:?}", menu.rect());
        }
    }
}
