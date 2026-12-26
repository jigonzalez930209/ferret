//! Recursive folder sizes, remembered between runs in a small local database.
//!
//! Each folder has one record: its modification time when it was read, the bytes and
//! number of the files directly inside it, and the names of its sub-folders. Measuring
//! a tree then costs **one `stat` per folder**: a folder whose modification time has
//! not changed (adding, removing or renaming an entry changes it) is not listed again,
//! its record is used and only its sub-folders are visited. Folders that changed are
//! read and their record replaced; the records of sub-folders that disappeared are
//! deleted with them.
//!
//! Two safeguards keep the numbers honest:
//! - a record written less than [`RACY_SECS`] after the folder changed is not trusted
//!   (a change in the same clock tick would leave the time unchanged), and
//! - records older than [`MAX_AGE`] are read again, which catches files that grew in
//!   place (writing into a file does not touch its folder's time).
//!
//! Measuring stays on one file system: mount points below the root are skipped, so a
//! measure of `/` does not wander into `/proc` or network shares. Symbolic links are
//! counted as entries but not followed. Hard links count once per link.
//!
//! Folders are read on several threads: each one is a task of its own, and the last task to
//! finish below a folder adds up and reports it. Records are written in batches by whichever
//! thread finds one due, while the others go on reading.
//!
//! Entries can be left out ([`Measure::rules`]). A record then remembers which rules it was
//! read with, and other rules read the folder again.
//!
//! Without a database (it could not be opened, for instance because another Ferret
//! window holds it) everything still works, reading every folder.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::usage::Rules;
use redb::{Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};

/// Records written this soon after the folder changed are not trusted.
pub const RACY_SECS: u64 = 2;
/// Records older than this are read again.
pub const MAX_AGE: Duration = Duration::from_secs(3 * 24 * 3600);
/// A database file bigger than this is started afresh.
pub const MAX_DB_BYTES: u64 = 512 * 1024 * 1024;

const TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("folders-v1");
const FORMAT: u8 = 1;
/// A record read with something left out: the fingerprint of the rules comes first.
const FORMAT_RULES: u8 = 2;
/// Entries read from one folder between two looks at whether to stop.
const CANCEL_EVERY: usize = 256;
/// Pending record writes are committed this often, so a cancelled walk keeps its work.
const FLUSH_EVERY: Duration = Duration::from_secs(1);
const FLUSH_RECORDS: usize = 4096;

/// What a folder holds, everything below it included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub bytes: u64,
    pub files: u64,
    /// Folders below (not counting the folder itself).
    pub dirs: u64,
    /// Entries that could not be read.
    pub errors: u64,
}

impl Totals {
    fn add(&mut self, other: &Totals) {
        self.bytes += other.bytes;
        self.files += other.files;
        self.dirs += other.dirs;
        self.errors += other.errors;
    }
}

/// How to measure.
#[derive(Clone, Copy, Debug, Default)]
pub struct Measure<'a> {
    /// Report folders down to this depth below the root (0: only the root).
    pub report_depth: usize,
    /// Read every folder again, ignoring the records.
    pub force: bool,
    /// What is left out: neither counted nor reported.
    pub rules: Option<&'a Rules>,
}

/// A folder whose measure finished, reported as soon as it is known.
#[derive(Debug)]
pub struct Found<'a> {
    pub path: &'a Path,
    pub parent: Option<&'a Path>,
    /// 0 for the root.
    pub depth: usize,
    pub totals: Totals,
}

/// One folder's own content, as stored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Record {
    mtime: (i64, u32),
    scanned: u64,
    bytes: u64,
    files: u64,
    errors: u32,
    subdirs: Vec<String>,
    /// [`Rules::fingerprint`] of what was left out of `bytes` and `files`.
    rules: u64,
}

impl Record {
    fn encode(&self) -> Vec<u8> {
        let names: usize = self.subdirs.iter().map(|s| s.len() + 4).sum();
        let mut out = Vec::with_capacity(53 + names);
        if self.rules == 0 {
            out.push(FORMAT);
        } else {
            out.push(FORMAT_RULES);
            out.extend_from_slice(&self.rules.to_le_bytes());
        }
        out.extend_from_slice(&self.mtime.0.to_le_bytes());
        out.extend_from_slice(&self.mtime.1.to_le_bytes());
        out.extend_from_slice(&self.scanned.to_le_bytes());
        out.extend_from_slice(&self.bytes.to_le_bytes());
        out.extend_from_slice(&self.files.to_le_bytes());
        out.extend_from_slice(&self.errors.to_le_bytes());
        out.extend_from_slice(&(self.subdirs.len() as u32).to_le_bytes());
        for name in &self.subdirs {
            out.extend_from_slice(&(name.len() as u32).to_le_bytes());
            out.extend_from_slice(name.as_bytes());
        }
        out
    }

    /// `None` for anything malformed or of another format: the folder is read again.
    fn decode(data: &[u8]) -> Option<Self> {
        let mut r = Reader(data);
        let rules = match r.take(1)?[0] {
            FORMAT => 0,
            FORMAT_RULES => u64::from_le_bytes(r.array()?),
            _ => return None,
        };
        let mtime = (i64::from_le_bytes(r.array()?), u32::from_le_bytes(r.array()?));
        let scanned = u64::from_le_bytes(r.array()?);
        let bytes = u64::from_le_bytes(r.array()?);
        let files = u64::from_le_bytes(r.array()?);
        let errors = u32::from_le_bytes(r.array()?);
        let count = u32::from_le_bytes(r.array()?) as usize;
        let mut subdirs = Vec::with_capacity(count.min(4096));
        for _ in 0..count {
            let len = u32::from_le_bytes(r.array()?) as usize;
            let name = std::str::from_utf8(r.take(len)?).ok()?.to_owned();
            if name == "." || name == ".." || name.contains('/') || name.contains('\\') || name.contains('\0') {
                return None;
            }
            subdirs.push(name);
        }
        r.0.is_empty().then_some(Self {
            mtime,
            scanned,
            bytes,
            files,
            errors,
            subdirs,
            rules,
        })
    }

    fn trusted(&self, mtime: (i64, u32), now: u64, rules: u64) -> bool {
        self.mtime == mtime
            && self.rules == rules
            && self.scanned >= (mtime.0.max(0) as u64).saturating_add(RACY_SECS)
            && now.saturating_sub(self.scanned) < MAX_AGE.as_secs()
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Some(head)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }
}

fn unix_time(time: SystemTime) -> (i64, u32) {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_secs() as i64, d.subsec_nanos()),
        Err(e) => (-(e.duration().as_secs() as i64), e.duration().subsec_nanos()),
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The folder-size index. Cheap to share: measure from one worker thread at a time.
pub struct SizeIndex {
    db: Option<Database>,
}

impl SizeIndex {
    /// Opens (or creates) the database at `path`. Falls back to no database, logged,
    /// when it cannot be opened; a file that is damaged or too big is started afresh.
    pub fn open(path: &Path) -> Self {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if fs::metadata(path).is_ok_and(|m| m.len() > MAX_DB_BYTES) {
            let _ = fs::remove_file(path);
        }
        let db = match Database::create(path) {
            Ok(db) => Some(db),
            Err(redb::DatabaseError::DatabaseAlreadyOpen) => {
                log::info!("size index {} is in use: sizes are not remembered", path.display());
                None
            }
            Err(error) => {
                log::warn!("size index {} unusable ({error}): starting afresh", path.display());
                let _ = fs::remove_file(path);
                Database::create(path)
                    .map_err(|e| log::warn!("size index disabled: {e}"))
                    .ok()
            }
        };
        Self { db }
    }

    /// No database: every measure reads every folder.
    pub fn in_memory() -> Self {
        Self { db: None }
    }

    /// Whether sizes are remembered between runs.
    pub fn is_persistent(&self) -> bool {
        self.db.is_some()
    }

    /// Measures `root`, reporting folders down to `how.report_depth` through `found`
    /// as each one finishes (children before their parent, one call at a time, from any
    /// of the reading threads). Returns `None` when `cancelled` turned true; the folders
    /// read so far stay remembered.
    pub fn measure(
        &self,
        root: &Path,
        how: Measure<'_>,
        cancelled: &(dyn Fn() -> bool + Sync),
        found: &mut (dyn FnMut(Found<'_>) + Send),
    ) -> Option<Totals> {
        let meta = fs::symlink_metadata(root).ok()?;
        if !meta.is_dir() {
            return None;
        }
        let read = self.db.as_ref().and_then(|db| db.begin_read().ok());
        let table = read.as_ref().and_then(|r| r.open_table(TABLE).ok());
        let rules = how.rules.map(|r| r.inside(root)).unwrap_or_default();
        let walk = Walk {
            index: self,
            table: table.as_ref(),
            how,
            fingerprint: rules.fingerprint(),
            rules,
            cancelled,
            found: Mutex::new(found),
            device: crate::platform::device(&meta),
            now: now_secs(),
            pending: Mutex::new(Pending::default()),
            writer: Mutex::new(Instant::now()),
            stopped: AtomicBool::new(false),
            result: OnceLock::new(),
        };
        let top = Arc::new(Node::new(root.to_path_buf(), None));
        match pool() {
            Some(pool) => pool.in_place_scope(|scope| walk.visit(scope, top, Some(meta))),
            None => rayon::in_place_scope(|scope| walk.visit(scope, top, Some(meta))),
        }
        walk.flush(&mut lock(&walk.writer));
        if walk.stopped.into_inner() {
            None
        } else {
            walk.result.into_inner()
        }
    }

    fn write(&self, writes: &[(String, Vec<u8>)], removed: &[String]) {
        let Some(db) = &self.db else { return };
        let result = (|| -> Result<(), redb::Error> {
            let txn = begin_write(db)?;
            {
                let mut table = txn.open_table(TABLE)?;
                for gone in removed {
                    table.remove(gone.as_str())?;
                    // Everything below the vanished folder goes with it.
                    let lower = format!("{gone}{}", std::path::MAIN_SEPARATOR);
                    let upper = format!("{gone}{}", char::from(std::path::MAIN_SEPARATOR as u8 + 1));
                    table.retain_in(lower.as_str()..upper.as_str(), |_, _| false)?;
                }
                for (key, value) in writes {
                    table.insert(key.as_str(), value.as_slice())?;
                }
            }
            txn.commit()?;
            Ok(())
        })();
        if let Err(error) = result {
            log::warn!("size index write failed: {error}");
        }
    }

    /// Forgets everything (the next measures read every folder).
    pub fn clear(&self) {
        let Some(db) = &self.db else { return };
        let result = (|| -> Result<(), redb::Error> {
            let txn = begin_write(db)?;
            txn.delete_table(TABLE)?;
            txn.commit()?;
            Ok(())
        })();
        if let Err(error) = result {
            log::warn!("size index clear failed: {error}");
        }
    }

    /// Number of folders remembered.
    pub fn len(&self) -> u64 {
        let Some(db) = &self.db else { return 0 };
        db.begin_read()
            .ok()
            .and_then(|r| r.open_table(TABLE).ok())
            .and_then(|t| t.len().ok())
            .unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A write that also stores what redb needs to open the file after the process was killed.
/// Without it the next start reads the whole file first: seconds for a big index.
fn begin_write(db: &Database) -> Result<redb::WriteTransaction, redb::Error> {
    let mut txn = db.begin_write()?;
    txn.set_quick_repair(true);
    Ok(txn)
}

/// Threads of their own: the ones shared with the rest of Ferret also sort listings for
/// the window, which must not wait for a slow disk.
fn pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let threads = std::thread::available_parallelism().map_or(2, usize::from).clamp(2, 8);
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|n| format!("ferret-sizes-{n}"))
            .build()
            .map_err(|e| log::warn!("folder sizes use the shared threads: {e}"))
            .ok()
    })
    .as_ref()
}

/// A panic elsewhere leaves nothing half done under these locks.
fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A folder being measured, until everything below it is.
struct Node {
    path: PathBuf,
    parent: Option<Arc<Node>>,
    depth: usize,
    totals: Mutex<Totals>,
    /// The folder's own reading and its sub-folders not finished yet.
    waiting: AtomicUsize,
}

impl Node {
    fn new(path: PathBuf, parent: Option<Arc<Node>>) -> Self {
        Self {
            path,
            depth: parent.as_ref().map_or(0, |p| p.depth + 1),
            parent,
            totals: Mutex::new(Totals::default()),
            waiting: AtomicUsize::new(1),
        }
    }
}

/// Records not written to the database yet.
#[derive(Default)]
struct Pending {
    writes: Vec<(String, Vec<u8>)>,
    removed: Vec<String>,
}

struct Walk<'a> {
    index: &'a SizeIndex,
    table: Option<&'a redb::ReadOnlyTable<&'static str, &'static [u8]>>,
    how: Measure<'a>,
    rules: Rules,
    fingerprint: u64,
    cancelled: &'a (dyn Fn() -> bool + Sync),
    found: Mutex<&'a mut (dyn FnMut(Found<'_>) + Send)>,
    device: Option<u64>,
    now: u64,
    pending: Mutex<Pending>,
    /// Held while writing a batch (they go in order). When the last one was written.
    writer: Mutex<Instant>,
    stopped: AtomicBool,
    result: OnceLock<Totals>,
}

impl Walk<'_> {
    fn stop(&self) -> bool {
        if self.stopped.load(Ordering::Relaxed) {
            return true;
        }
        let stop = (self.cancelled)();
        if stop {
            self.stopped.store(true, Ordering::Relaxed);
        }
        stop
    }

    fn stored(&self, key: &str) -> Option<Record> {
        let value = self.table?.get(key).ok()??;
        Record::decode(value.value())
    }

    /// Lists `dir`: its own files and its sub-folder names, those left out included.
    /// `None` when stopped half way.
    fn read(&self, dir: &Path, mtime: (i64, u32)) -> Option<Record> {
        let mut record = Record {
            mtime,
            scanned: self.now,
            rules: self.fingerprint,
            ..Record::default()
        };
        let Ok(entries) = fs::read_dir(dir) else {
            record.errors += 1;
            return Some(record);
        };
        for (n, entry) in entries.enumerate() {
            if n % CANCEL_EVERY == CANCEL_EVERY - 1 && self.stop() {
                return None;
            }
            let Ok(entry) = entry else {
                record.errors += 1;
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                record.errors += 1;
                continue;
            };
            if kind.is_dir() {
                match entry.file_name().into_string() {
                    Ok(name) => record.subdirs.push(name),
                    // Not valid Unicode: counted as an error rather than guessed.
                    Err(_) => record.errors += 1,
                }
            } else {
                if !self.rules.is_empty() && self.rules.skips(&entry.path(), &entry.file_name().to_string_lossy()) {
                    continue;
                }
                record.files += 1;
                if !kind.is_symlink() {
                    match entry.metadata() {
                        Ok(meta) => record.bytes += meta.len(),
                        Err(_) => record.errors += 1,
                    }
                }
            }
        }
        record.subdirs.sort_unstable();
        Some(record)
    }

    /// The folder's record: the one stored if it still holds, or a new one.
    fn record(&self, dir: &Path, meta: &fs::Metadata) -> Option<Record> {
        let mtime = meta.modified().map(unix_time).unwrap_or((0, 0));
        let key = dir.to_str();
        let old = match key.and_then(|key| self.stored(key)) {
            Some(old) if !self.how.force && old.trusted(mtime, self.now, self.fingerprint) => return Some(old),
            old => old,
        };
        let record = self.read(dir, mtime)?;
        if let Some(key) = key
            && self.index.is_persistent()
        {
            let full = {
                let mut pending = lock(&self.pending);
                for name in old.iter().flat_map(|o| &o.subdirs) {
                    if record.subdirs.binary_search(name).is_err()
                        && let Some(gone) = dir.join(name).to_str()
                    {
                        pending.removed.push(gone.to_owned());
                    }
                }
                pending.writes.push((key.to_owned(), record.encode()));
                pending.writes.len() >= FLUSH_RECORDS
            };
            // One thread writes; the others go on, their records wait for the next batch.
            if let Ok(mut last) = self.writer.try_lock()
                && (full || last.elapsed() >= FLUSH_EVERY)
            {
                self.flush(&mut last);
            }
        }
        Some(record)
    }

    /// Reads one folder and leaves its sub-folders as tasks. `meta` is known for the root.
    fn visit<'s>(&'s self, scope: &rayon::Scope<'s>, node: Arc<Node>, meta: Option<fs::Metadata>) {
        if !self.stop() {
            self.open(scope, &node, meta);
        }
        self.finish(node);
    }

    fn open<'s>(&'s self, scope: &rayon::Scope<'s>, node: &Arc<Node>, meta: Option<fs::Metadata>) {
        let meta = match (meta, &node.parent) {
            (Some(meta), _) => meta,
            (None, parent) => {
                let meta = fs::symlink_metadata(&node.path);
                let Some(parent) = parent else { return };
                let Ok(meta) = meta else {
                    lock(&parent.totals).errors += 1;
                    return;
                };
                // Another file system mounted here is not part of the folder's size.
                let other = self.device.is_some() && crate::platform::device(&meta) != self.device;
                if !meta.is_dir() || other {
                    return;
                }
                lock(&parent.totals).dirs += 1;
                meta
            }
        };
        let Some(record) = self.record(&node.path, &meta) else {
            return;
        };
        lock(&node.totals).add(&Totals {
            bytes: record.bytes,
            files: record.files,
            dirs: 0,
            errors: u64::from(record.errors),
        });
        for name in &record.subdirs {
            let path = node.path.join(name);
            if self.rules.skips(&path, name) {
                continue;
            }
            node.waiting.fetch_add(1, Ordering::Relaxed);
            let child = Arc::new(Node::new(path, Some(node.clone())));
            scope.spawn(move |scope| self.visit(scope, child, None));
        }
    }

    /// One thing less to wait for: the last one adds the folder to its parent, and so on up.
    fn finish(&self, mut node: Arc<Node>) {
        while node.waiting.fetch_sub(1, Ordering::AcqRel) == 1 {
            if self.stopped.load(Ordering::Relaxed) {
                // Some of it was not read: neither reported nor added.
            } else {
                let totals = *lock(&node.totals);
                self.report(&node, totals);
                match &node.parent {
                    Some(parent) => lock(&parent.totals).add(&totals),
                    None => {
                        let _ = self.result.set(totals);
                    }
                }
            }
            let Some(parent) = node.parent.clone() else { return };
            node = parent;
        }
    }

    fn report(&self, node: &Node, totals: Totals) {
        if node.depth <= self.how.report_depth {
            (lock(&self.found))(Found {
                path: &node.path,
                parent: node.parent.as_ref().map(|p| p.path.as_path()),
                depth: node.depth,
                totals,
            });
        }
    }

    fn flush(&self, last: &mut Instant) {
        let batch = std::mem::take(&mut *lock(&self.pending));
        if !batch.writes.is_empty() || !batch.removed.is_empty() {
            self.index.write(&batch.writes, &batch.removed);
        }
        *last = Instant::now();
    }
}

/// Where the index lives: the user's cache folder.
pub fn default_path() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join(crate::settings::APP).join("folder-sizes.redb"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(root: &Path) {
        fs::create_dir_all(root.join("a/deep")).unwrap();
        fs::create_dir_all(root.join("b")).unwrap();
        fs::write(root.join("top.bin"), vec![0u8; 100]).unwrap();
        fs::write(root.join("a/one.bin"), vec![0u8; 1000]).unwrap();
        fs::write(root.join("a/deep/two.bin"), vec![0u8; 10_000]).unwrap();
        fs::write(root.join("b/three.bin"), vec![0u8; 5]).unwrap();
    }

    fn measure(index: &SizeIndex, root: &Path, depth: usize) -> (Totals, Vec<(PathBuf, usize, Totals)>) {
        let mut seen = Vec::new();
        let totals = index
            .measure(
                root,
                Measure {
                    report_depth: depth,
                    ..Measure::default()
                },
                &|| false,
                &mut |f| seen.push((f.path.to_path_buf(), f.depth, f.totals)),
            )
            .unwrap();
        (totals, seen)
    }

    /// Backdates the stored scan time so records count as settled (not racy).
    fn settle(index: &SizeIndex) {
        let db = index.db.as_ref().unwrap();
        let txn = db.begin_write().unwrap();
        {
            let mut table = txn.open_table(TABLE).unwrap();
            let all: Vec<(String, Record)> = table
                .iter()
                .unwrap()
                .map(|r| {
                    let (k, v) = r.unwrap();
                    (k.value().to_owned(), Record::decode(v.value()).unwrap())
                })
                .collect();
            for (key, mut record) in all {
                record.scanned = record.mtime.0 as u64 + 10;
                table.insert(key.as_str(), record.encode().as_slice()).unwrap();
            }
        }
        txn.commit().unwrap();
    }

    #[test]
    fn records_round_trip_and_reject_garbage() {
        let record = Record {
            mtime: (1_700_000_000, 42),
            scanned: 1_700_000_100,
            bytes: 12_345,
            files: 7,
            errors: 1,
            subdirs: vec!["a".into(), "ñandú".into(), String::new()],
            rules: 0,
        };
        assert_eq!(Record::decode(&record.encode()), Some(record.clone()));
        assert_eq!(record.encode()[0], 1, "what earlier versions wrote is still read");
        let filtered = Record {
            rules: 77,
            ..record.clone()
        };
        assert_eq!(Record::decode(&filtered.encode()), Some(filtered));
        let mut bad = record.encode();
        bad.push(0);
        assert_eq!(Record::decode(&bad), None, "trailing bytes");
        assert_eq!(Record::decode(&record.encode()[..20]), None, "truncated");
        assert_eq!(Record::decode(&[]), None);
        let mut other = record.encode();
        other[0] = 9;
        assert_eq!(Record::decode(&other), None, "other format");
        let bad_sub = Record {
            subdirs: vec!["../escape".into()],
            ..record
        };
        assert_eq!(Record::decode(&bad_sub.encode()), None, "path traversal subdir");
    }

    #[test]
    fn trust_needs_same_time_settled_and_recent() {
        let record = Record {
            mtime: (1000, 5),
            scanned: 1010,
            ..Record::default()
        };
        assert!(record.trusted((1000, 5), 1020, 0));
        assert!(!record.trusted((1000, 5), 1020, 9), "read with other rules");
        assert!(!record.trusted((1000, 6), 1020, 0), "folder changed");
        let racy = Record {
            scanned: 1001,
            ..record.clone()
        };
        assert!(!racy.trusted((1000, 5), 1020, 0), "scanned in the same tick");
        assert!(!record.trusted((1000, 5), 1010 + MAX_AGE.as_secs(), 0), "too old");
    }

    #[test]
    fn totals_and_reports_without_a_database() {
        let tmp = tempfile::tempdir().unwrap();
        tree(tmp.path());
        let (totals, seen) = measure(&SizeIndex::in_memory(), tmp.path(), 1);
        assert_eq!(
            totals,
            Totals {
                bytes: 11_105,
                files: 4,
                dirs: 3,
                errors: 0
            }
        );
        // Children are reported before the root, the deeper folder not at all.
        let names: Vec<_> = seen
            .iter()
            .map(|(p, d, _)| (p.strip_prefix(tmp.path()).unwrap().to_path_buf(), *d))
            .collect();
        assert_eq!(names.len(), 3);
        assert_eq!(names.last().unwrap(), &(PathBuf::new(), 0));
        let a = seen.iter().find(|(p, _, _)| p.ends_with("a")).unwrap();
        assert_eq!((a.2.bytes, a.2.files, a.2.dirs), (11_000, 2, 1));
    }

    #[test]
    fn the_index_remembers_and_notices_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("root");
        tree(&root);
        let index = SizeIndex::open(&tmp.path().join("cache/sizes.redb"));
        assert!(index.is_persistent());
        let (first, _) = measure(&index, &root, 0);
        assert_eq!(index.len(), 4, "one record per folder");
        settle(&index);

        // Settled records are used as they are: a file that grew in place is not
        // noticed (its folder's time did not change)...
        fs::write(root.join("a/deep/two.bin"), vec![0u8; 20_000]).unwrap();
        let (cached, _) = measure(&index, &root, 0);
        assert_eq!(cached, first);
        // ...a forced measure reads everything again.
        let forced = index
            .measure(
                &root,
                Measure {
                    force: true,
                    ..Measure::default()
                },
                &|| false,
                &mut |_| {},
            )
            .unwrap();
        assert_eq!(forced.bytes, first.bytes + 10_000);
        settle(&index);

        // Adding an entry changes the folder's time: that folder is read again.
        fs::write(root.join("b/new.bin"), vec![0u8; 50]).unwrap();
        let (after, _) = measure(&index, &root, 0);
        assert_eq!(after.bytes, forced.bytes + 50);
        assert_eq!(after.files, forced.files + 1);

        // A removed folder takes its records (and its sub-folders') with it.
        settle(&index);
        fs::remove_dir_all(root.join("a")).unwrap();
        let (gone, _) = measure(&index, &root, 0);
        assert_eq!(gone.bytes, 100 + 5 + 50);
        assert_eq!(index.len(), 2, "root and b");
    }

    #[test]
    fn a_second_window_works_without_the_database() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("sizes.redb");
        let first = SizeIndex::open(&path);
        let second = SizeIndex::open(&path);
        assert!(first.is_persistent());
        assert!(!second.is_persistent());
        tree(&tmp.path().join("t"));
        assert_eq!(measure(&second, &tmp.path().join("t"), 0).0.bytes, 11_105);
    }

    #[test]
    fn a_damaged_database_is_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("sizes.redb");
        fs::write(&path, b"not a database at all").unwrap();
        let index = SizeIndex::open(&path);
        assert!(index.is_persistent());
        tree(&tmp.path().join("t"));
        assert_eq!(measure(&index, &tmp.path().join("t"), 0).0.files, 4);
    }

    #[test]
    fn cancelling_stops_and_keeps_what_was_read() {
        let tmp = tempfile::tempdir().unwrap();
        tree(&tmp.path().join("t"));
        let index = SizeIndex::open(&tmp.path().join("sizes.redb"));
        let calls = AtomicUsize::new(0);
        let result = index.measure(
            &tmp.path().join("t"),
            Measure::default(),
            &|| calls.fetch_add(1, Ordering::SeqCst) >= 2,
            &mut |_| {},
        );
        assert_eq!(result, None);
        assert!(!index.is_empty(), "folders read before the stop are remembered");
        index.clear();
        assert!(index.is_empty());
    }

    /// The same totals as one thread adding them up, however the tasks fall.
    #[test]
    fn many_folders_add_up_and_come_before_their_parent() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("t");
        let mut bytes = 0;
        for i in 0..12u64 {
            for j in 0..12u64 {
                let dir = root.join(format!("{i}/{j}/deep/er"));
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join("f"), vec![0u8; (i * 12 + j) as usize]).unwrap();
                bytes += i * 12 + j;
            }
        }
        let index = SizeIndex::open(&tmp.path().join("sizes.redb"));
        for _ in 0..3 {
            let (totals, seen) = measure(&index, &root, 9);
            assert_eq!((totals.bytes, totals.files, totals.errors), (bytes, 144, 0));
            assert_eq!(totals.dirs, 12 + 144 * 3);
            assert_eq!(seen.len() as u64, totals.dirs + 1);
            let place: std::collections::HashMap<_, _> = seen.iter().enumerate().map(|(n, s)| (&s.0, n)).collect();
            for (path, n) in &place {
                if let Some(parent) = path.parent().and_then(|p| place.get(&p.to_path_buf())) {
                    assert!(n < parent, "{} after its parent", path.display());
                }
            }
        }
        assert_eq!(index.len(), 12 + 144 * 3 + 1);
    }

    #[test]
    fn what_is_left_out_is_not_counted() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("t");
        tree(&root);
        fs::write(root.join("b/disk.ISO"), vec![0u8; 70_000]).unwrap();
        let index = SizeIndex::open(&tmp.path().join("sizes.redb"));
        let with = |root: &Path, patterns: &[&str]| {
            let rules = crate::usage::Exclusions {
                patterns: patterns.iter().map(|p| (*p).to_owned()).collect(),
                one_filesystem: true,
            }
            .rules();
            let how = Measure {
                report_depth: 9,
                rules: Some(&rules),
                ..Measure::default()
            };
            let mut seen = Vec::new();
            let totals = index.measure(root, how, &|| false, &mut |f| seen.push(f.path.to_path_buf()));
            (totals.unwrap().bytes, seen)
        };
        assert_eq!(with(&root, &[]).0, 81_105);
        settle(&index);
        // Records read with other rules are not used, in either direction.
        assert_eq!(with(&root, &["*.iso"]).0, 11_105);
        settle(&index);
        assert_eq!(with(&root, &[]).0, 81_105);
        settle(&index);
        let (bytes, seen) = with(&root, &["deep"]);
        assert_eq!(bytes, 71_105);
        assert!(!seen.contains(&root.join("a/deep")), "not reported");
        let a = root.join("a");
        let path = a.to_str().unwrap();
        assert_eq!(with(&root, &[path]).0, 70_105);
        assert_eq!(with(&a, &[path]).0, 11_000, "opened, it shows what it holds");
        assert!(index.len() >= 4, "nothing was forgotten");
    }

    // Windows does not let the file be copied while redb has it locked.
    #[cfg(unix)]
    #[test]
    fn an_index_left_open_by_a_killed_process_needs_no_full_repair() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("r");
        tree(&root);
        let path = tmp.path().join("sizes.redb");
        let index = SizeIndex::open(&path);
        index
            .measure(&root, Measure::default(), &|| false, &mut |_| {})
            .unwrap();
        // What a killed process leaves: the file as it is while open.
        let killed = tmp.path().join("killed.redb");
        fs::copy(&path, &killed).unwrap();
        let repaired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = repaired.clone();
        let db = redb::Builder::new()
            .set_repair_callback(move |_| seen.store(true, std::sync::atomic::Ordering::SeqCst))
            .create(&killed)
            .unwrap();
        assert!(
            !repaired.load(std::sync::atomic::Ordering::SeqCst),
            "the whole file was read to open it"
        );
        drop(db);
        assert_eq!(SizeIndex::open(&killed).len(), index.len());
    }
}
