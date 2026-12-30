//! A place that never answers, as a server that has gone: a real mount whose program says
//! nothing. It needs `fusermount3` and Python, and is skipped without them.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::panic)]
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command as Do;
use ferret_app::tab::Location;

const MOUNTS: &str = r#"
import os, socket, subprocess, sys, time
ours, theirs = socket.socketpair()
env = dict(os.environ, _FUSE_COMMFD=str(theirs.fileno()))
subprocess.run(["fusermount3", "-o", "fsname=dead,subtype=dead", "--", sys.argv[1]],
               env=env, pass_fds=[theirs.fileno()], check=True)
_, fds, _, _ = socket.recv_fds(ours, 1, 1)
print("mounted", flush=True)
time.sleep(60)
"#;

struct Dead(Child);

impl Drop for Dead {
    fn drop(&mut self) {
        // Everything that waited gets an error, and the mount goes.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn mount(at: &Path) -> Option<Dead> {
    let mut child = Command::new("python3")
        .args(["-I", "-c", MOUNTS])
        .arg(at)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut line = String::new();
    BufReader::new(child.stdout.take()?).read_line(&mut line).ok()?;
    let dead = Dead(child);
    (line.trim() == "mounted").then_some(dead)
}

#[test]
fn a_place_that_does_not_answer_never_stops_the_window() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    let gone = root.join("gone");
    fs::create_dir_all(&gone).unwrap();
    fs::write(root.join("a.txt"), "x").unwrap();
    let (dir, cfg) = (root.clone(), tmp.path().join("cfg"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(dir), Some(cfg)));
    let mut worst = Duration::ZERO;
    let mut steps = |h: &mut Harness<'_, App>, time: Duration| {
        let start = Instant::now();
        while start.elapsed() < time {
            let frame = Instant::now();
            h.step();
            worst = worst.max(frame.elapsed());
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(worst < Duration::from_millis(500), "the window stopped for {worst:?}");
    };
    steps(&mut h, Duration::from_millis(600));
    assert_eq!(h.state().tab().visible.len(), 2);
    let Some(dead) = mount(&gone) else {
        println!("skipped: nothing can be mounted here");
        return;
    };
    // Selected, with the previewer; then opened, and a drop on it is not tried.
    h.state_mut().tab_mut().selected = [gone.clone()].into();
    steps(&mut h, Duration::from_secs(1));
    let ctx = h.ctx.clone();
    let start = Instant::now();
    h.state_mut().open(gone.clone());
    assert!(start.elapsed() < Duration::from_millis(500), "opening waits for it");
    steps(&mut h, Duration::from_secs(7));
    assert_eq!(h.state().tab().location, Location::Dir(gone.clone()));
    h.get_by_label("This place does not answer yet.");
    // And another folder is still opened.
    h.state_mut().handle(&ctx, Do::Go(Location::Dir(root.join(".."))));
    steps(&mut h, Duration::from_secs(1));
    assert!(!h.state().tab().entries.is_empty(), "the rest works");
    println!("the worst frame: {worst:?}");
    drop(dead);
}
