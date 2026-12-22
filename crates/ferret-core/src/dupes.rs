//! Duplicate files: grouped by size, then by a hash of their first and last 64 KB,
//! then by a full BLAKE3 hash. Names of one hard-linked file count as one copy.
//! Keep rules pick the copy to keep; the others go to the trash or become links to it.
use crate::i18n::tr;
use crate::trf;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use rayon::prelude::*;

use crate::usage::Exclusions;
use crate::worker::Cancel;

const PARTIAL: u64 = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupFile {
    pub path: PathBuf,
    /// Seconds since 1970.
    pub modified: u64,
    /// Other names of this same file (hard links) found in the scan.
    pub links: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub size: u64,
    pub hash: String,
    /// Distinct files with the same content (at least two).
    pub files: Vec<DupFile>,
}

impl Group {
    /// Space freed by keeping one copy.
    pub fn reclaimable(&self) -> u64 {
        self.size * (self.files.len() as u64).saturating_sub(1)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindOptions {
    pub min_size: u64,
    pub hidden: bool,
    pub exclusions: Exclusions,
}

impl Default for FindOptions {
    fn default() -> Self {
        Self {
            min_size: 1,
            hidden: false,
            exclusions: Exclusions::default(),
        }
    }
}

/// Where a search is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Listing,
    /// Comparing (bytes done, bytes to read).
    Hashing(u64, u64),
}

struct Candidate {
    path: PathBuf,
    size: u64,
    modified: u64,
    id: (u64, u64),
}

fn file_id(meta: &fs::Metadata, path: &Path) -> (u64, u64) {
    #[cfg(unix)]
    {
        let _ = path;
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino())
    }
    #[cfg(not(unix))]
    {
        // Without inode numbers every name is its own file.
        let _ = meta;
        let h = blake3::hash(path.as_os_str().as_encoded_bytes());
        let b = h.as_bytes();
        (0, u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }
}

fn list(roots: &[PathBuf], opts: &FindOptions, cancel: &Cancel) -> Vec<Candidate> {
    let out = Mutex::new(Vec::new());
    let patterns: Vec<String> = opts.exclusions.patterns.clone();
    fn walk(dir: &Path, opts: &FindOptions, patterns: &[String], cancel: &Cancel, out: &Mutex<Vec<Candidate>>) {
        if cancel.is_cancelled() {
            return;
        }
        let Ok(read) = fs::read_dir(dir) else { return };
        let mut local = Vec::new();
        let mut subdirs = Vec::new();
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !opts.hidden && name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            if patterns.iter().any(|p| {
                crate::usage::wildcard(p, &name) || ((p.contains('/') || p.contains('\\')) && path.starts_with(p))
            }) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                subdirs.push(path);
            } else if meta.is_file() && meta.len() >= opts.min_size.max(1) {
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                local.push(Candidate {
                    id: file_id(&meta, &path),
                    size: meta.len(),
                    modified,
                    path,
                });
            }
        }
        if let Ok(mut o) = out.lock() {
            o.extend(local);
        }
        subdirs.par_iter().for_each(|d| walk(d, opts, patterns, cancel, out));
    }
    roots.par_iter().for_each(|r| walk(r, opts, &patterns, cancel, &out));
    out.into_inner().unwrap_or_default()
}

fn partial_hash(path: &Path, size: u64) -> Option<[u8; 32]> {
    let mut f = fs::File::open(path).ok()?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; PARTIAL.min(size) as usize];
    f.read_exact(&mut buf).ok()?;
    h.update(&buf);
    if size > PARTIAL * 2 {
        f.seek(SeekFrom::End(-(PARTIAL as i64))).ok()?;
        f.read_exact(&mut buf).ok()?;
        h.update(&buf);
    }
    Some(*h.finalize().as_bytes())
}

fn full_hash(path: &Path, cancel: &Cancel, read: &AtomicU64) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.is_cancelled() {
            return None;
        }
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        read.fetch_add(n as u64, Ordering::Relaxed);
    }
    Some(h.finalize().to_hex().to_string())
}

/// Finds files with the same content under `roots`, biggest waste first. `None`
/// when cancelled.
pub fn find(
    roots: &[PathBuf],
    opts: &FindOptions,
    cancel: &Cancel,
    progress: &(dyn Fn(Stage) + Sync),
) -> Option<Vec<Group>> {
    progress(Stage::Listing);
    let files = list(roots, opts, cancel);
    if cancel.is_cancelled() {
        return None;
    }
    // One entry per real file; its other names are links.
    let mut by_id: HashMap<(u64, u64), (Candidate, Vec<PathBuf>)> = HashMap::new();
    for c in files {
        match by_id.get_mut(&c.id) {
            Some((_, links)) => links.push(c.path),
            None => {
                by_id.insert(c.id, (c, Vec::new()));
            }
        }
    }
    let mut by_size: HashMap<u64, Vec<(Candidate, Vec<PathBuf>)>> = HashMap::new();
    for (c, links) in by_id.into_values() {
        by_size.entry(c.size).or_default().push((c, links));
    }
    let sized: Vec<Vec<(Candidate, Vec<PathBuf>)>> = by_size.into_values().filter(|v| v.len() > 1).collect();
    // First and last 64 KB.
    let partial: Vec<Vec<(Candidate, Vec<PathBuf>)>> = sized
        .into_par_iter()
        .flat_map(|group| {
            let mut m: HashMap<[u8; 32], Vec<(Candidate, Vec<PathBuf>)>> = HashMap::new();
            for item in group {
                if cancel.is_cancelled() {
                    break;
                }
                if let Some(h) = partial_hash(&item.0.path, item.0.size) {
                    m.entry(h).or_default().push(item);
                }
            }
            m.into_values().filter(|v| v.len() > 1).collect::<Vec<_>>()
        })
        .collect();
    if cancel.is_cancelled() {
        return None;
    }
    // Full hash only where it can still differ (files beyond the two partial blocks).
    let total: u64 = partial.iter().flatten().map(|(c, _)| c.size).sum();
    let read = AtomicU64::new(0);
    let reporter = AtomicU64::new(0);
    let mut groups: Vec<Group> = partial
        .into_par_iter()
        .flat_map(|group| {
            let mut m: HashMap<String, Vec<(Candidate, Vec<PathBuf>)>> = HashMap::new();
            for item in group {
                if let Some(h) = full_hash(&item.0.path, cancel, &read) {
                    m.entry(h).or_default().push(item);
                }
                let done = read.load(Ordering::Relaxed);
                if done.saturating_sub(reporter.load(Ordering::Relaxed)) > 32 << 20 {
                    reporter.store(done, Ordering::Relaxed);
                    progress(Stage::Hashing(done, total));
                }
            }
            m.into_iter()
                .filter(|(_, v)| v.len() > 1)
                .map(|(hash, v)| {
                    let size = v.first().map_or(0, |(c, _)| c.size);
                    let mut files: Vec<DupFile> = v
                        .into_iter()
                        .map(|(c, links)| DupFile {
                            path: c.path,
                            modified: c.modified,
                            links,
                        })
                        .collect();
                    files.sort_by(|a, b| a.path.cmp(&b.path));
                    Group { size, hash, files }
                })
                .collect::<Vec<_>>()
        })
        .collect();
    if cancel.is_cancelled() {
        return None;
    }
    groups.sort_by(|a, b| b.reclaimable().cmp(&a.reclaimable()).then_with(|| a.hash.cmp(&b.hash)));
    Some(groups)
}

/// Which copy of a group to keep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeepRule {
    Newest,
    Oldest,
    ShortestPath,
    /// The first copy inside this folder; the newest when none is.
    InFolder(PathBuf),
}

impl KeepRule {
    pub fn label(&self) -> String {
        match self {
            Self::Newest => tr("Keep the newest").into(),
            Self::Oldest => tr("Keep the oldest").into(),
            Self::ShortestPath => tr("Keep the shortest path").into(),
            Self::InFolder(p) => trf!("Keep the one in {path}", path = p.display()),
        }
    }
}

/// Index of the copy to keep. Always exactly one, so a group is never emptied.
pub fn keep_index(group: &Group, rule: &KeepRule) -> usize {
    let files = &group.files;
    let newest = || {
        files
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.modified.cmp(&b.modified).then_with(|| b.path.cmp(&a.path)))
            .map_or(0, |(i, _)| i)
    };
    match rule {
        KeepRule::Newest => newest(),
        KeepRule::Oldest => files
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.modified.cmp(&b.modified).then_with(|| a.path.cmp(&b.path)))
            .map_or(0, |(i, _)| i),
        KeepRule::ShortestPath => files
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let (la, lb) = (a.path.as_os_str().len(), b.path.as_os_str().len());
                la.cmp(&lb).then_with(|| a.path.cmp(&b.path))
            })
            .map_or(0, |(i, _)| i),
        KeepRule::InFolder(dir) => files
            .iter()
            .position(|f| f.path.starts_with(dir))
            .unwrap_or_else(newest),
    }
}

/// How the copies that are not kept go away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolve {
    Trash,
    /// Replaced by a hard link to the kept copy (same drive only).
    HardLink,
    /// Replaced by a copy-on-write clone (Btrfs, XFS, APFS…), separate files that share space.
    Reflink,
}

/// Replaces `dup` with a link or clone of `keep`, atomically: the new name is made
/// next to it and renamed over it, so a failure leaves the duplicate untouched.
pub fn replace(keep: &Path, dup: &Path, how: Resolve) -> Result<(), String> {
    if keep == dup {
        return Err(tr("a file cannot replace itself").into());
    }
    let tmp = dup.with_file_name(format!(
        ".{}.ferret-link",
        dup.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
    ));
    let _ = fs::remove_file(&tmp);
    let made = match how {
        Resolve::HardLink => fs::hard_link(keep, &tmp).map_err(|e| e.to_string()),
        Resolve::Reflink => reflink(keep, &tmp),
        Resolve::Trash => return crate::ops::trash(&[dup.to_path_buf()]).map_err(|e| e.to_string()),
    };
    made?;
    fs::rename(&tmp, dup).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

fn reflink(src: &Path, dest: &Path) -> Result<(), String> {
    if cfg!(target_os = "linux") {
        let ok = std::process::Command::new("cp")
            .arg("--reflink=always")
            .arg(src)
            .arg(dest)
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            return Ok(());
        }
        let _ = fs::remove_file(dest);
        Err(tr("this drive does not support copy-on-write clones (Btrfs or XFS needed)").into())
    } else if cfg!(target_os = "macos") {
        let ok = std::process::Command::new("cp")
            .arg("-c")
            .arg(src)
            .arg(dest)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            Ok(())
        } else {
            Err(tr("cloning is not supported here").into())
        }
    } else {
        Err(tr("clones are not supported on this system").into())
    }
}

/// Perceptual hash (difference hash, 64 bits) of a picture.
pub fn dhash(path: &Path) -> Option<u64> {
    let img = crate::preview::thumbnail(path, 256).ok()?;
    let buf = image::RgbaImage::from_raw(img.width, img.height, img.rgba)?;
    let small = image::imageops::resize(
        &image::DynamicImage::ImageRgba8(buf).to_luma8(),
        9,
        8,
        image::imageops::FilterType::Triangle,
    );
    let mut bits = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            bits <<= 1;
            if small.get_pixel(x, y).0[0] < small.get_pixel(x + 1, y).0[0] {
                bits |= 1;
            }
        }
    }
    Some(bits)
}

/// Pictures that look alike (hashes at most `distance` bits apart), in groups.
pub fn similar_images(paths: &[PathBuf], distance: u32, cancel: &Cancel) -> Option<Vec<Vec<PathBuf>>> {
    let hashes: Vec<(PathBuf, u64)> = paths
        .par_iter()
        .filter(|_| !cancel.is_cancelled())
        .filter_map(|p| Some((p.clone(), dhash(p)?)))
        .collect();
    if cancel.is_cancelled() {
        return None;
    }
    // Union-find over close pairs.
    let n = hashes.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for i in 0..n {
        for j in i + 1..n {
            if (hashes[i].1 ^ hashes[j].1).count_ones() <= distance {
                let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                if a != b {
                    parent[b] = a;
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<PathBuf>> = HashMap::new();
    for (i, (path, _)) in hashes.iter().enumerate() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(path.clone());
    }
    let mut out: Vec<Vec<PathBuf>> = groups.into_values().filter(|g| g.len() > 1).collect();
    for g in &mut out {
        g.sort();
    }
    out.sort();
    Some(out)
}
