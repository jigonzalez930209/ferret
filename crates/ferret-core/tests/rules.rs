#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ferret_core::rules::{self, Condition, Rule, RuleAction};
use ferret_core::usage::FileKind;
use ferret_core::worker::Cancel;

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn age(path: &Path, days: u64) {
    let f = fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(days * 86_400))
        .unwrap();
}

fn downloads(root: &Path) -> PathBuf {
    let d = root.join("Downloads");
    write(&d.join("photo.JPG"), b"jpg");
    write(&d.join("report.pdf"), &[0u8; 2_000_000]);
    write(&d.join("song.mp3"), b"mp3");
    write(&d.join("movie.mkv.part"), b"partial");
    write(&d.join(".hidden"), b"h");
    fs::create_dir_all(d.join("Folder")).unwrap();
    for f in ["photo.JPG", "report.pdf", "song.mp3", "movie.mkv.part"] {
        age(&d.join(f), 1);
    }
    d
}

fn names(steps: &[rules::Step]) -> Vec<String> {
    steps
        .iter()
        .map(|s| s.src.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn plans_are_a_dry_run() {
    let tmp = tempfile::tempdir().unwrap();
    let d = downloads(tmp.path());
    let mut rule = Rule {
        folder: d.clone(),
        conditions: vec![],
        action: RuleAction::OrganizeByType,
        ..Rule::default()
    };
    let steps = rules::plan(&rule, Duration::from_secs(5));
    // Partial downloads, hidden files and folders are left alone.
    assert_eq!(names(&steps), ["photo.JPG", "report.pdf", "song.mp3"]);
    assert_eq!(steps[0].dest.as_deref(), Some(d.join("Pictures/photo.JPG").as_path()));
    assert_eq!(steps[2].dest.as_deref(), Some(d.join("Music/song.mp3").as_path()));
    assert!(
        d.join("photo.JPG").exists() && !d.join("Pictures").exists(),
        "nothing moved"
    );
    // A file written a moment ago waits until it settles.
    write(&d.join("fresh.txt"), b"new");
    assert!(!names(&rules::plan(&rule, Duration::from_secs(5))).contains(&"fresh.txt".into()));
    assert!(names(&rules::plan(&rule, Duration::ZERO)).contains(&"fresh.txt".into()));
    // Conditions all have to match.
    rule.conditions = vec![Condition::Extension(vec!["jpg".into(), ".pdf".into()])];
    assert_eq!(
        names(&rules::plan(&rule, Duration::from_secs(5))),
        ["photo.JPG", "report.pdf"]
    );
    rule.conditions.push(Condition::LargerThanMb(1));
    assert_eq!(names(&rules::plan(&rule, Duration::from_secs(5))), ["report.pdf"]);
    rule.conditions = vec![Condition::Kind(FileKind::Audio)];
    assert_eq!(names(&rules::plan(&rule, Duration::from_secs(5))), ["song.mp3"]);
    rule.conditions = vec![Condition::NameContains("REP".into()), Condition::OlderThanDays(0)];
    assert_eq!(names(&rules::plan(&rule, Duration::from_secs(5))), ["report.pdf"]);
    rule.conditions = vec![Condition::OlderThanDays(30)];
    assert!(rules::plan(&rule, Duration::from_secs(5)).is_empty());
    assert_eq!(Condition::Extension(vec!["jpg".into()]).describe(), "is .jpg");
}

#[test]
fn apply_logs_and_undo_reverses() {
    let tmp = tempfile::tempdir().unwrap();
    let d = downloads(tmp.path());
    // An existing file with the same name is never overwritten.
    write(&d.join("Pictures/photo.JPG"), b"older");
    let rule = Rule {
        name: "Tidy".into(),
        folder: d.clone(),
        action: RuleAction::OrganizeByType,
        ..Rule::default()
    };
    let steps = rules::plan(&rule, Duration::from_secs(5));
    let log = rules::apply(&rule.name, &steps, &Cancel::new());
    assert_eq!(log.len(), 3);
    assert!(log.iter().all(|e| e.error.is_none()));
    assert_eq!(fs::read(d.join("Pictures/photo.JPG")).unwrap(), b"older");
    let landed = log[0].dest.clone().unwrap();
    assert_ne!(landed, d.join("Pictures/photo.JPG"));
    assert_eq!(fs::read(&landed).unwrap(), b"jpg");
    assert!(log[0].describe().starts_with("Moved photo.JPG to"));
    // Undo puts it back.
    for e in &log {
        rules::undo(e).unwrap();
    }
    assert_eq!(fs::read(d.join("photo.JPG")).unwrap(), b"jpg");
    assert!(d.join("song.mp3").exists() && !landed.exists());

    // Copies elsewhere; the rule does nothing for files already in the target.
    let out = tmp.path().join("Backup");
    let copy = Rule {
        folder: d.clone(),
        conditions: vec![Condition::Extension(vec!["mp3".into()])],
        action: RuleAction::CopyTo(out.clone()),
        ..Rule::default()
    };
    let log = rules::apply("c", &rules::plan(&copy, Duration::ZERO), &Cancel::new());
    assert_eq!(fs::read(out.join("song.mp3")).unwrap(), b"mp3");
    assert!(d.join("song.mp3").exists());
    let into_self = Rule {
        folder: out.clone(),
        action: RuleAction::MoveTo(out.clone()),
        ..Rule::default()
    };
    assert!(rules::plan(&into_self, Duration::ZERO).is_empty());
    assert!(log[0].can_undo());

    // Extract: archives only, into their own folder.
    let zip_path = d.join("bundle.zip");
    {
        let f = fs::File::create(&zip_path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        z.start_file("a.txt", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"inside").unwrap();
        z.start_file("b.txt", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b"too").unwrap();
        z.finish().unwrap();
    }
    let extract = Rule {
        folder: d.clone(),
        action: RuleAction::Extract,
        ..Rule::default()
    };
    let steps = rules::plan(&extract, Duration::ZERO);
    assert_eq!(names(&steps), ["bundle.zip"], "only archives");
    let log = rules::apply("x", &steps, &Cancel::new());
    assert_eq!(fs::read_to_string(d.join("bundle/a.txt")).unwrap(), "inside");
    assert!(log[0].can_undo());
}

/// Trash and its undo, with a private trash (never the user's).
#[test]
fn trash_and_restore() {
    let tmp = tempfile::tempdir().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "trash_private",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("XDG_DATA_HOME", tmp.path().join("data"))
        .env("FERRET_RULES_TEST", tmp.path())
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
#[ignore]
fn trash_private() {
    let Some(base) = std::env::var_os("FERRET_RULES_TEST").map(PathBuf::from) else {
        return;
    };
    if !ferret_core::cleanup::TRASH_MANAGEMENT {
        return;
    }
    let d = base.join("home/Downloads");
    write(&d.join("old.iso"), b"iso");
    age(&d.join("old.iso"), 90);
    let rule = Rule {
        folder: d.clone(),
        conditions: vec![Condition::OlderThanDays(60)],
        action: RuleAction::Trash,
        ..Rule::default()
    };
    let log = rules::apply("old", &rules::plan(&rule, Duration::from_secs(5)), &Cancel::new());
    assert!(log[0].error.is_none(), "{:?}", log[0].error);
    assert!(!d.join("old.iso").exists());
    rules::undo(&log[0]).unwrap();
    assert_eq!(fs::read(d.join("old.iso")).unwrap(), b"iso");
}
