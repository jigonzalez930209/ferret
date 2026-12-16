//! Speed readings during a real copy to `SPEED_DEST` (e.g. a USB stick).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ferret_copy::{Event, JobSpec, Op, start};
use ferret_core::worker::noop_waker;

#[test]
#[ignore = "writes to a real device"]
fn speed_on_a_real_device() {
    let dest_root = PathBuf::from(std::env::var("SPEED_DEST").unwrap());
    let mb: usize = std::env::var("SPEED_MB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(400);
    let src_dir = tempfile::tempdir_in(std::env::var("SPEED_SRC").unwrap()).unwrap();
    let src = src_dir.path().join("payload.bin");
    let mut f = std::fs::File::create(&src).unwrap();
    let chunk: Vec<u8> = (0..1 << 20).map(|i| (i * 31 % 251) as u8).collect();
    for _ in 0..mb {
        f.write_all(&chunk).unwrap();
    }
    drop(f);
    let dest = tempfile::tempdir_in(&dest_root).unwrap();
    let handle = start(
        JobSpec::new(Op::Copy, vec![src], dest.path().to_path_buf()),
        noop_waker(),
    );
    let t0 = Instant::now();
    let mut next = Duration::ZERO;
    loop {
        match handle.events.recv_timeout(Duration::from_secs(120)).expect("stalled") {
            Event::Progress(p) if t0.elapsed() >= next => {
                next += Duration::from_millis(500);
                println!(
                    "{:5.1}s  {:5.1}%  speed {:>10}  avg {:>10}  eta {:?}",
                    t0.elapsed().as_secs_f64(),
                    p.fraction() * 100.0,
                    ferret_core::format::speed(p.speed),
                    ferret_core::format::speed(p.average),
                    p.eta.map(|e| e.as_secs())
                );
            }
            Event::Finished(s) => {
                let took = t0.elapsed().as_secs_f64();
                println!(
                    "finished {s:?} in {took:.1}s = real {}",
                    ferret_core::format::speed((mb << 20) as f64 / took)
                );
                break;
            }
            _ => {}
        }
    }
}
