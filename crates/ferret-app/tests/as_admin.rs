//! What is refused offers to be done as administrator, and does only that.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command as Process;
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;

const INSIDE: &str = "FERRET_TEST_ADMIN";

/// It runs itself again, with a `pkexec` of its own: the real one asks a person.
#[test]
fn a_refused_operation_is_done_as_administrator() {
    if let Some(root) = std::env::var_os(INSIDE) {
        return with_a_false_administrator(Path::new(&root));
    }
    let tmp = tempfile::tempdir().unwrap();
    let locked = tmp.path().join("locked");
    fs::create_dir(&locked).unwrap();
    fs::write(locked.join("old.txt"), "old").unwrap();
    let tool = tmp.path().join("pkexec");
    let script = format!(
        "#!/bin/sh\nchmod 755 '{0}'; \"$@\"; end=$?; chmod 555 '{0}'; exit $end\n",
        locked.display()
    );
    fs::write(&tool, script).unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    if fs::write(locked.join("probe"), "").is_ok() {
        return; // Who runs this is the administrator.
    }
    let path = format!("{}:{}", tmp.path().display(), std::env::var("PATH").unwrap());
    let done = Process::new(std::env::current_exe().unwrap())
        .env(INSIDE, tmp.path())
        .env("PATH", path)
        .args(["--exact", "a_refused_operation_is_done_as_administrator", "--nocapture"])
        .status()
        .unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(done.success());
}

fn until(h: &mut Harness<'_, App>, what: &str, done: impl Fn(&Harness<'_, App>) -> bool) {
    let since = std::time::Instant::now();
    while since.elapsed() < Duration::from_secs(20) {
        h.step();
        if done(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out: {what}");
}

fn accept(h: &mut Harness<'_, App>, locked: &Path, done: impl Fn() -> bool) {
    until(h, "the offer", |h| h.query_by_label("As Administrator").is_some());
    for _ in 0..3 {
        h.step();
    }
    h.get_by_label("As Administrator").click();
    until(h, "the operation", |_| done());
    until(h, "the end of it", |h| h.query_by_label("As Administrator").is_none());
    // What was done is seen before the tool ends: the next one has to find the folder locked.
    until(h, "the folder locked again", |_| {
        fs::metadata(locked).is_ok_and(|m| m.permissions().mode() & 0o777 == 0o555)
    });
}

fn with_a_false_administrator(root: &Path) {
    let locked = root.join("locked");
    let (dir, cfg) = (locked.clone(), root.join("cfg"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 900.0))
        .with_step_dt(0.02)
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    until(&mut h, "the folder", |h| h.state().tab().entries.len() == 1);
    let ctx = h.ctx.clone();

    h.state_mut().handle(&ctx, Command::NewFolder);
    h.state_mut().prompt.as_mut().unwrap().text = "mine".into();
    h.state_mut().submit_prompt();
    accept(&mut h, &locked, || locked.join("mine").is_dir());

    fs::write(root.join("from.txt"), "from").unwrap();
    h.state_mut()
        .start_copy(ferret_copy::Op::Copy, vec![root.join("from.txt")], locked.join("mine"));
    until(&mut h, "the copy", |_| locked.join("mine/from.txt").exists());

    h.state_mut()
        .start_copy(ferret_copy::Op::Copy, vec![root.join("from.txt")], locked.clone());
    accept(&mut h, &locked, || locked.join("from.txt").exists());

    h.state_mut().delete_permanently(vec![locked.join("old.txt")]);
    accept(&mut h, &locked, || !locked.join("old.txt").exists());
    assert_eq!(fs::read_to_string(locked.join("from.txt")).unwrap(), "from");
}
