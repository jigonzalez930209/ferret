use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use ferret_core::ops::unique_path;
use ferret_core::props::hash_file;
use ferret_core::worker::{Cancel, Waker};

use crate::many::{self, Small};
use crate::plan::{self, Item, Kind};
use crate::{
    Conflict, ConflictPolicy, Control, Event, FileItem, FileState, JobSpec, Op, Progress, Resolution, Summary,
};

/// Raised inside the engine to unwind on cancel.
struct Cancelled;

enum Outcome {
    Done,
    Verified,
    Skipped,
}

pub struct Engine {
    spec: JobSpec,
    events: Sender<Event>,
    control: Receiver<Control>,
    waker: Waker,
    policy: ConflictPolicy,
    progress: Progress,
    started: Instant,
    /// Time not spent copying: paused, or waiting for a conflict answer.
    paused_for: Duration,
    /// Start of the speed-limit window and the bytes sent in it.
    throttle: (Instant, u64),
    /// Bytes really written (skipped / failed files excluded): the speed counts only these.
    moved: u64,
    /// `(when, moved)` samples of the last few seconds, for the current speed.
    samples: VecDeque<(Instant, u64)>,
    last_emit: Instant,
    states: Vec<FileState>,
    /// Small files waiting to go together, and their bytes.
    together: Vec<Small>,
    together_bytes: u64,
    /// The folder of the last one, and whether its drive is the one of the target.
    same_drive: Option<(PathBuf, bool)>,
    /// Something was written that the disk has not been told to keep.
    unkept: bool,
}

impl Engine {
    pub fn new(spec: JobSpec, events: Sender<Event>, control: Receiver<Control>, waker: Waker) -> Self {
        let now = Instant::now();
        Self {
            policy: spec.conflict,
            spec,
            events,
            control,
            waker,
            progress: Progress::default(),
            started: now,
            paused_for: Duration::ZERO,
            throttle: (Instant::now(), 0),
            moved: 0,
            samples: VecDeque::new(),
            last_emit: now,
            states: Vec::new(),
            together: Vec::new(),
            together_bytes: 0,
            same_drive: None,
            unkept: false,
        }
    }

    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
        (self.waker)();
    }

    fn log(&self, line: String) {
        log::info!("copy: {line}");
        self.emit(Event::Log(line));
    }

    fn set_state(&mut self, index: usize, state: FileState) {
        if let Some(slot) = self.states.get_mut(index) {
            *slot = state.clone();
        }
        self.emit(Event::State(index, state));
    }

    /// Handles pending controls; blocks while paused.
    fn poll(&mut self) -> Result<(), Cancelled> {
        while let Ok(control) = self.control.try_recv() {
            self.obey(control)?;
        }
        Ok(())
    }

    fn obey(&mut self, control: Control) -> Result<(), Cancelled> {
        match control {
            Control::Cancel => return Err(Cancelled),
            Control::Pause => self.pause()?,
            Control::SetVerify(v) => self.spec.verify = v,
            Control::SetLimit(l) => self.set_limit(l),
            Control::Resume | Control::Resolve { .. } => {}
        }
        Ok(())
    }

    fn pause(&mut self) -> Result<(), Cancelled> {
        let since = Instant::now();
        self.emit(Event::Paused(true));
        loop {
            match self.control.recv() {
                Ok(Control::Resume) => break,
                Ok(Control::Cancel) | Err(_) => return Err(Cancelled),
                Ok(Control::SetVerify(v)) => self.spec.verify = v,
                Ok(Control::SetLimit(l)) => self.set_limit(l),
                Ok(_) => {}
            }
        }
        self.paused_for += since.elapsed();
        self.restart_speed();
        self.emit(Event::Paused(false));
        Ok(())
    }

    fn set_limit(&mut self, limit: Option<u64>) {
        self.spec.limit = limit.filter(|&l| l > 0);
        self.throttle = (Instant::now(), 0);
    }

    /// Sleeps as needed so the copy stays under the speed limit.
    fn throttle(&mut self, bytes: u64) {
        let Some(limit) = self.spec.limit else { return };
        let (since, sent) = &mut self.throttle;
        *sent += bytes;
        let due = Duration::from_secs_f64(*sent as f64 / limit as f64);
        let elapsed = since.elapsed();
        if due > elapsed {
            std::thread::sleep(due - elapsed);
        }
        // A fresh window every few seconds, so a limit change applies quickly.
        if since.elapsed() > Duration::from_secs(4) {
            self.throttle = (Instant::now(), 0);
        }
    }

    /// Bytes already in place from an earlier attempt: counted as done, not as speed.
    fn account_resumed(&mut self, bytes: u64) {
        self.progress.done_bytes += bytes;
        self.progress.current_done += bytes;
    }

    fn account(&mut self, bytes: u64) {
        self.progress.done_bytes += bytes;
        self.progress.current_done += bytes;
        self.moved += bytes;
        if self.last_emit.elapsed() >= Duration::from_millis(100) {
            self.emit_progress();
        }
    }

    /// After a pause or a wait, the speed starts over instead of averaging the gap in.
    fn restart_speed(&mut self) {
        self.samples.clear();
        self.samples.push_back((Instant::now(), self.moved));
    }

    /// The current speed: bytes written over the last `SPEED_WINDOW`.
    fn update_speed(&mut self, now: Instant) {
        const SPEED_WINDOW: Duration = Duration::from_secs(3);
        self.samples.push_back((now, self.moved));
        // Keep one sample at or before the window start so the span is a full window.
        while self.samples.len() > 2
            && self
                .samples
                .get(1)
                .is_some_and(|(t, _)| now.duration_since(*t) >= SPEED_WINDOW)
        {
            self.samples.pop_front();
        }
        if let Some(&(t0, b0)) = self.samples.front() {
            let span = now.duration_since(t0).as_secs_f64();
            // Too short a span gives wild numbers: wait for a quarter second of data.
            if span >= 0.25 {
                self.progress.speed = (self.moved - b0) as f64 / span;
            }
        }
    }

    fn emit_progress(&mut self) {
        let now = Instant::now();
        self.last_emit = now;
        self.update_speed(now);
        let active = self.started.elapsed().saturating_sub(self.paused_for);
        self.progress.elapsed = active;
        if active.as_secs_f64() >= 0.25 {
            self.progress.average = self.moved as f64 / active.as_secs_f64();
        }
        // The ETA follows the long-run average once there is some history (steadier than
        // the instant speed), and the instant speed before that.
        let rate = if active >= Duration::from_secs(5) && self.progress.average > 0.0 {
            0.5 * self.progress.average + 0.5 * self.progress.speed
        } else {
            self.progress.speed.max(self.progress.average)
        };
        let left = self.progress.total_bytes.saturating_sub(self.progress.done_bytes);
        self.progress.eta = (rate > 1.0).then(|| Duration::from_secs_f64(left as f64 / rate));
        self.emit(Event::Progress(self.progress));
    }

    pub fn run(mut self) {
        let summary = match self.run_inner() {
            Ok(summary) => summary,
            Err(Cancelled) => {
                self.log(tr("Cancelled").into());
                let mut s = self.summary();
                s.cancelled = true;
                s
            }
        };
        self.emit_progress();
        // Finished: nothing is moving any more.
        self.progress.speed = 0.0;
        self.progress.eta = Some(Duration::ZERO);
        self.emit(Event::Progress(self.progress));
        self.emit(Event::Finished(summary));
    }

    fn summary(&self) -> Summary {
        let mut s = Summary::default();
        for state in &self.states {
            match state {
                FileState::Done | FileState::Verified => s.done += 1,
                FileState::Skipped => s.skipped += 1,
                FileState::Failed(_) => s.failed += 1,
                _ => {}
            }
        }
        s
    }

    fn run_inner(&mut self) -> Result<Summary, Cancelled> {
        let mut items: Vec<Item> = Vec::new();
        // Indices in `items` of sources moved by a plain rename.
        let mut renamed = Vec::new();
        while self.spec.waits {
            match self.control.recv() {
                Ok(Control::Resume) => self.spec.waits = false,
                // There is nothing to pause yet.
                Ok(Control::Pause) => {}
                Ok(other) => self.obey(other)?,
                Err(_) => return Err(Cancelled),
            }
        }
        for (src, dst) in std::mem::take(&mut self.spec.exact) {
            self.spec.sources.clear();
            let mut errors = Vec::new();
            plan::walk(&src, &dst, &mut items, &mut errors);
            for e in errors {
                self.log(e);
            }
        }
        for src in self.spec.sources.clone() {
            self.poll()?;
            let Some(name) = src.file_name() else {
                self.log(trf!("{path}: cannot copy a root folder", path = src.display()));
                continue;
            };
            let mut dst = self.spec.dest_dir.join(name);
            let canon_src = fs::canonicalize(&src).unwrap_or_else(|_| src.clone());
            let canon_dest = fs::canonicalize(&self.spec.dest_dir).unwrap_or_else(|_| self.spec.dest_dir.clone());
            if src.is_dir() && !src.is_symlink() && canon_dest.starts_with(&canon_src) {
                self.log(trf!("{path}: cannot copy a folder into itself", path = src.display()));
                continue;
            }
            if dst == src {
                if self.spec.op == Op::Move {
                    continue;
                }
                dst = unique_path(&self.spec.dest_dir, &name.to_string_lossy());
            }
            if self.spec.op == Op::Move && fs::symlink_metadata(&dst).is_err() && fs::rename(&src, &dst).is_ok() {
                renamed.push(items.len());
                items.push(Item {
                    src,
                    dst,
                    kind: Kind::File,
                    size: 0,
                });
                continue;
            }
            let mut errors = Vec::new();
            plan::walk(&src, &dst, &mut items, &mut errors);
            for e in errors {
                self.log(e);
            }
        }
        self.states = vec![FileState::Pending; items.len()];
        let listed = items
            .iter()
            .map(|i| FileItem {
                src: i.src.clone(),
                dst: i.dst.clone(),
                size: i.size,
                state: FileState::Pending,
            })
            .collect();
        self.emit(Event::Planned(listed));
        self.progress.total_files = items.len();
        self.progress.total_bytes = items.iter().map(|i| i.size).sum();
        self.started = Instant::now();
        self.restart_speed();
        self.emit(Event::Progress(self.progress));

        for &i in &renamed {
            self.set_state(i, FileState::Done);
            self.progress.done_files += 1;
        }
        for index in 0..items.len() {
            if renamed.contains(&index) {
                continue;
            }
            self.poll()?;
            let Some(item) = items.get(index).cloned() else {
                continue;
            };
            if self.goes_together(&item) {
                self.together_bytes += item.size;
                self.together.push(Small {
                    index,
                    src: item.src,
                    dst: item.dst,
                });
                if self.together.len() >= many::FILES || self.together_bytes >= many::BYTES {
                    self.copy_together(&items)?;
                }
                continue;
            }
            // Folders are made while the files wait: those that come after are inside.
            if item.kind != Kind::Dir {
                self.copy_together(&items)?;
            }
            self.copy_alone(index, &item)?;
        }
        self.copy_together(&items)?;
        self.progress.current = None;
        // The originals only go once the disk has their copies.
        if self.unkept && !many::drive_to_disk(&self.spec.dest_dir) {
            self.log(tr("The disk does not confirm that it has the copies").into());
            if self.spec.op == Op::Move {
                self.log(tr("The originals have not been removed").into());
                return Ok(self.summary());
            }
        }
        if self.spec.op == Op::Move {
            self.remove_moved_sources(&items, &renamed);
        }
        Ok(self.summary())
    }

    /// Whether it is a small file with nothing at its target, and there is something to win.
    fn goes_together(&mut self, item: &Item) -> bool {
        // One by one there is still something to win where the disk can be told once for all.
        let useful = self.spec.at_once > 1 || cfg!(target_os = "linux");
        if !useful || self.spec.limit.is_some() || item.kind != Kind::File || item.size > many::SMALL {
            return false;
        }
        let Some(folder) = item.dst.parent() else { return false };
        if self.same_drive.as_ref().is_none_or(|(last, _)| last != folder) {
            let same = many::drive_of(folder) == many::drive_of(&self.spec.dest_dir);
            self.same_drive = Some((folder.to_path_buf(), same));
        }
        self.same_drive.as_ref().is_some_and(|(_, same)| *same) && fs::symlink_metadata(&item.dst).is_err()
    }

    /// Copies the small files that were waiting. Those that fail are done again, alone.
    fn copy_together(&mut self, items: &[Item]) -> Result<(), Cancelled> {
        let files = std::mem::take(&mut self.together);
        self.together_bytes = 0;
        if files.is_empty() {
            return Ok(());
        }
        let (orders, workers, verify) = (many::Orders::default(), self.spec.at_once.max(1), self.spec.verify);
        let to_disk = !cfg!(target_os = "linux");
        self.unkept |= !to_disk;
        let mut failed = Vec::new();
        let (tell, told) = crossbeam_channel::unbounded();
        let result = std::thread::scope(|scope| {
            let (files, orders) = (&files, &orders);
            scope.spawn(move || many::copy(files, workers, verify, to_disk, orders, &tell));
            let mut result = Ok(());
            // It ends when the last worker does.
            loop {
                match told.recv_timeout(Duration::from_millis(50)) {
                    Ok((index, true)) => {
                        let size = items.get(index).map_or(0, |i| i.size);
                        self.progress.current = Some(index);
                        self.progress.current_size = size;
                        self.progress.current_done = 0;
                        self.progress.done_files += 1;
                        self.set_state(
                            index,
                            if verify.is_some() {
                                FileState::Verified
                            } else {
                                FileState::Done
                            },
                        );
                        self.account(size);
                    }
                    Ok((index, false)) => failed.push(index),
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                }
                while result.is_ok()
                    && let Ok(control) = self.control.try_recv()
                {
                    if control == Control::Pause {
                        orders.paused.store(true, Ordering::Relaxed);
                    }
                    result = self.obey(control);
                    orders.paused.store(false, Ordering::Relaxed);
                    orders.cancelled.store(result.is_err(), Ordering::Relaxed);
                }
            }
            result
        });
        result?;
        // A slow disk is told each time: if not, everything would seem done and it would be
        // still writing.
        if workers < 2 && !to_disk {
            many::drive_to_disk(&self.spec.dest_dir);
        }
        failed.sort_unstable();
        for index in failed {
            self.poll()?;
            if let Some(item) = items.get(index) {
                self.copy_alone(index, item)?;
            }
        }
        Ok(())
    }

    fn copy_alone(&mut self, index: usize, item: &Item) -> Result<(), Cancelled> {
        self.progress.current = Some(index);
        self.progress.current_done = 0;
        self.progress.current_size = item.size;
        let before = self.progress.done_bytes;
        let state = match self.transfer(index, item) {
            Ok(Outcome::Done) => FileState::Done,
            Ok(Outcome::Verified) => FileState::Verified,
            Ok(Outcome::Skipped) => FileState::Skipped,
            Err(TransferError::Cancelled) => {
                self.set_state(index, FileState::Failed("cancelled".into()));
                return Err(Cancelled);
            }
            Err(TransferError::Io(message)) => {
                // Who has it says more than the reason of the system.
                let programs = ferret_core::ops::users_of(&[item.src.clone(), item.dst.clone()]);
                let message = if programs.is_empty() {
                    message
                } else {
                    trf!("it is in use by {programs}", programs = programs.join(", "))
                };
                self.log(format!("{}: {message}", item.src.display()));
                FileState::Failed(message)
            }
        };
        // Skipped and failed files still count as processed bytes for the bar.
        self.progress.done_bytes = before + item.size;
        self.progress.done_files += 1;
        self.set_state(index, state);
        self.emit_progress();
        Ok(())
    }

    /// Deletes sources whose copy succeeded, children first.
    fn remove_moved_sources(&mut self, items: &[Item], renamed: &[usize]) {
        for (index, item) in items.iter().enumerate().rev() {
            if renamed.contains(&index) {
                continue;
            }
            let ok = matches!(self.states.get(index), Some(FileState::Done | FileState::Verified));
            let result = match item.kind {
                Kind::Dir => fs::remove_dir(&item.src).or_else(|e| match e.kind() {
                    // Kept children (skipped/failed) keep their folder.
                    io::ErrorKind::DirectoryNotEmpty => Ok(()),
                    _ => Err(e),
                }),
                _ if ok => fs::remove_file(&item.src),
                _ => Ok(()),
            };
            if let Err(e) = result {
                self.log(trf!(
                    "{path}: cannot remove source: {e}",
                    path = item.src.display(),
                    e = e
                ));
            }
        }
    }

    fn transfer(&mut self, index: usize, item: &Item) -> Result<Outcome, TransferError> {
        match &item.kind {
            Kind::Dir => {
                match fs::symlink_metadata(&item.dst) {
                    Ok(m) if m.is_dir() => {}
                    Ok(_) => return Err(TransferError::Io(tr("a file with that name exists").into())),
                    Err(_) => fs::create_dir(&item.dst).map_err(TransferError::io)?,
                }
                if let Ok(m) = fs::metadata(&item.src) {
                    let _ = fs::set_permissions(&item.dst, strip_special_bits(m.permissions()));
                }
                Ok(Outcome::Done)
            }
            Kind::Link(target) => {
                let Some(dst) = self.resolve_target(index, item)? else {
                    return Ok(Outcome::Skipped);
                };
                if fs::symlink_metadata(&dst).is_ok() {
                    fs::remove_file(&dst).map_err(TransferError::io)?;
                }
                ferret_core::platform::symlink(target, &dst).map_err(TransferError::io)?;
                Ok(Outcome::Done)
            }
            Kind::File => {
                let Some(dst) = self.resolve_target(index, item)? else {
                    return Ok(Outcome::Skipped);
                };
                self.set_state(index, FileState::Copying);
                self.copy_file(&item.src, &dst)?;
                if let Some(algo) = self.spec.verify {
                    self.set_state(index, FileState::Verifying);
                    let cancel = Cancel::new();
                    let a =
                        hash_file(&item.src, algo, &cancel, |_| {}).map_err(|e| TransferError::Io(e.to_string()))?;
                    self.poll().map_err(|_| TransferError::Cancelled)?;
                    let b = hash_file(&dst, algo, &cancel, |_| {}).map_err(|e| TransferError::Io(e.to_string()))?;
                    if a != b {
                        return Err(TransferError::Io(trf!(
                            "{what} mismatch after copy",
                            what = algo.label()
                        )));
                    }
                    return Ok(Outcome::Verified);
                }
                Ok(Outcome::Done)
            }
        }
    }

    /// Applies the conflict policy; `None` means skip.
    fn resolve_target(&mut self, index: usize, item: &Item) -> Result<Option<PathBuf>, TransferError> {
        let Ok(dst_meta) = fs::symlink_metadata(&item.dst) else {
            return Ok(Some(item.dst.clone()));
        };
        if dst_meta.is_dir() {
            return Err(TransferError::Io(tr("a folder with that name exists").into()));
        }
        let src_meta = fs::symlink_metadata(&item.src).map_err(TransferError::io)?;
        let resolution = match self.policy {
            ConflictPolicy::Overwrite => Resolution::Overwrite,
            ConflictPolicy::OverwriteIfNewer => Resolution::OverwriteIfNewer,
            ConflictPolicy::Skip => Resolution::Skip,
            ConflictPolicy::Rename => Resolution::Rename,
            ConflictPolicy::Ask => {
                self.emit(Event::Conflict(Conflict {
                    index,
                    src: item.src.clone(),
                    dst: item.dst.clone(),
                    src_size: src_meta.len(),
                    dst_size: dst_meta.len(),
                    src_modified: src_meta.modified().ok(),
                    dst_modified: dst_meta.modified().ok(),
                }));
                let since = Instant::now();
                let answer = self.wait_resolution();
                // Time spent waiting for the user is not copy time.
                self.paused_for += since.elapsed();
                self.restart_speed();
                answer?
            }
        };
        Ok(match resolution {
            Resolution::Overwrite => Some(item.dst.clone()),
            Resolution::Skip => None,
            Resolution::OverwriteIfNewer => match (src_meta.modified(), dst_meta.modified()) {
                (Ok(s), Ok(d)) if s > d => Some(item.dst.clone()),
                _ => None,
            },
            Resolution::Rename => {
                let dir = item.dst.parent().unwrap_or(Path::new("/"));
                let name = item
                    .dst
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                Some(unique_path(dir, &name))
            }
        })
    }

    fn wait_resolution(&mut self) -> Result<Resolution, TransferError> {
        loop {
            match self.control.recv() {
                Ok(Control::Resolve {
                    resolution,
                    apply_to_all,
                }) => {
                    if apply_to_all {
                        self.policy = match resolution {
                            Resolution::Overwrite => ConflictPolicy::Overwrite,
                            Resolution::OverwriteIfNewer => ConflictPolicy::OverwriteIfNewer,
                            Resolution::Skip => ConflictPolicy::Skip,
                            Resolution::Rename => ConflictPolicy::Rename,
                        };
                    }
                    return Ok(resolution);
                }
                Ok(Control::Cancel) | Err(_) => return Err(TransferError::Cancelled),
                Ok(Control::Pause) => self.pause().map_err(|_| TransferError::Cancelled)?,
                Ok(Control::SetVerify(v)) => self.spec.verify = v,
                Ok(Control::SetLimit(l)) => self.set_limit(l),
                Ok(Control::Resume) => {}
            }
        }
    }

    fn copy_file(&mut self, src: &Path, dst: &Path) -> Result<(), TransferError> {
        let src_meta = fs::metadata(src).map_err(TransferError::io)?;
        let (part, output, mut offset) = if self.spec.resume {
            open_resumable(src, &src_meta, dst).map_err(TransferError::io)?
        } else {
            let (p, f) = create_part_file(dst).map_err(TransferError::io)?;
            (p, f, 0)
        };
        if offset > 0 {
            self.emit(Event::Log(trf!(
                "Resuming {path} at {size}",
                path = dst.display(),
                size = ferret_core::format::size(offset)
            )));
            self.account_resumed(offset);
        }
        let mut output = Some(output);
        let mut attempt = 0;
        let result = loop {
            let out = match output.take() {
                Some(f) => f,
                None => OpenOptions::new().write(true).open(&part).map_err(TransferError::io)?,
            };
            let mut written = offset;
            match self.copy_into(src, out, &mut written) {
                Err(TransferError::Io(e)) if attempt < self.spec.retries => {
                    attempt += 1;
                    let wait = Duration::from_millis(500 << attempt.min(4));
                    self.emit(Event::Log(trf!(
                        "{path}: {e}. Retrying ({attempt} of {retries})",
                        path = src.display(),
                        e = e,
                        attempt = attempt,
                        retries = self.spec.retries
                    )));
                    self.sleep_polling(wait).map_err(|_| TransferError::Cancelled)?;
                    offset = written;
                }
                other => break other,
            }
        };
        match result {
            Ok(()) => fs::rename(&part, dst).map_err(|e| {
                let _ = fs::remove_file(&part);
                TransferError::io(e)
            }),
            // A failed copy keeps its part so the next attempt continues it.
            Err(TransferError::Io(e)) if self.spec.resume => Err(TransferError::Io(e)),
            Err(e) => {
                let _ = fs::remove_file(&part);
                Err(e)
            }
        }
    }

    /// Waits, still answering pause and cancel.
    fn sleep_polling(&mut self, wait: Duration) -> Result<(), Cancelled> {
        let until = Instant::now() + wait;
        while Instant::now() < until {
            self.poll()?;
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    /// Copies `src` into `output` from `*offset` on; `*offset` follows what is written,
    /// so a retry continues where this attempt stopped.
    fn copy_into(&mut self, src: &Path, mut output: fs::File, offset: &mut u64) -> Result<(), TransferError> {
        use std::io::Seek;
        let mut input = fs::File::open(src).map_err(TransferError::io)?;
        let meta = input.metadata().map_err(TransferError::io)?;
        if *offset > 0 {
            input.seek(io::SeekFrom::Start(*offset)).map_err(TransferError::io)?;
            output.set_len(*offset).map_err(TransferError::io)?;
            output.seek(io::SeekFrom::Start(*offset)).map_err(TransferError::io)?;
        }
        let mut buf = vec![0u8; self.spec.buffer_size.clamp(4096, 64 * 1024 * 1024)];
        // The OS accepts writes into RAM far faster than a USB stick takes them, then
        // stalls on the final flush: the speed would read GB/s, then freeze. Flushing
        // every few MB keeps the cache small, so the speed and the ETA are the disk's.
        let mut unflushed: u64 = 0;
        loop {
            self.poll().map_err(|_| TransferError::Cancelled)?;
            let n = match input.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(TransferError::io(e)),
            };
            output
                .write_all(buf.get(..n).unwrap_or_default())
                .map_err(TransferError::io)?;
            unflushed += n as u64;
            if unflushed >= FLUSH_EVERY {
                output.sync_data().map_err(TransferError::io)?;
                unflushed = 0;
            }
            *offset += n as u64;
            self.account(n as u64);
            self.throttle(n as u64);
        }
        output.sync_all().map_err(TransferError::io)?;
        let _ = output.set_permissions(strip_special_bits(meta.permissions()));
        if let Ok(modified) = meta.modified() {
            let _ = output.set_modified(modified);
        }
        Ok(())
    }
}

/// Bytes written between flushes to the disk (see `copy_into`).
const FLUSH_EVERY: u64 = 16 << 20;

static PART_SEQ: AtomicU64 = AtomicU64::new(0);

pub(crate) fn create_part_file(dst: &Path) -> io::Result<(PathBuf, fs::File)> {
    let pid = std::process::id();
    let name = dst
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for _ in 0..64 {
        let seq = PART_SEQ.fetch_add(1, Ordering::Relaxed);
        let part = dst.with_file_name(format!(".{name}.{pid}.{seq}.ferret-part"));
        match OpenOptions::new().write(true).create_new(true).open(&part) {
            Ok(file) => return Ok((part, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        tr("could not allocate unique temporary file"),
    ))
}

/// The partial copy of `src` at `dst`, named after the source's path, size and
/// modification time so only an unchanged source continues it. Returns where to
/// continue.
fn open_resumable(src: &Path, meta: &fs::Metadata, dst: &Path) -> io::Result<(PathBuf, fs::File, u64)> {
    use std::io::Seek;
    let part = crate::part_path(src, meta, dst);
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&part)?;
    let mut have = file.metadata()?.len();
    if have > meta.len() {
        have = 0;
    }
    // The tail written last may not have reached the disk: check it against the source.
    if have > 0 {
        let check = have.min(RESUME_CHECK);
        let start = have - check;
        let mut a = vec![0u8; check as usize];
        let mut b = vec![0u8; check as usize];
        let mut source = fs::File::open(src)?;
        source.seek(io::SeekFrom::Start(start))?;
        file.seek(io::SeekFrom::Start(start))?;
        let same = source.read_exact(&mut a).is_ok() && file.read_exact(&mut b).is_ok() && a == b;
        if !same {
            have = 0;
        }
    }
    file.set_len(have)?;
    file.seek(io::SeekFrom::Start(have))?;
    Ok((part, file, have))
}

/// Bytes compared before continuing a partial copy.
const RESUME_CHECK: u64 = 1 << 20;

pub(crate) fn strip_special_bits(perms: fs::Permissions) -> fs::Permissions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::Permissions::from_mode(perms.mode() & !0o6000)
    }
    #[cfg(not(unix))]
    {
        perms
    }
}

enum TransferError {
    Cancelled,
    Io(String),
}

impl TransferError {
    fn io(e: io::Error) -> Self {
        Self::Io(ferret_core::error::friendly_io(&e))
    }
}
