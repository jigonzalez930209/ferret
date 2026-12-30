//! Ferret's transfer engine.
//!
//! [`start`] runs one job (copy or move of several sources into a folder) on a worker
//! thread. The UI talks to it only through channels: [`Event`]s out, [`Control`]s in.
//! Every file is written to a temporary `.ferret-part` sibling and renamed into place,
//! so a cancelled or failed copy never leaves a truncated file under the real name.
//! A failing file is logged and the job continues with the next one.
mod engine;
mod many;
mod plan;

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crossbeam_channel::{Receiver, Sender};
pub use ferret_core::props::HashAlgo;
pub use ferret_core::settings::ConflictPolicy;
use ferret_core::worker::Waker;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Copy,
    Move,
}

#[derive(Clone, Debug)]
pub struct JobSpec {
    pub op: Op,
    pub sources: Vec<PathBuf>,
    pub dest_dir: PathBuf,
    /// Hash source and target after each file.
    pub verify: Option<HashAlgo>,
    pub conflict: ConflictPolicy,
    pub buffer_size: usize,
    /// Keep the partial copy of a file that failed, and continue it next time.
    pub resume: bool,
    /// Attempts after a read or write error, each continuing where it stopped.
    pub retries: u32,
    /// Bytes per second at most (None = as fast as possible).
    pub limit: Option<u64>,
    /// How many small files are copied at once. On a disk that spins, more than one is slower.
    pub at_once: usize,
    /// Does nothing until [`Control::Resume`].
    pub waits: bool,
    /// Exactly these, each to its own place, instead of `sources`: those that failed before.
    pub exact: Vec<(PathBuf, PathBuf)>,
}

impl JobSpec {
    pub fn new(op: Op, sources: Vec<PathBuf>, dest_dir: PathBuf) -> Self {
        Self {
            op,
            sources,
            dest_dir,
            verify: None,
            conflict: ConflictPolicy::Ask,
            buffer_size: 1 << 20,
            resume: true,
            retries: 3,
            limit: None,
            at_once: 1,
            waits: false,
            exact: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileState {
    Pending,
    Copying,
    Verifying,
    Done,
    Verified,
    Skipped,
    Failed(String),
}

impl FileState {
    pub fn is_finished(&self) -> bool {
        matches!(self, Self::Done | Self::Verified | Self::Skipped | Self::Failed(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileItem {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub size: u64,
    pub state: FileState,
}

/// A conflict waiting for [`Control::Resolve`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub index: usize,
    pub src: PathBuf,
    pub dst: PathBuf,
    pub src_size: u64,
    pub dst_size: u64,
    pub src_modified: Option<SystemTime>,
    pub dst_modified: Option<SystemTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    Overwrite,
    OverwriteIfNewer,
    Skip,
    Rename,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    pub total_bytes: u64,
    pub done_bytes: u64,
    pub total_files: usize,
    pub done_files: usize,
    /// Index of the file being copied.
    pub current: Option<usize>,
    pub current_done: u64,
    pub current_size: u64,
    /// Bytes per second over the last ~second.
    pub speed: f64,
    /// Bytes per second since the start, paused time excluded.
    pub average: f64,
    pub eta: Option<Duration>,
    pub elapsed: Duration,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.total_bytes == 0 {
            if self.total_files == 0 {
                1.0
            } else {
                self.done_files as f32 / self.total_files as f32
            }
        } else {
            (self.done_bytes as f64 / self.total_bytes as f64) as f32
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub done: usize,
    pub skipped: usize,
    pub failed: usize,
    pub cancelled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The file list is known (folders are expanded).
    Planned(Vec<FileItem>),
    State(usize, FileState),
    Progress(Progress),
    Conflict(Conflict),
    Paused(bool),
    Log(String),
    Finished(Summary),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Pause,
    Resume,
    Cancel,
    Resolve {
        resolution: Resolution,
        apply_to_all: bool,
    },
    /// Turn verification on or off for the files not yet copied.
    SetVerify(Option<HashAlgo>),
    /// Changes the speed limit while copying (bytes per second).
    SetLimit(Option<u64>),
}

/// Where an interrupted copy of `src` (with its current metadata) to `dst` keeps
/// its partial data: next to `dst`, hidden, named after the source's path, size and
/// modification time, so only the same unchanged source continues it.
pub fn part_path(src: &std::path::Path, meta: &std::fs::Metadata, dst: &std::path::Path) -> PathBuf {
    let stamp = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let name = dst
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let id = blake3::hash(format!("{}:{}:{stamp}", src.display(), meta.len()).as_bytes());
    dst.with_file_name(format!(".{name}.{}.ferret-part", &id.to_hex()[..12]))
}

/// The UI side of a running job.
pub struct Handle {
    pub events: Receiver<Event>,
    control: Sender<Control>,
}

impl Handle {
    pub fn send(&self, control: Control) {
        let _ = self.control.send(control);
    }
    pub fn pause(&self) {
        self.send(Control::Pause);
    }
    pub fn resume(&self) {
        self.send(Control::Resume);
    }
    pub fn cancel(&self) {
        self.send(Control::Cancel);
    }
    pub fn set_verify(&self, verify: Option<HashAlgo>) {
        self.send(Control::SetVerify(verify));
    }
    pub fn set_limit(&self, bytes_per_sec: Option<u64>) {
        self.send(Control::SetLimit(bytes_per_sec));
    }
    pub fn resolve(&self, resolution: Resolution, apply_to_all: bool) {
        self.send(Control::Resolve {
            resolution,
            apply_to_all,
        });
    }
}

/// Starts a job on its own thread.
pub fn start(spec: JobSpec, waker: Waker) -> Handle {
    let (event_tx, events) = crossbeam_channel::unbounded();
    let (control, control_rx) = crossbeam_channel::unbounded();
    let spawned = std::thread::Builder::new().name("ferret-copy".into()).spawn(move || {
        engine::Engine::new(spec, event_tx, control_rx, waker).run();
    });
    if let Err(error) = spawned {
        log::error!("cannot start copy worker: {error}");
    }
    Handle { events, control }
}
