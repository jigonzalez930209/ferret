//! Small files, several at once: most of their time goes in waiting for the disk.
//!
//! Only what cannot go wrong for others goes here: files with nothing at their target. Whatever
//! fails is left as if it had not been tried, for the engine to do it alone and say what happens.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crossbeam_channel::Sender;
use ferret_core::props::{HashAlgo, hash_file};
use ferret_core::worker::Cancel;

use crate::engine::{create_part_file, strip_special_bits};

/// Larger ones are copied alone, with their own progress.
pub const SMALL: u64 = 1 << 20;
/// How many go together, and their bytes at most.
pub const FILES: usize = 512;
pub const BYTES: u64 = 32 << 20;

pub struct Small {
    pub index: usize,
    pub src: PathBuf,
    pub dst: PathBuf,
}

/// What the workers are told while they work.
#[derive(Default)]
pub struct Orders {
    pub paused: AtomicBool,
    pub cancelled: AtomicBool,
}

/// Copies them with `workers` threads. Tells the index of each and whether it is done.
pub fn copy(
    files: &[Small],
    workers: usize,
    verify: Option<HashAlgo>,
    to_disk: bool,
    orders: &Orders,
    done: &Sender<(usize, bool)>,
) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers.min(files.len()) {
            let done = done.clone();
            let next = &next;
            scope.spawn(move || {
                while !orders.cancelled.load(Ordering::Relaxed) {
                    if orders.paused.load(Ordering::Relaxed) {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        continue;
                    }
                    let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) else {
                        break;
                    };
                    let result = one(&file.src, &file.dst, verify, to_disk);
                    if let Err(e) = &result {
                        log::debug!("again, alone: {}: {e}", file.src.display());
                    }
                    let _ = done.send((file.index, result.is_ok()));
                }
            });
        }
    });
}

fn one(src: &Path, dst: &Path, verify: Option<HashAlgo>, to_disk: bool) -> io::Result<()> {
    let mut input = fs::File::open(src)?;
    let meta = input.metadata()?;
    // One that was left half done goes on where it was.
    if fs::symlink_metadata(crate::part_path(src, &meta, dst)).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let (part, mut output) = create_part_file(dst)?;
    let written = (|| {
        io::copy(&mut input, &mut output)?;
        let _ = output.set_permissions(strip_special_bits(meta.permissions()));
        if let Ok(modified) = meta.modified() {
            let _ = output.set_modified(modified);
        }
        if to_disk {
            output.sync_all()?;
        }
        drop(output);
        // Before it has its name: one that is not the same never looks finished.
        if let Some(algo) = verify {
            let hash = |p: &Path| hash_file(p, algo, &Cancel::new(), |_| {}).map_err(io::Error::other);
            if hash(src)? != hash(&part)? {
                return Err(io::Error::other("it is not the same"));
            }
        }
        // Somebody else may have put one there meanwhile.
        if fs::symlink_metadata(dst).is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        fs::rename(&part, dst)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}

/// Has the drive of `folder` keep all that was written to it. `false`: the system cannot, and
/// each file has to be told on its own.
pub fn drive_to_disk(folder: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        let synced = fs::File::open(folder).and_then(|f| Ok(rustix::fs::syncfs(&f)?));
        if let Err(e) = &synced {
            log::warn!("{}: {e}", folder.display());
        }
        synced.is_ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = folder;
        false
    }
}

/// A number for the drive a folder is in: the files of another one are not kept by
/// [`drive_to_disk`].
pub fn drive_of(folder: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(folder).ok().map(|m| m.dev())
    }
    #[cfg(not(unix))]
    {
        let _ = folder;
        Some(0)
    }
}
