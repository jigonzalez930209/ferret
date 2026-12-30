//! Ferret as the Open and Save window of another program.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crisol::egui::{self, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::chooser_ui::Slot;
use ferret_app::commands::Command;
use ferret_core::chooser::{Choice, Filter, Request, Rule, What, uri_of};

struct Asked {
    h: Harness<'static, App>,
    slot: Slot,
    files: PathBuf,
    tmp: tempfile::TempDir,
}

fn ask(mut request: Request) -> Asked {
    let tmp = tempfile::tempdir().unwrap();
    let files = tmp.path().join("files");
    fs::create_dir_all(files.join("inside")).unwrap();
    for name in ["a.png", "b.png", "note.txt"] {
        fs::write(files.join(name), name).unwrap();
    }
    fs::write(files.join("inside/deep.png"), "x").unwrap();
    request.folder.get_or_insert_with(|| files.clone());
    let slot = Slot::default();
    let (cfg, answer) = (tmp.path().join("cfg"), slot.clone());
    fs::create_dir_all(&cfg).unwrap();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1040.0, 700.0))
        .with_step_dt(0.02)
        .build_eframe(move |cc| App::to_choose(&cc.egui_ctx, request, Some(cfg), answer));
    until(&mut h, |h| !h.state().tab().entries.is_empty());
    h.run_steps(3);
    Asked { h, slot, files, tmp }
}

fn until(h: &mut Harness<'_, App>, mut so: impl FnMut(&mut Harness<'_, App>) -> bool) {
    let begun = Instant::now();
    while !so(h) {
        assert!(begun.elapsed() < Duration::from_secs(20));
        h.step();
        std::thread::sleep(Duration::from_millis(3));
    }
}

impl Asked {
    fn seen(&self) -> Vec<String> {
        let tab = self.h.state().tab();
        (0..tab.visible.len())
            .filter_map(|i| tab.visible_entry(i))
            .map(|e| e.name.to_string())
            .collect()
    }

    fn select(&mut self, names: &[&str]) {
        let paths = names.iter().map(|n| self.files.join(n)).collect();
        self.h.state_mut().tab_mut().selected = paths;
        self.h.run_steps(2);
    }

    fn press(&mut self, button: &str) {
        self.h.query_all_by_label(button).last().unwrap().click();
        self.h.run_steps(3);
    }

    fn uris(&self) -> Option<Vec<String>> {
        self.slot.lock().unwrap().as_ref().map(|a| a.uris.clone())
    }

    fn shot(&mut self, name: &str) {
        if let Ok(dir) = std::env::var("FERRET_SHOTS") {
            self.h.run_steps(20);
            let image = self.h.render().unwrap();
            image.save(Path::new(&dir).join(name)).unwrap();
        }
    }
}

fn pictures() -> Vec<Filter> {
    let of = |name: &str, rule: &str| Filter {
        name: name.into(),
        rules: vec![Rule::Name(rule.into())],
    };
    vec![of("Pictures", "*.png"), of("Everything", "*")]
}

#[test]
fn opens_what_the_program_takes() {
    let mut a = ask(Request {
        multiple: true,
        filters: pictures(),
        choices: vec![Choice {
            id: "ro".into(),
            label: "Only to read".into(),
            options: Vec::new(),
            value: String::new(),
        }],
        ..Default::default()
    });
    assert_eq!(a.seen(), ["inside", "a.png", "b.png"]);
    a.shot("choose-open.png");
    a.press("Open");
    assert_eq!(a.uris(), None, "nothing is selected");
    a.press("Only to read");
    a.select(&["a.png", "b.png"]);
    a.press("Open");
    let both = ["a.png", "b.png"].map(|n| uri_of(&a.files.join(n)));
    assert_eq!(a.uris().unwrap(), both);
    let answer = a.slot.lock().unwrap().clone().unwrap();
    assert_eq!((answer.filter, answer.choices["ro"].as_str()), (Some(0), "true"));
    let kept = fs::read_to_string(a.tmp.path().join("cfg/chooser-folder")).unwrap();
    assert_eq!(Path::new(&kept), a.files);
    assert!(
        a.h.state().settings.open_tabs.is_empty(),
        "the tabs of the session stay"
    );
}

#[test]
fn a_folder_opens_and_a_file_answers() {
    let mut a = ask(Request::default());
    let inside = a.files.join("inside");
    a.h.state_mut().open(inside.clone());
    until(&mut a.h, |h| h.state().tab().entries.len() == 1);
    assert_eq!(a.uris(), None);
    a.h.state_mut().open(inside.join("deep.png"));
    assert_eq!(a.uris().unwrap(), [uri_of(&inside.join("deep.png"))]);
}

#[test]
fn one_file_is_not_two() {
    let mut a = ask(Request::default());
    a.select(&["a.png", "b.png"]);
    a.press("Open");
    assert_eq!(a.uris(), None);
    a.h.key_press(Key::Escape);
    a.h.run_steps(2);
    assert_eq!(a.uris(), Some(Vec::new()), "Escape is no");
}

#[test]
fn saves_with_a_name_and_asks_before_it_replaces() {
    let mut a = ask(Request {
        what: What::Save,
        name: "new.txt".into(),
        ..Default::default()
    });
    a.shot("choose-save.png");
    a.select(&["note.txt"]);
    assert_eq!(a.h.state().chooser.as_ref().unwrap().name, "note.txt");
    a.press("Save");
    assert_eq!(a.uris(), None);
    a.shot("choose-replace.png");
    a.press("Cancel");
    assert_eq!(a.uris(), None, "that was no to the question");
    a.press("Save");
    a.press("Replace");
    assert_eq!(a.uris().unwrap(), [uri_of(&a.files.join("note.txt"))]);
}

#[test]
fn the_name_is_written_at_once() {
    let mut a = ask(Request {
        what: What::Save,
        name: "new.txt".into(),
        ..Default::default()
    });
    // Only the name is selected, and not its ending.
    a.h.event(egui::Event::Text("mine".into()));
    a.h.run_steps(2);
    a.h.key_press(Key::Enter);
    a.h.run_steps(3);
    assert_eq!(a.uris().unwrap(), [uri_of(&a.files.join("mine.txt"))]);
}

#[test]
fn folders_and_many_files() {
    let mut a = ask(Request {
        folders: true,
        ..Default::default()
    });
    assert_eq!(a.seen(), ["inside"], "only folders");
    a.press("Select");
    assert_eq!(a.uris().unwrap(), [uri_of(&a.files)], "the folder in front");

    let mut a = ask(Request {
        what: What::SaveMany,
        folders: true,
        files: vec!["note.txt".into(), "../out.txt".into()],
        ..Default::default()
    });
    let ctx = a.h.ctx.clone();
    a.h.state_mut().accept_choice(&ctx);
    let got = a.uris().unwrap();
    assert_eq!(got.len(), 2);
    assert_ne!(got[0], uri_of(&a.files.join("note.txt")), "nothing is written over");
    assert_eq!(got[1], uri_of(&a.files.join("out.txt")), "always in that folder");
    a.h.state_mut().handle(&ctx, Command::OpenSelection);
}
