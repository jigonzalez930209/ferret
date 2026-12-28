//! What is inside the files of the folders with instant search, so that looking inside them is
//! quick: which small pieces their text has, and the measures of pictures, music and videos.
//!
//! The text itself is not kept. A file is read again only when its pieces say that it may have
//! what is looked for, or when it has changed.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::UNIX_EPOCH;

use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

use crate::entry::Entry;
use crate::media::Measures;

const TEXT: TableDefinition<&[u8], &[u8]> = TableDefinition::new("text-1");
const MEDIA: TableDefinition<&[u8], &[u8]> = TableDefinition::new("media-1");
/// Written together.
const AT_ONCE: usize = 500;
/// The most that is kept of each file, in bytes. A power of two.
const MOST: usize = 8192;
/// Past this it begins again.
const MAX_FILE: u64 = 512 << 20;

type Rows = Vec<(Vec<u8>, Vec<u8>)>;

#[derive(Default)]
struct Waiting {
    text: Rows,
    media: Rows,
}

pub struct Facts {
    db: Option<Database>,
    waiting: Mutex<Waiting>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Another date or another size: another file.
fn stamp(entry: &Entry) -> [u8; 24] {
    let time = entry.modified.and_then(|m| m.duration_since(UNIX_EPOCH).ok());
    let mut out = [0; 24];
    out[..16].copy_from_slice(&time.map_or(0, |t| t.as_nanos()).to_le_bytes());
    out[16..].copy_from_slice(&entry.size.to_le_bytes());
    out
}

/// The three-byte pieces of a text.
fn pieces(text: &str) -> impl Iterator<Item = u32> + '_ {
    let all = text.as_bytes().windows(3);
    all.map(|w| u32::from(w[0]) << 16 | u32::from(w[1]) << 8 | u32::from(w[2]))
}

/// The places of a piece among `bits`, a power of two.
fn places(piece: u32, bits: usize) -> [usize; 4] {
    let mixed = (u64::from(piece) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mixed = (mixed ^ (mixed >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    [0, 16, 32, 48].map(|shift| (mixed >> shift) as usize & (bits - 1))
}

/// The marks of every piece of `text`, in little room.
fn marks(text: &str) -> Vec<u8> {
    let different: HashSet<u32> = pieces(text).collect();
    // About one mistake in a hundred, which only costs reading a file.
    let bytes = (different.len() * 10 / 8).next_power_of_two().clamp(8, MOST);
    let mut out = vec![0u8; bytes];
    for piece in different {
        for place in places(piece, bytes * 8) {
            out[place / 8] |= 1 << (place % 8);
        }
    }
    out
}

fn may_have(marks: &[u8], text: &str) -> bool {
    let bits = marks.len() * 8;
    bits.is_power_of_two()
        && pieces(text).all(|p| {
            places(p, bits)
                .iter()
                .all(|place| marks[place / 8] & (1 << (place % 8)) != 0)
        })
}

impl Facts {
    /// Those of `file`. Everybody in this program shares them, since only one can open it.
    pub fn open(file: &Path) -> Arc<Self> {
        static OPEN: Mutex<Option<HashMap<PathBuf, Weak<Facts>>>> = Mutex::new(None);
        let mut open = lock(&OPEN);
        let open = open.get_or_insert_default();
        if let Some(facts) = open.get(file).and_then(Weak::upgrade) {
            return facts;
        }
        if std::fs::metadata(file).is_ok_and(|m| m.len() > MAX_FILE) {
            let _ = std::fs::remove_file(file);
        }
        let facts = Arc::new(Self {
            db: Self::database(file),
            waiting: Mutex::default(),
        });
        open.insert(file.to_path_buf(), Arc::downgrade(&facts));
        facts
    }

    fn database(file: &Path) -> Option<Database> {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Nobody else can read what the files of the user are about.
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let mut options = std::fs::OpenOptions::new();
            let _ = options.create(true).append(true).mode(0o600).open(file);
        }
        match Database::create(file) {
            Ok(db) => Some(db),
            Err(redb::DatabaseError::DatabaseAlreadyOpen) => None,
            Err(e) => {
                log::warn!("{} is not valid ({e}): it begins again", file.display());
                let _ = std::fs::remove_file(file);
                Database::create(file).ok()
            }
        }
    }

    /// What was kept of a file that has not changed.
    fn get(&self, table: TableDefinition<&[u8], &[u8]>, entry: &Entry) -> Option<Vec<u8>> {
        let read = self.db.as_ref()?.begin_read().ok()?;
        let table = read.open_table(table).ok()?;
        let kept = table.get(entry.path.as_os_str().as_encoded_bytes()).ok()??;
        let kept = kept.value().strip_prefix(&stamp(entry)[..])?;
        Some(kept.to_vec())
    }

    /// Whether a file may have every one of these texts, in lower case. None when it is not
    /// known.
    pub fn may_contain(&self, entry: &Entry, texts: &[String]) -> Option<bool> {
        let marks = self.get(TEXT, entry)?;
        // Without marks, it is not a text.
        Some(!marks.is_empty() && texts.iter().all(|t| may_have(&marks, t)))
    }

    /// `text` in lower case, or None when the file is not a text.
    pub fn learn_text(&self, entry: &Entry, text: Option<&str>) {
        let kept = text.map(marks).unwrap_or_default();
        self.keep(entry, &kept, |w| &mut w.text);
    }

    /// Its measures, measured now if they are not known.
    pub fn measures(&self, entry: &Entry) -> Measures {
        if let Some(kept) = self.get(MEDIA, entry).and_then(|k| read_measures(&k)) {
            return kept;
        }
        let new = crate::media::measures(&entry.path);
        let mut kept = Vec::with_capacity(16);
        kept.extend(new.seconds.unwrap_or(-1.0).to_le_bytes());
        let (w, h) = new.size.unwrap_or_default();
        kept.extend(w.to_le_bytes());
        kept.extend(h.to_le_bytes());
        // Without the tool it is not that they have none.
        if new.seconds.is_some() || new.size.is_some() || crate::media::has_tool("ffprobe") {
            self.keep(entry, &kept, |w| &mut w.media);
        }
        new
    }

    fn keep(&self, entry: &Entry, what: &[u8], list: fn(&mut Waiting) -> &mut Rows) {
        if self.db.is_none() {
            return;
        }
        let key = entry.path.as_os_str().as_encoded_bytes().to_vec();
        let mut waiting = lock(&self.waiting);
        list(&mut waiting).push((key, [&stamp(entry)[..], what].concat()));
        if waiting.text.len() + waiting.media.len() >= AT_ONCE {
            let ready = std::mem::take(&mut *waiting);
            std::mem::drop(waiting);
            self.write(&ready);
        }
    }

    /// Saves what is left.
    pub fn flush(&self) {
        let ready = std::mem::take(&mut *lock(&self.waiting));
        self.write(&ready);
    }

    fn write(&self, ready: &Waiting) {
        let Some(db) = self
            .db
            .as_ref()
            .filter(|_| !ready.text.is_empty() || !ready.media.is_empty())
        else {
            return;
        };
        let write = || -> Result<(), redb::Error> {
            let write = db.begin_write()?;
            for (table, rows) in [(TEXT, &ready.text), (MEDIA, &ready.media)] {
                let mut table = write.open_table(table)?;
                for (key, value) in rows {
                    table.insert(key.as_slice(), value.as_slice())?;
                }
            }
            write.commit()?;
            Ok(())
        };
        if let Err(e) = write() {
            log::warn!("what is inside the files was not kept: {e}");
        }
    }
}

impl Drop for Facts {
    fn drop(&mut self) {
        self.flush();
    }
}

fn read_measures(kept: &[u8]) -> Option<Measures> {
    let (seconds, size) = kept.split_first_chunk::<8>()?;
    let (w, h) = size.split_first_chunk::<4>()?;
    let seconds = f64::from_le_bytes(*seconds);
    let size = (u32::from_le_bytes(*w), u32::from_le_bytes(h.try_into().ok()?));
    Some(Measures {
        seconds: (seconds >= 0.0).then_some(seconds),
        size: (size != (0, 0)).then_some(size),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn what_a_file_may_have() {
        let text = "the quick brown fox, 1234 ñandú";
        let kept = marks(text);
        for part in ["quick", "fox, 12", "ñandú", "ab", ""] {
            assert!(may_have(&kept, part), "{part}");
        }
        assert!(!may_have(&kept, "kiwi") && !may_have(&kept, "quack"));
        assert!(!may_have(&[], "abc"));
        // Large ones are kept in little, and never hide what they have.
        let long: String = (0..60_000).map(|n| format!("{n} ")).collect();
        let kept = marks(&long);
        assert!(kept.len() <= MOST && may_have(&kept, "59999"));
    }

    #[test]
    fn known_until_the_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let (file, db) = (dir.path().join("a.txt"), dir.path().join("x/facts"));
        std::fs::write(&file, "green kiwi").unwrap();
        let entry = Entry::from_path(&file, false).unwrap();
        let has = |facts: &Facts, entry: &Entry, text: &str| facts.may_contain(entry, &[text.to_owned()]);
        let facts = Facts::open(&db);
        assert_eq!(has(&facts, &entry, "kiwi"), None);
        facts.learn_text(&entry, Some("green kiwi"));
        std::mem::drop(facts);
        let facts = Facts::open(&db);
        assert!(Arc::ptr_eq(&facts, &Facts::open(&db)));
        assert_eq!(has(&facts, &entry, "kiwi"), Some(true));
        assert_eq!(has(&facts, &entry, "banana"), Some(false));
        std::fs::write(&file, "yellow banana").unwrap();
        let changed = Entry::from_path(&file, false).unwrap();
        assert_eq!(has(&facts, &changed, "banana"), None);
        facts.learn_text(&changed, None);
        facts.flush();
        assert_eq!(has(&facts, &changed, "banana"), Some(false));
    }

    #[test]
    fn a_picture_is_measured_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.png");
        image::RgbImage::new(30, 20).save(&file).unwrap();
        let entry = Entry::from_path(&file, false).unwrap();
        let facts = Facts::open(&dir.path().join("facts"));
        assert_eq!(facts.measures(&entry).size, Some((30, 20)));
        facts.flush();
        // It is not looked at again.
        std::fs::remove_file(&file).unwrap();
        assert_eq!(facts.measures(&entry).size, Some((30, 20)));
    }
}
