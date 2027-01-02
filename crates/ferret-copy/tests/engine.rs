//! Integration tests of the transfer engine in temporary folders.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ferret_copy::{ConflictPolicy, Event, FileState, Handle, HashAlgo, JobSpec, Op, Resolution, Summary, start};
use ferret_core::worker::{Waker, noop_waker};
use std::sync::atomic::Ordering;

fn tree(root: &Path) -> PathBuf {
    let src = root.join("src");
    fs::create_dir_all(src.join("sub/deep")).unwrap();
    fs::write(src.join("a.txt"), "alpha").unwrap();
    fs::write(src.join("sub/b.bin"), vec![7u8; 300_000]).unwrap();
    fs::write(src.join("sub/deep/c"), "c").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("a.txt", src.join("link")).unwrap();
    src
}

/// Collects events until `Finished`; answers conflicts with `answer`.
fn finish(
    handle: &Handle,
    mut answer: impl FnMut(&ferret_copy::Conflict) -> (Resolution, bool),
) -> (Summary, Vec<Event>) {
    let mut seen = Vec::new();
    loop {
        let event = handle
            .events
            .recv_timeout(Duration::from_secs(20))
            .expect("engine stalled");
        if let Event::Conflict(c) = &event {
            let (r, all) = answer(c);
            handle.resolve(r, all);
        }
        if let Event::Finished(s) = &event {
            let s = s.clone();
            seen.push(event);
            return (s, seen);
        }
        seen.push(event);
    }
}

fn no_conflicts(_: &ferret_copy::Conflict) -> (Resolution, bool) {
    panic!("unexpected conflict")
}

#[test]
fn copies_a_tree_with_verification() {
    let dir = tempfile::tempdir().unwrap();
    let src = tree(dir.path());
    let dest = dir.path().join("dest");
    fs::create_dir(&dest).unwrap();
    let mut spec = JobSpec::new(Op::Copy, vec![src.clone()], dest.clone());
    spec.verify = Some(HashAlgo::Sha256);
    spec.buffer_size = 4096;
    let (summary, events) = finish(&start(spec, noop_waker()), no_conflicts);
    assert_eq!(summary.failed, 0);
    assert!(!summary.cancelled);
    assert_eq!(fs::read(dest.join("src/sub/b.bin")).unwrap(), vec![7u8; 300_000]);
    assert_eq!(fs::read_to_string(dest.join("src/sub/deep/c")).unwrap(), "c");
    #[cfg(unix)]
    assert_eq!(fs::read_link(dest.join("src/link")).unwrap(), Path::new("a.txt"));
    assert!(events.iter().any(|e| matches!(e, Event::State(_, FileState::Verified))));
    let last = events
        .iter()
        .rev()
        .find_map(|e| if let Event::Progress(p) = e { Some(*p) } else { None })
        .unwrap();
    assert_eq!(last.done_bytes, last.total_bytes);
    assert_eq!(last.total_bytes, 300_006);
    assert!(src.join("a.txt").exists(), "copy keeps the source");
    // No temporary files left behind.
    assert!(!walk(&dest).iter().any(|p| p.to_string_lossy().contains("ferret-part")));
}

fn walk(p: &Path) -> Vec<PathBuf> {
    let mut out = vec![p.to_path_buf()];
    if p.is_dir() && !p.is_symlink() {
        for e in fs::read_dir(p).unwrap() {
            out.extend(walk(&e.unwrap().path()));
        }
    }
    out
}

#[test]
fn moves_across_and_within() {
    let dir = tempfile::tempdir().unwrap();
    let src = tree(dir.path());
    let dest = dir.path().join("dest");
    fs::create_dir(&dest).unwrap();
    let (summary, _) = finish(
        &start(JobSpec::new(Op::Move, vec![src.clone()], dest.clone()), noop_waker()),
        no_conflicts,
    );
    assert_eq!(summary.failed, 0);
    assert!(!src.exists());
    assert_eq!(fs::read_to_string(dest.join("src/a.txt")).unwrap(), "alpha");
}

#[test]
fn copy_into_same_folder_renames() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("x.txt");
    fs::write(&f, "1").unwrap();
    let (s, _) = finish(
        &start(JobSpec::new(Op::Copy, vec![f], dir.path().into()), noop_waker()),
        no_conflicts,
    );
    assert_eq!(s.done, 1);
    assert_eq!(fs::read_to_string(dir.path().join("x (2).txt")).unwrap(), "1");
}

#[test]
fn refuses_copy_into_itself() {
    let dir = tempfile::tempdir().unwrap();
    let src = tree(dir.path());
    let (s, events) = finish(
        &start(JobSpec::new(Op::Copy, vec![src.clone()], src.join("sub")), noop_waker()),
        no_conflicts,
    );
    assert_eq!(s, Summary::default());
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Log(l) if l.contains("into itself")))
    );
}

fn conflict_setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("in");
    let dest = dir.path().join("out");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dest).unwrap();
    for n in ["1", "2", "3"] {
        fs::write(src.join(n), format!("new{n}")).unwrap();
        fs::write(dest.join(n), "old").unwrap();
    }
    (dir, src, dest)
}

fn sources(src: &Path) -> Vec<PathBuf> {
    ["1", "2", "3"].iter().map(|n| src.join(n)).collect()
}

#[test]
fn conflicts_ask_then_apply_to_all() {
    let (_d, src, dest) = conflict_setup();
    let mut asked = 0;
    let (s, _) = finish(
        &start(JobSpec::new(Op::Copy, sources(&src), dest.clone()), noop_waker()),
        |_| {
            asked += 1;
            if asked == 1 {
                (Resolution::Skip, false)
            } else {
                (Resolution::Overwrite, true)
            }
        },
    );
    assert_eq!(asked, 2, "apply to all stops asking");
    assert_eq!((s.done, s.skipped), (2, 1));
    assert_eq!(fs::read_to_string(dest.join("1")).unwrap(), "old");
    assert_eq!(fs::read_to_string(dest.join("2")).unwrap(), "new2");
    assert_eq!(fs::read_to_string(dest.join("3")).unwrap(), "new3");
}

#[test]
fn conflict_policies() {
    let (_d, src, dest) = conflict_setup();
    let mut spec = JobSpec::new(Op::Copy, sources(&src), dest.clone());
    spec.conflict = ConflictPolicy::Rename;
    finish(&start(spec, noop_waker()), no_conflicts);
    assert_eq!(fs::read_to_string(dest.join("1")).unwrap(), "old");
    assert_eq!(fs::read_to_string(dest.join("1 (2)")).unwrap(), "new1");

    // Destination newer than source: "overwrite if newer" keeps it.
    let (_d, src, dest) = conflict_setup();
    let later = std::time::SystemTime::now() + Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(dest.join("1"))
        .unwrap()
        .set_modified(later)
        .unwrap();
    let earlier = std::time::SystemTime::now() - Duration::from_secs(3600);
    for n in ["2", "3"] {
        fs::File::options()
            .write(true)
            .open(dest.join(n))
            .unwrap()
            .set_modified(earlier)
            .unwrap();
    }
    let mut spec = JobSpec::new(Op::Copy, sources(&src), dest.clone());
    spec.conflict = ConflictPolicy::OverwriteIfNewer;
    let (s, _) = finish(&start(spec, noop_waker()), no_conflicts);
    assert_eq!(fs::read_to_string(dest.join("1")).unwrap(), "old");
    assert_eq!(fs::read_to_string(dest.join("2")).unwrap(), "new2");
    assert_eq!((s.done, s.skipped), (2, 1));
}

#[test]
fn pause_resume_and_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let src = tree(dir.path());
    let dest = dir.path().join("dest");
    fs::create_dir(&dest).unwrap();
    // The copy waits at the first thing it tells until it has been paused: one this small could
    // otherwise be over before.
    let told = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let gate = told.clone();
    let wait: Waker = std::sync::Arc::new(move || {
        while !gate.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    let handle = start(JobSpec::new(Op::Copy, vec![src.clone()], dest.clone()), wait);
    handle.pause();
    told.store(true, Ordering::SeqCst);
    // Paused before any file: nothing arrives in the destination.
    // The list of what to copy, and how far it is (nowhere), may be told before the pause is
    // read.
    let mut first = handle.events.recv_timeout(Duration::from_secs(5)).unwrap();
    while matches!(&first, Event::Planned(_)) || matches!(&first, Event::Progress(p) if p.done_bytes == 0) {
        first = handle.events.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    assert_eq!(first, Event::Paused(true));
    std::thread::sleep(Duration::from_millis(200));
    assert!(fs::read_dir(&dest).unwrap().next().is_none());
    assert!(handle.events.try_recv().is_err(), "no progress while paused");
    handle.resume();
    let (s, events) = finish(&handle, no_conflicts);
    assert!(events.contains(&Event::Paused(false)));
    assert!(!s.cancelled);
    assert!(dest.join("src/sub/b.bin").exists());

    let dest2 = dir.path().join("dest2");
    fs::create_dir(&dest2).unwrap();
    let handle = start(JobSpec::new(Op::Copy, vec![src], dest2.clone()), noop_waker());
    handle.pause();
    handle.cancel();
    let (s, _) = finish(&handle, no_conflicts);
    assert!(s.cancelled);
    assert!(fs::read_dir(&dest2).unwrap().next().is_none());
}

#[cfg(unix)]
#[test]
fn failing_file_is_logged_and_the_rest_continues() {
    if is_root() {
        return; // root ignores permission bits
    }
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("in");
    fs::create_dir(&src).unwrap();
    fs::write(src.join("ok1"), "1").unwrap();
    fs::write(src.join("locked"), "secret").unwrap();
    fs::write(src.join("ok2"), "2").unwrap();
    fs::set_permissions(src.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    let dest = dir.path().join("out");
    fs::create_dir(&dest).unwrap();
    let (s, events) = finish(
        &start(JobSpec::new(Op::Copy, vec![src.clone()], dest.clone()), noop_waker()),
        no_conflicts,
    );
    fs::set_permissions(src.join("locked"), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(s.failed, 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Log(l) if l.contains("locked")))
    );
    assert!(dest.join("in/ok1").exists() && dest.join("in/ok2").exists());
    assert!(!dest.join("in/locked").exists());
}

#[cfg(unix)]
fn is_root() -> bool {
    std::fs::metadata("/proc/self")
        .map(|m| std::os::unix::fs::MetadataExt::uid(&m) == 0)
        .unwrap_or(false)
}

#[test]
fn clamps_huge_buffer_size_and_blocks_dotdot_self_copy() {
    let dir = tempfile::tempdir().unwrap();
    let src = tree(dir.path());
    let dest = dir.path().join("dest");
    fs::create_dir(&dest).unwrap();

    // Oversized buffer_size is clamped rather than OOMing.
    let mut spec = JobSpec::new(Op::Copy, vec![src.join("a.txt")], dest.clone());
    spec.buffer_size = usize::MAX;
    let (s, _) = finish(&start(spec, noop_waker()), no_conflicts);
    assert_eq!(s.done, 1);
    assert_eq!(fs::read_to_string(dest.join("a.txt")).unwrap(), "alpha");

    // `..` path traversal into self is still blocked.
    let dotdot_dest = src.join("sub/../sub");
    let (s, events) = finish(
        &start(JobSpec::new(Op::Copy, vec![src], dotdot_dest), noop_waker()),
        no_conflicts,
    );
    assert_eq!(s, Summary::default());
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Log(l) if l.contains("into itself")))
    );
}

/// Skipped files count for the bar but not for the speed: skipping 200 MB in an
/// instant used to show GB/s.
#[test]
fn skipped_bytes_do_not_inflate_the_speed() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    let dst = tmp.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();
    for i in 0..4 {
        let big = vec![1u8; 50 << 20];
        fs::write(src.join(format!("big{i}")), &big).unwrap();
        fs::write(dst.join(format!("big{i}")), "already there").unwrap();
    }
    let mut spec = JobSpec::new(Op::Copy, (0..4).map(|i| src.join(format!("big{i}"))).collect(), dst);
    spec.conflict = ConflictPolicy::Skip;
    let (summary, events) = finish(&start(spec, noop_waker()), |_| (Resolution::Skip, true));
    assert_eq!(summary.skipped, 4);
    for e in &events {
        if let Event::Progress(p) = e {
            assert!(
                p.speed == 0.0 && p.average == 0.0,
                "nothing was written, yet speed {}",
                p.speed
            );
        }
    }
    let last = events
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::Progress(p) => Some(*p),
            _ => None,
        })
        .unwrap();
    assert!((last.fraction() - 1.0).abs() < 1e-6, "the bar still reaches 100%");
}

/// The speed is never reported from a sliver of time, and drops to zero at the end.
#[test]
fn speed_is_sane_and_ends_at_zero() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("big.bin");
    fs::write(&src, vec![3u8; 64 << 20]).unwrap();
    let dst = tmp.path().join("out");
    fs::create_dir_all(&dst).unwrap();
    let started = std::time::Instant::now();
    let (_, events) = finish(&start(JobSpec::new(Op::Copy, vec![src], dst), noop_waker()), |_| {
        (Resolution::Skip, false)
    });
    let took = started.elapsed().as_secs_f64();
    let progress: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::Progress(p) => Some(*p),
            _ => None,
        })
        .collect();
    let last = progress.last().unwrap();
    assert_eq!(last.speed, 0.0, "finished: not moving");
    // No reading can be faster than the whole copy done in the time the engine had,
    // with a wide margin for the timer (the old code could report 100× this).
    let ceiling = (64u64 << 20) as f64 / took * 4.0 + 1.0;
    for p in &progress {
        assert!(
            p.speed <= ceiling.max(p.average * 4.0),
            "speed {} above {ceiling}",
            p.speed
        );
    }
}

#[test]
fn resumes_a_partial_copy_and_restarts_a_bad_one() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("big.bin");
    let data: Vec<u8> = (0..3_000_000u32).map(|i| (i % 253) as u8).collect();
    fs::write(&src, &data).unwrap();
    let dest = dir.path().join("dest");
    fs::create_dir(&dest).unwrap();
    let dst = dest.join("big.bin");
    // An earlier attempt left 2 MB behind.
    let part = ferret_copy::part_path(&src, &fs::metadata(&src).unwrap(), &dst);
    fs::write(&part, &data[..2_000_000]).unwrap();
    let spec = JobSpec::new(Op::Copy, vec![src.clone()], dest.clone());
    let (summary, events) = finish(&start(spec, noop_waker()), no_conflicts);
    assert_eq!(summary.failed, 0);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Log(l) if l.starts_with("Resuming"))),
        "{events:?}"
    );
    assert_eq!(fs::read(&dst).unwrap(), data);
    assert!(!part.exists(), "the part became the file");
    // A part whose tail does not match the source starts over.
    fs::remove_file(&dst).unwrap();
    let mut wrong = data[..1_500_000].to_vec();
    let n = wrong.len();
    wrong[n - 10] ^= 0xff;
    fs::write(&part, &wrong).unwrap();
    let spec = JobSpec::new(Op::Copy, vec![src.clone()], dest.clone());
    let (_, events) = finish(&start(spec, noop_waker()), no_conflicts);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Log(l) if l.starts_with("Resuming")))
    );
    assert_eq!(fs::read(&dst).unwrap(), data);
    // A changed source does not continue an old part.
    let changed = ferret_copy::part_path(&src, &fs::metadata(&src).unwrap(), &dest.join("other.bin"));
    assert_ne!(changed, part);
}

#[test]
fn speed_limit_slows_the_copy_and_can_change() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("file.bin");
    fs::write(&src, vec![1u8; 1_500_000]).unwrap();
    let dest = dir.path().join("dest");
    fs::create_dir(&dest).unwrap();
    let mut spec = JobSpec::new(Op::Copy, vec![src.clone()], dest.clone());
    spec.buffer_size = 64 * 1024;
    spec.limit = Some(1_000_000);
    let started = std::time::Instant::now();
    let (summary, _) = finish(&start(spec, noop_waker()), no_conflicts);
    let took = started.elapsed();
    assert_eq!(summary.failed, 0);
    assert!(took >= Duration::from_millis(1300), "limited to 1 MB/s: {took:?}");
    // Lifting the limit mid-way finishes quickly.
    fs::remove_file(dest.join("file.bin")).unwrap();
    let mut spec = JobSpec::new(Op::Copy, vec![src.clone()], dest.clone());
    spec.buffer_size = 64 * 1024;
    spec.limit = Some(100_000);
    let handle = start(spec, noop_waker());
    std::thread::sleep(Duration::from_millis(300));
    let started = std::time::Instant::now();
    handle.set_limit(None);
    let (summary, _) = finish(&handle, no_conflicts);
    assert_eq!(summary.failed, 0);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(fs::read(dest.join("file.bin")).unwrap().len(), 1_500_000);
}

/// Several small files at once end as they do one by one.
#[cfg(unix)]
#[test]
fn many_at_once_are_as_good_as_one_by_one() {
    use std::os::unix::fs::PermissionsExt;
    for (op, at_once, verify) in [
        (Op::Copy, 8, true),
        (Op::Copy, 1, false),
        (Op::Move, 8, false),
        (Op::Move, 8, true),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dest) = (tmp.path().join("src"), tmp.path().join("dest"));
        for d in 0..6 {
            fs::create_dir_all(src.join(format!("d{d}/in"))).unwrap();
            for f in 0..150 {
                fs::write(src.join(format!("d{d}/in/{f}.txt")), format!("{d} {f}").repeat(f)).unwrap();
            }
        }
        let run = src.join("d0/in/7.txt");
        fs::set_permissions(&run, fs::Permissions::from_mode(0o750)).unwrap();
        std::os::unix::fs::symlink("d0", src.join("link")).unwrap();
        // One is there already, and there is a large one among them.
        fs::write(src.join("d3/in/large.bin"), vec![7u8; 3 << 20]).unwrap();
        fs::create_dir_all(dest.join("src/d2/in")).unwrap();
        fs::write(dest.join("src/d2/in/5.txt"), "mine").unwrap();
        let date = fs::metadata(&run).unwrap().modified().unwrap();
        let mut spec = JobSpec::new(op, vec![src.clone()], dest.clone());
        (spec.at_once, spec.verify) = (at_once, verify.then(Default::default));
        // The folder is there, so that moving is not renaming.
        let mut asked = Vec::new();
        let (summary, events) = finish(&ferret_copy::start(spec, noop_waker()), |c| {
            asked.push(c.dst.clone());
            (Resolution::Skip, false)
        });
        assert_eq!(asked, [dest.join("src/d2/in/5.txt")]);
        assert_eq!((summary.failed, summary.skipped), (0, 1));
        // Each one is told to be finished, and only once.
        let mut told: Vec<usize> = events
            .iter()
            .filter_map(|e| match e {
                Event::State(i, state) if state.is_finished() => Some(*i),
                _ => None,
            })
            .collect();
        told.sort_unstable();
        assert_eq!(told, (0..told.len()).collect::<Vec<_>>());
        assert_eq!(told.len(), 6 * 150 + 13 + 2);
        assert_eq!(fs::read_to_string(dest.join("src/d2/in/5.txt")).unwrap(), "mine");
        for d in 0..6 {
            for f in (0..150).filter(|f| (d, *f) != (2, 5)) {
                let text = fs::read_to_string(dest.join(format!("src/d{d}/in/{f}.txt"))).unwrap();
                assert_eq!(text, format!("{d} {f}").repeat(f));
            }
        }
        let meta = fs::metadata(dest.join("src/d0/in/7.txt")).unwrap();
        assert_eq!(
            (meta.permissions().mode() & 0o777, meta.modified().unwrap()),
            (0o750, date)
        );
        assert!(walk(&dest).iter().all(|p| !p.to_string_lossy().contains("ferret-part")));
        // What was skipped stays where it was, and nothing else does.
        let left = walk(&src).iter().filter(|p| p.is_file()).count();
        assert_eq!(left, if op == Op::Move { 1 } else { 6 * 150 + 1 });
    }
}

#[test]
fn many_at_once_can_be_cancelled() {
    let tmp = tempfile::tempdir().unwrap();
    let (src, dest) = (tmp.path().join("src"), tmp.path().join("dest"));
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dest).unwrap();
    for f in 0..3000 {
        fs::write(src.join(format!("{f}.txt")), vec![b'x'; 20_000]).unwrap();
    }
    let mut spec = JobSpec::new(Op::Move, vec![src.clone()], dest.clone());
    spec.at_once = 4;
    // A target that is there: moving is not renaming.
    fs::create_dir(dest.join("src")).unwrap();
    let handle = ferret_copy::start(spec, noop_waker());
    let (mut paused, mut finished) = (false, None);
    for event in handle.events.iter() {
        match event {
            Event::State(_, FileState::Done) if !paused => {
                paused = true;
                handle.pause();
            }
            Event::Paused(true) => {
                std::thread::sleep(Duration::from_millis(200));
                let before = walk(&dest).len();
                std::thread::sleep(Duration::from_millis(200));
                assert_eq!(walk(&dest).len(), before, "nothing goes on while it is paused");
                handle.cancel();
            }
            Event::Finished(s) => finished = Some(s),
            _ => {}
        }
        if finished.is_some() {
            break;
        }
    }
    assert!(finished.unwrap().cancelled);
    assert_eq!(
        walk(&src).iter().filter(|p| p.is_file()).count(),
        3000,
        "the originals stay"
    );
    assert!(walk(&dest).iter().all(|p| !p.to_string_lossy().contains("ferret-part")));
}
