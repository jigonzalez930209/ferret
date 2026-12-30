//! Many small files: `cargo test --release -p ferret-copy --test many -- --ignored --nocapture`.
//! `FERRET_BENCH` is the folder to do it in, on the disk to measure.
#![allow(clippy::unwrap_used)]
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ferret_copy::{Event, JobSpec, Op};

fn copies(spec: JobSpec) -> Duration {
    let start = Instant::now();
    let handle = ferret_copy::start(spec, ferret_core::worker::noop_waker());
    loop {
        if let Event::Finished(s) = handle.events.recv().unwrap() {
            assert_eq!((s.failed, s.skipped), (0, 0));
            return start.elapsed();
        }
    }
}

#[test]
#[ignore = "timing: meant for a release build"]
fn twenty_thousand_small_files() {
    let base = std::env::var_os("FERRET_BENCH").map_or_else(std::env::temp_dir, PathBuf::from);
    let tmp = tempfile::tempdir_in(base).unwrap();
    let src = tmp.path().join("src");
    for d in 0..200 {
        let dir = src.join(format!("folder {d}"));
        fs::create_dir_all(&dir).unwrap();
        for f in 0..100 {
            fs::write(dir.join(format!("{f}.txt")), vec![b'x'; 500 + (d * 100 + f) % 8000]).unwrap();
        }
    }
    let to = |name: &str| {
        let dir = tmp.path().join(name);
        fs::create_dir(&dir).unwrap();
        dir
    };
    for (name, at_once, verify) in [
        ("one by one", 1, false),
        ("eight at once", 8, false),
        ("eight, verified", 8, true),
    ] {
        let mut spec = JobSpec::new(Op::Copy, vec![src.clone()], to(name));
        spec.at_once = at_once;
        spec.verify = verify.then(Default::default);
        println!("{name}: {:?}", copies(spec));
    }
    #[cfg(unix)]
    for (name, command) in [
        ("cp", vec!["cp", "-r"]),
        (
            "cp, and to the disk",
            vec!["sh", "-c", "cp -r \"$0\" \"$1\" && sync -f \"$1\""],
        ),
    ] {
        let start = Instant::now();
        let mut c = std::process::Command::new(command[0]);
        c.args(&command[1..]).arg(&src).arg(to(name));
        assert!(c.status().unwrap().success());
        println!("{name}: {:?}", start.elapsed());
    }
}
