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
//! Without a database (it could not be opened, for instance because another Ferret
//! window holds it) everything still works, reading every folder.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use redb::{Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};

/// Records written this soon after the folder changed are not trusted.
pub const RACY_SECS: u64 = 2;
/// Records older than this are read again.
pub const MAX_AGE: Duration = Duration::from_secs(3 * 24 * 3600);
/// A database file bigger than this is started afresh.
pub const MAX_DB_BYTES: u64 = 512 * 1024 * 1024;

const TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("folders-v1");
const FORMAT: u8 = 1;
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
pub struct Measure {
    /// Report folders down to this depth below the root (0: only the root).
    pub report_depth: usize,
    /// Read every folder again, ignoring the records.
    pub force: bool,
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
}

impl Record {
    fn encode(&self) -> Vec<u8> {
        let names: usize = self.subdirs.iter().map(|s| s.len() + 4).sum();
        let mut out = Vec::with_capacity(45 + names);
        out.push(FORMAT);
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
        if r.take(1)?[0] != FORMAT {
            return None;
        }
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
        })
    }

    fn trusted(&self, mtime: (i64, u32), now: u64) -> bool {
        self.mtime == mtime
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
    /// as each one finishes (children before their parent). Returns `None` when
    /// `cancelled` turned true; the folders read so far stay remembered.
    pub fn measure(
        &self,
        root: &Path,
        how: Measure,
        cancelled: &dyn Fn() -> bool,
        found: &mut dyn FnMut(Found<'_>),
    ) -> Option<Totals> {
        let meta = fs::symlink_metadata(root).ok()?;
        if !meta.is_dir() {
            return None;
        }
        let read = self.db.as_ref().and_then(|db| db.begin_read().ok());
        let table = read.as_ref().and_then(|r| r.open_table(TABLE).ok());
        let mut walk = Walk {
            index: self,
            table: table.as_ref(),
            how,
            cancelled,
            found,
            device: crate::platform::device(&meta),
            now: now_secs(),
            writes: Vec::new(),
            removed: Vec::new(),
            last_flush: Instant::now(),
            stopped: false,
        };
        let totals = walk.visit(root, &meta, None, 0);
        walk.flush();
        if walk.stopped { None } else { totals }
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

struct Walk<'a> {
    index: &'a SizeIndex,
    table: Option<&'a redb::ReadOnlyTable<&'static str, &'static [u8]>>,
    how: Measure,
    cancelled: &'a dyn Fn() -> bool,
    found: &'a mut dyn FnMut(Found<'_>),
    device: Option<u64>,
    now: u64,
    writes: Vec<(String, Vec<u8>)>,
    removed: Vec<String>,
    last_flush: Instant,
    stopped: bool,
}

impl Walk<'_> {
    fn stored(&self, key: &str) -> Option<Record> {
        let value = self.table?.get(key).ok()??;
        Record::decode(value.value())
    }

    /// Lists `dir`: its own files and its sub-folder names.
    fn read(&mut self, dir: &Path, mtime: (i64, u32)) -> Record {
        let mut record = Record {
            mtime,
            scanned: self.now,
            ..Record::default()
        };
        let Ok(entries) = fs::read_dir(dir) else {
            record.errors += 1;
            return record;
        };
        for entry in entries {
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
        record
    }

    fn visit(&mut self, dir: &Path, meta: &fs::Metadata, parent: Option<&Path>, depth: usize) -> Option<Totals> {
        if self.stopped || (self.cancelled)() {
            self.stopped = true;
            return None;
        }
        let mtime = meta.modified().map(unix_time).unwrap_or((0, 0));
        let key = dir.to_str();
        let cached = match key {
            Some(key) if !self.how.force => self.stored(key).filter(|r| r.trusted(mtime, self.now)),
            _ => None,
        };
        let record = match cached {
            Some(record) => record,
            None => {
                let record = self.read(dir, mtime);
                if let Some(key) = key {
                    if let Some(old) = self.stored(key) {
                        for name in old.subdirs.iter().filter(|n| record.subdirs.binary_search(n).is_err()) {
                            if let Some(gone) = dir.join(name).to_str() {
                                self.removed.push(gone.to_owned());
                            }
                        }
                    }
                    self.writes.push((key.to_owned(), record.encode()));
                }
                record
            }
        };
        if self.writes.len() >= FLUSH_RECORDS || self.last_flush.elapsed() >= FLUSH_EVERY {
            self.flush();
        }
        let mut totals = Totals {
            bytes: record.bytes,
            files: record.files,
            dirs: 0,
            errors: u64::from(record.errors),
        };
        for name in &record.subdirs {
            let child = dir.join(name);
            let Ok(child_meta) = fs::symlink_metadata(&child) else {
                totals.errors += 1;
                continue;
            };
            if !child_meta.is_dir() {
                continue;
            }
            // Another file system mounted here: not part of this folder's size.
            if self.device.is_some() && crate::platform::device(&child_meta) != self.device {
                continue;
            }
            totals.dirs += 1;
            let sub = self.visit(&child, &child_meta, Some(dir), depth + 1)?;
            totals.add(&sub);
        }
        if depth <= self.how.report_depth {
            (self.found)(Found {
                path: dir,
                parent,
                depth,
                totals,
            });
        }
        Some(totals)
    }

    fn flush(&mut self) {
        if !self.writes.is_empty() || !self.removed.is_empty() {
            self.index.write(&self.writes, &self.removed);
            self.writes.clear();
            self.removed.clear();
        }
        self.last_flush = Instant::now();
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
                    force: false,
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
        };
        assert_eq!(Record::decode(&record.encode()), Some(record.clone()));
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
        assert!(record.trusted((1000, 5), 1020));
        assert!(!record.trusted((1000, 6), 1020), "folder changed");
        let racy = Record {
            scanned: 1001,
            ..record.clone()
        };
        assert!(!racy.trusted((1000, 5), 1020), "scanned in the same tick");
        assert!(!record.trusted((1000, 5), 1010 + MAX_AGE.as_secs()), "too old");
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
                    report_depth: 0,
                    force: true,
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
        let calls = std::cell::Cell::new(0);
        let result = index.measure(
            &tmp.path().join("t"),
            Measure::default(),
            &|| {
                calls.set(calls.get() + 1);
                calls.get() > 2
            },
            &mut |_| {},
        );
        assert_eq!(result, None);
        assert!(!index.is_empty(), "folders read before the stop are remembered");
        index.clear();
        assert!(index.is_empty());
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
