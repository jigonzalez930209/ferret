//! What other programs add to the right-click menu, with a program that answers like the
//! second Ferret of Windows.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;

const ANSWER: &str = r#"{"items":[{"id":1,"label":"&Open","verb":"open","enabled":true},
{"id":2,"label":"7-Zip","enabled":true,"children":[{"id":3,"label":"Add to &archive…","enabled":true}]},
{"id":4,"label":"Scan with it","enabled":true}]}"#;

fn harness(tmp: &Path) -> (Harness<'static, App>, PathBuf) {
    let work = tmp.join("work");
    fs::create_dir_all(&work).unwrap();
    fs::write(work.join("alpha.txt"), "alpha\n").unwrap();
    let heard = tmp.join("heard");
    let program = tmp.join("menu.sh");
    let answer = ANSWER.replace('\n', "");
    let script = format!(
        "#!/bin/sh\nread -r q\necho \"$q\" > '{}'\necho '{answer}'\nread -r order && echo \"$order\" > '{}'\n",
        tmp.join("asked").display(),
        heard.display()
    );
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let config = tmp.join("config");
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 760.0))
        .build_eframe(move |cc| {
            let mut app = App::with_config_dir(&cc.egui_ctx, Some(work), Some(config));
            app.other_programs_program = Some(program);
            app
        });
    settle(&mut h);
    (h, heard)
}

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..30 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn what_windows_adds_is_found_in_the_menu_and_run() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut h, heard) = harness(tmp.path());
    h.get_by_label("alpha.txt").click_secondary();
    settle(&mut h);
    assert!(h.query_by_label("Other Programs").is_some(), "no entry for them");
    // Found by typing, with the menu they are in.
    h.get_by_label("Type to find an action").type_text("archive");
    settle(&mut h);
    h.get_by_label("7-Zip: Add to archive…").click();
    for _ in 0..300 {
        h.step();
        if fs::read_to_string(&heard).unwrap_or_default().trim() == r#"{"run":3}"# {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the program was not told what to run");
}

#[test]
fn turned_off_nothing_is_asked() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut h, _) = harness(tmp.path());
    h.state_mut().settings.other_programs_menu = false;
    h.get_by_label("alpha.txt").click_secondary();
    settle(&mut h);
    assert!(h.query_by_label("Other Programs").is_none());
    assert!(h.query_by_label("Looking for other programs…").is_none());
}

#[test]
fn the_empty_space_of_a_folder_has_them_too() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut h, _) = harness(tmp.path());
    h.get_by_label("File list").click_secondary();
    settle(&mut h);
    assert!(h.query_by_label("Other Programs").is_some(), "no entry for them");
    let asked = fs::read_to_string(tmp.path().join("asked")).unwrap();
    assert!(asked.contains(r#""background":true"#), "{asked}");
    assert!(asked.contains("work"), "{asked}");
}
