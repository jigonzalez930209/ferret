//! The TeraCopy-style engine on the command line: progress, speed, ETA, verification,
//! conflicts (answered on stdin) and the error log. Type `p` + Enter to pause/resume,
//! `c` + Enter to cancel.
//!
//! `cargo run -p ferret-examples --example copy -- <source>... <dest-folder>`
use std::io::BufRead;
use std::path::PathBuf;

use ferret_copy::{ConflictPolicy, Event, HashAlgo, JobSpec, Op, Resolution, start};
use ferret_core::format;
use ferret_core::worker::noop_waker;
use ferret_examples::fail;

fn main() {
    let mut args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let Some(dest) = args.pop().filter(|_| !args.is_empty()) else {
        fail("usage: copy <source>... <dest-folder>")
    };
    let mut spec = JobSpec::new(Op::Copy, args, dest);
    spec.verify = Some(HashAlgo::Blake3);
    spec.conflict = ConflictPolicy::Ask;
    let handle = start(spec, noop_waker());

    // stdin: controls and conflict answers.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line.trim().to_owned()).is_err() {
                break;
            }
        }
    });
    let mut paused = false;
    loop {
        while let Ok(line) = rx.try_recv() {
            match line.as_str() {
                "p" if paused => handle.resume(),
                "p" => handle.pause(),
                "c" => handle.cancel(),
                _ => {}
            }
        }
        let Ok(event) = handle.events.recv_timeout(std::time::Duration::from_millis(100)) else {
            continue;
        };
        match event {
            Event::Planned(files) => eprintln!("{} items planned", files.len()),
            Event::Progress(p) => eprint!(
                "\r{:>5.1}%  {} / {}  {}  avg {}  ETA {}     ",
                p.fraction() * 100.0,
                format::size(p.done_bytes),
                format::size(p.total_bytes),
                format::speed(p.speed),
                format::speed(p.average),
                p.eta.map(format::duration).unwrap_or_else(|| "--:--".into())
            ),
            Event::Paused(p) => {
                paused = p;
                eprintln!("\n{}", if p { "paused (p to resume)" } else { "resumed" });
            }
            Event::Conflict(c) => {
                eprintln!(
                    "\n{} exists ({} vs {}). [o]verwrite [n]ewer [s]kip [r]ename, add ! for all:",
                    c.dst.display(),
                    format::size(c.src_size),
                    format::size(c.dst_size)
                );
                let answer = rx.recv().unwrap_or_default();
                let all = answer.ends_with('!');
                let r = match answer.trim_end_matches('!') {
                    "o" => Resolution::Overwrite,
                    "n" => Resolution::OverwriteIfNewer,
                    "r" => Resolution::Rename,
                    _ => Resolution::Skip,
                };
                handle.resolve(r, all);
            }
            Event::Log(line) => eprintln!("\n! {line}"),
            Event::State(..) => {}
            Event::Finished(s) => {
                eprintln!(
                    "\ndone {} · skipped {} · failed {}{}",
                    s.done,
                    s.skipped,
                    s.failed,
                    if s.cancelled { " · cancelled" } else { "" }
                );
                break;
            }
        }
    }
}
