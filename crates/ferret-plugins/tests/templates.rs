//! The SDK templates in `plugins/templates` load and work, confined, as documented.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ferret_plugins::{Permission, Plugin, sandbox};

fn template(name: &str) -> Plugin {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/templates")
        .join(name);
    Plugin::load(&dir).unwrap()
}

fn has(tool: &str) -> bool {
    std::process::Command::new(tool)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn exercise(p: &mut Plugin) {
    let t = Duration::from_secs(20);
    let work = tempfile::tempdir().unwrap();
    let a: PathBuf = work.path().join("a.txt");
    fs::write(&a, "hello").unwrap();
    let w = p.render_widget("today", false, t).unwrap();
    assert!(w.message.is_some_and(|m| !m.is_empty()));
    let note = work.path().join("x.note");
    fs::write(&note, "a note").unwrap();
    assert_eq!(
        p.render_preview(&note, false, t).unwrap().text.as_deref(),
        Some("a note")
    );
    if sandbox::available() {
        // Confined without the write permission it asked for: refused, nothing made.
        p.policy = sandbox::Policy {
            sandbox: true,
            ..Default::default()
        };
        assert!(p.run_action("shout", std::slice::from_ref(&a), t).is_err());
        assert!(!work.path().join("a.upper.txt").exists());
        p.policy.granted.insert(Permission::Write);
    }
    let r = p.run_action("shout", std::slice::from_ref(&a), t).unwrap();
    assert!(r.refresh);
    assert_eq!(fs::read_to_string(work.path().join("a.upper.txt")).unwrap(), "HELLO");
}

#[test]
fn python_template() {
    let mut p = template("python");
    assert_eq!(p.manifest.consent_needed(), [Permission::Write]);
    assert!(p.manifest.actions[0].batch && p.manifest.actions[0].toolbar);
    if has("python3") {
        exercise(&mut p);
    }
}

#[test]
fn javascript_template() {
    let mut p = template("javascript");
    if has("node") {
        exercise(&mut p);
    }
}

#[test]
fn rust_template_manifest() {
    let p = template("rust");
    assert_eq!(p.manifest.id, "my-rust-plugin");
    assert_eq!(p.manifest.widgets[0].id, "today");
}

/// The one that **New Plugin** in Settings makes.
#[test]
fn starter_template() {
    let mut p = template("starter");
    assert!(p.manifest.consent_needed().is_empty());
    if !has("python3") {
        return;
    }
    let t = Duration::from_secs(20);
    let work = tempfile::tempdir().unwrap();
    let a = work.path().join("a.txt");
    fs::write(&a, "one\n<two>\n").unwrap();
    p.policy.sandbox = sandbox::available();
    let r = p.run_action("count", std::slice::from_ref(&a), t).unwrap();
    assert_eq!(r.message.as_deref(), Some("2 lines"));
    let columns = [String::from("lines")];
    let found = p.columns_of(work.path(), &["a.txt".into()], &columns, t, &mut |_| true);
    assert_eq!(found.unwrap()["a.txt"]["lines"].number, Some(2.0));
    let scratch = p.scratch().unwrap();
    let page = scratch.path().join("a.html");
    p.convert(&a, "html", &page, t, &mut |_| true).unwrap();
    assert!(fs::read_to_string(page).unwrap().contains("&lt;two&gt;"));
}
