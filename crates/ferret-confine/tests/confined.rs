//! What a confined program can and cannot do. The test starts itself as that program.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::path::Path;
use std::process::{Command, Stdio};

use ferret_confine::{Limits, spawn, writable};

const FREE: Limits = Limits {
    memory: 0,
    others: true,
    write: true,
};

/// What the program answers when it is started with `limits` and told to do `what`.
fn told(what: &str, place: &Path, limits: Limits) -> String {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "program", "--ignored", "--nocapture", "--test-threads=1"])
        .env("WHAT", what)
        .env("PLACE", place)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (child, _job) = spawn(&mut command, limits).unwrap();
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let said = text.split("said:").nth(1).and_then(|t| t.split(';').next());
    said.map_or_else(|| format!("ended {}", out.status.success()), str::to_owned)
}

#[test]
#[ignore = "started by the others"]
fn program() {
    let Some(what) = std::env::var_os("WHAT") else { return };
    let place = std::path::PathBuf::from(std::env::var_os("PLACE").unwrap());
    let good = match what.to_str().unwrap() {
        "start" => Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|s| s.success()),
        "threads" => (0..4).map(|n| std::thread::spawn(move || n)).all(|t| t.join().is_ok()),
        "write" => std::fs::write(place.join("new.txt"), "x").is_ok(),
        "read" => std::fs::read(place.join("there.txt")).is_ok(),
        "memory" => {
            let mut all: Vec<Vec<u8>> = Vec::new();
            (0..300).all(|_| {
                let mut some = Vec::new();
                let room = some.try_reserve_exact(1 << 20).is_ok();
                some.resize(if room { 1 << 20 } else { 0 }, 1);
                all.push(some);
                room
            })
        }
        other => panic!("{other}"),
    };
    println!("said:{good};");
}

#[test]
fn it_starts_others_only_if_it_may() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(told("start", tmp.path(), FREE), "true");
    let alone = Limits { others: false, ..FREE };
    assert_eq!(told("start", tmp.path(), alone), "false");
    assert_eq!(told("threads", tmp.path(), alone), "true");
}

#[test]
fn its_memory_has_a_limit() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(told("memory", tmp.path(), FREE), "true");
    let little = Limits {
        memory: 100 << 20,
        ..FREE
    };
    assert_ne!(told("memory", tmp.path(), little), "true");
}

#[test]
fn it_changes_files_only_where_it_may() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("there.txt"), "x").unwrap();
    let own = tmp.path().join("own");
    std::fs::create_dir(&own).unwrap();
    writable(&own).unwrap();
    assert_eq!(told("write", tmp.path(), FREE), "true");
    let reader = Limits { write: false, ..FREE };
    std::fs::remove_file(tmp.path().join("new.txt")).unwrap();
    assert_eq!(told("write", tmp.path(), reader), "false");
    assert_eq!(told("read", tmp.path(), reader), "true");
    assert_eq!(told("write", &own, reader), "true");
}

/// Beside this test, and not in the temporary folder: the folders over it are of the system.
#[test]
fn git_works_in_a_repository() {
    let beside = std::env::current_exe().unwrap();
    let tmp = tempfile::tempdir_in(beside.parent().unwrap()).unwrap();
    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        command
            .args(["-c", "user.name=x", "-c", "user.email=x@example.com"])
            .args(args)
            .current_dir(tmp.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let (child, _job) = spawn(&mut command, FREE).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    git(&["init", "-q"]);
    std::fs::write(tmp.path().join("a.txt"), "one\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "first"]);
    std::fs::write(tmp.path().join("a.txt"), "two\n").unwrap();
    assert!(git(&["diff", "--", "a.txt"]).contains("+two"));
    git(&["stash"]);
    assert!(git(&["blame", "a.txt"]).contains("one"));
}

#[test]
fn it_ends_with_its_job() {
    let mut command = Command::new("ping");
    command.args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null());
    let (mut child, job) = spawn(&mut command, FREE).unwrap();
    assert!(child.try_wait().unwrap().is_none());
    drop(job);
    let begun = std::time::Instant::now();
    child.wait().unwrap();
    assert!(begun.elapsed().as_secs() < 20);
}
