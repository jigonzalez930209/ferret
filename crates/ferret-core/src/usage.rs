//! The disk usage report: one parallel walk of a folder that sorts every file into
//! a kind (code, documents, pictures…), keeps the largest files and the ones not
//! opened for months, and remembers each subfolder's size so the next report can
//! say what grew.
use crate::i18n::tr;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::worker::Cancel;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum FileKind {
    Code,
    Documents,
    Pictures,
    Video,
    Audio,
    Archives,
    Binaries,
    Other,
}

impl FileKind {
    pub const ALL: [FileKind; 8] = [
        Self::Code,
        Self::Documents,
        Self::Pictures,
        Self::Video,
        Self::Audio,
        Self::Archives,
        Self::Binaries,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Code => tr("Code"),
            Self::Documents => tr("Documents"),
            Self::Pictures => tr("Pictures"),
            Self::Video => tr("Video"),
            Self::Audio => tr("Audio"),
            Self::Archives => tr("Archives"),
            Self::Binaries => tr("Binaries"),
            Self::Other => tr("Other"),
        }
    }
}

/// The kind of a file, from its extension.
pub fn kind_of(path: &Path) -> FileKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "go" | "c" | "h" | "cpp" | "hpp" | "cc" | "java" | "kt" | "cs"
        | "rb" | "php" | "swift" | "zig" | "lua" | "sh" | "bash" | "zsh" | "fish" | "ps1" | "sql" | "html" | "htm"
        | "css" | "scss" | "vue" | "svelte" | "toml" | "yaml" | "yml" | "json" | "xml" | "ini" | "cfg" | "gradle"
        | "cmake" | "mk" | "dart" | "scala" | "hs" | "ex" | "exs" | "erl" | "r" | "jl" | "m" | "mm" | "pl"
        | "ipynb" | "lock" => FileKind::Code,
        "pdf" | "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "markdown" | "rst" | "tex" | "xls" | "xlsx" | "ods"
        | "csv" | "tsv" | "ppt" | "pptx" | "odp" | "epub" | "mobi" | "pages" | "numbers" | "key" => FileKind::Documents,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "ico" | "svg" | "heic" | "heif" | "avif"
        | "jxl" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "orf" | "rw2" | "psd" | "xcf" | "kra" => {
            FileKind::Pictures
        }
        e if crate::media::VIDEO_EXT.contains(&e) => FileKind::Video,
        e if crate::media::AUDIO_EXT.contains(&e) => FileKind::Audio,
        "zip" | "tar" | "gz" | "tgz" | "xz" | "txz" | "bz2" | "tbz2" | "zst" | "7z" | "rar" | "iso" | "img" | "dmg"
        | "deb" | "rpm" | "apk" | "jar" | "war" | "cab" | "lz" | "lzma" | "appimage" | "flatpak" | "snap" => {
            FileKind::Archives
        }
        "exe" | "dll" | "so" | "dylib" | "a" | "lib" | "o" | "obj" | "bin" | "class" | "pyc" | "wasm" | "rlib"
        | "rmeta" | "pdb" | "msi" | "sys" | "ko" | "node" => FileKind::Binaries,
        _ => FileKind::Other,
    }
}

/// What a scan skips.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exclusions {
    /// `node_modules` (a name anywhere), `*.iso` (a name pattern) or `/mnt/backup`,
    /// `~/VMs` (a path and all below it).
    pub patterns: Vec<String>,
    /// Do not cross into other mounted drives.
    pub one_filesystem: bool,
}

/// `*` and `?` wildcards over a whole name, ASCII case-insensitive.
pub fn wildcard(pattern: &str, name: &str) -> bool {
    fn go(p: &[u8], n: &[u8]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some(b'*'), _) => go(&p[1..], n) || (!n.is_empty() && go(p, &n[1..])),
            (Some(b'?'), Some(_)) => go(&p[1..], &n[1..]),
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => go(&p[1..], &n[1..]),
            _ => false,
        }
    }
    go(pattern.as_bytes(), name.as_bytes())
}

impl Exclusions {
    pub fn rules(&self) -> Rules {
        Rules(self.compiled())
    }

    fn compiled(&self) -> Vec<Rule> {
        self.patterns
            .iter()
            .map(|p| p.trim())
            .filter(|p| !p.is_empty() && !p.starts_with('#'))
            .map(|p| {
                if let Some(rest) = p.strip_prefix("~/")
                    && let Some(home) = dirs::home_dir()
                {
                    Rule::Path(home.join(rest))
                } else if p.contains('/') || p.contains('\\') {
                    Rule::Path(PathBuf::from(p))
                } else {
                    Rule::Name(p.to_owned())
                }
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Rule {
    Name(String),
    Path(PathBuf),
}

/// The patterns of [`Exclusions`], ready to be asked about many paths.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules(Vec<Rule>);

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the entry at `path`, called `name`, is left out.
    pub fn skips(&self, path: &Path, name: &str) -> bool {
        skipped(&self.0, path, name)
    }

    /// The rules for looking inside `root`: a folder that was itself left out by its path
    /// is not empty once somebody opens it.
    pub fn inside(&self, root: &Path) -> Self {
        let keep = |r: &&Rule| !matches!(r, Rule::Path(p) if root.starts_with(p));
        Self(self.0.iter().filter(keep).cloned().collect())
    }

    /// Tells sets of rules apart between runs. 0 only without rules.
    pub fn fingerprint(&self) -> u64 {
        if self.0.is_empty() {
            return 0;
        }
        let mut hasher = blake3::Hasher::new();
        for rule in &self.0 {
            let (kind, text) = match rule {
                Rule::Name(n) => (b'n', n.to_ascii_lowercase()),
                Rule::Path(p) => (b'p', p.to_string_lossy().into_owned()),
            };
            hasher.update(&[kind]);
            hasher.update(&(text.len() as u64).to_le_bytes());
            hasher.update(text.as_bytes());
        }
        let mut first = [0u8; 8];
        first.copy_from_slice(&hasher.finalize().as_bytes()[..8]);
        u64::from_le_bytes(first).max(1)
    }
}

fn skipped(rules: &[Rule], path: &Path, name: &str) -> bool {
    rules.iter().any(|r| match r {
        Rule::Name(p) => wildcard(p, name),
        Rule::Path(p) => path.starts_with(p),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileInfo {
    pub path: PathBuf,
    pub size: u64,
    /// Seconds since 1970.
    pub modified: u64,
    pub accessed: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindTotal {
    pub bytes: u64,
    pub files: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanOptions {
    pub exclusions: Exclusions,
    /// Largest files kept.
    pub top: usize,
    /// "Old" means not opened (or changed) for this long…
    pub old_after: Duration,
    /// …and at least this big.
    pub old_min: u64,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            exclusions: Exclusions::default(),
            top: 20,
            old_after: Duration::from_secs(365 * 24 * 3600),
            old_min: 10 << 20,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub root: PathBuf,
    /// Seconds since 1970.
    pub scanned_at: u64,
    pub bytes: u64,
    pub files: u64,
    pub dirs: u64,
    /// Entries that could not be read.
    pub errors: u64,
    /// Entries left out by the exclusions.
    pub excluded: u64,
    pub kinds: BTreeMap<FileKind, KindTotal>,
    /// Biggest first.
    pub largest: Vec<FileInfo>,
    /// Biggest first: large files not used for a long time.
    pub old: Vec<FileInfo>,
    /// Size of each item directly in the root (for comparing with the next scan).
    pub children: BTreeMap<String, u64>,
}

#[derive(Default)]
struct Partial {
    bytes: u64,
    files: u64,
    dirs: u64,
    errors: u64,
    excluded: u64,
    kinds: BTreeMap<FileKind, KindTotal>,
    largest: Vec<FileInfo>,
    old: Vec<FileInfo>,
}

impl Partial {
    fn merge(mut self, other: Partial, top: usize) -> Partial {
        self.bytes += other.bytes;
        self.files += other.files;
        self.dirs += other.dirs;
        self.errors += other.errors;
        self.excluded += other.excluded;
        for (k, v) in other.kinds {
            let e = self.kinds.entry(k).or_default();
            e.bytes += v.bytes;
            e.files += v.files;
        }
        self.largest.extend(other.largest);
        keep_top(&mut self.largest, top);
        self.old.extend(other.old);
        keep_top(&mut self.old, OLD_KEEP);
        self
    }
}

/// Old files listed at most.
const OLD_KEEP: usize = 200;

fn keep_top(v: &mut Vec<FileInfo>, n: usize) {
    if v.len() > n * 2 {
        v.select_nth_unstable_by(n, |a, b| b.size.cmp(&a.size));
        v.truncate(n);
    }
}

fn secs(t: std::io::Result<SystemTime>) -> u64 {
    t.ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

struct Ctx<'a> {
    opts: &'a ScanOptions,
    rules: Vec<Rule>,
    device: Option<u64>,
    old_before: u64,
    cancel: &'a Cancel,
    seen_files: AtomicU64,
    seen_bytes: AtomicU64,
    progress: &'a (dyn Fn(u64, u64) + Sync),
    /// Files with several hard links, counted once (device, inode).
    #[cfg_attr(not(unix), allow(dead_code))]
    linked: Mutex<HashSet<(u64, u64)>>,
}

impl Ctx<'_> {
    fn walk(&self, dir: &Path) -> Partial {
        let mut part = Partial {
            dirs: 1,
            ..Default::default()
        };
        if self.cancel.is_cancelled() {
            return part;
        }
        let Ok(read) = fs::read_dir(dir) else {
            part.errors += 1;
            return part;
        };
        let mut subdirs = Vec::new();
        for entry in read {
            let Ok(entry) = entry else {
                part.errors += 1;
                continue;
            };
            let path = entry.path();
            let name = entry.file_name();
            if skipped(&self.rules, &path, &name.to_string_lossy()) {
                part.excluded += 1;
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                part.errors += 1;
                continue;
            };
            if meta.is_dir() {
                let other_fs = self.opts.exclusions.one_filesystem && crate::platform::device(&meta) != self.device;
                if other_fs {
                    part.excluded += 1;
                } else {
                    subdirs.push(path);
                }
            } else if meta.is_file() {
                self.file(&mut part, path, &meta);
            }
        }
        let below = subdirs
            .par_iter()
            .map(|d| self.walk(d))
            .reduce(Partial::default, |a, b| a.merge(b, self.opts.top));
        part.merge(below, self.opts.top)
    }

    /// Whether this is a second name of a hard-linked file already counted.
    fn seen_link(&self, meta: &fs::Metadata) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.nlink() > 1 {
                return self
                    .linked
                    .lock()
                    .map(|mut s| !s.insert((meta.dev(), meta.ino())))
                    .unwrap_or(false);
            }
        }
        let _ = meta;
        false
    }

    fn file(&self, part: &mut Partial, path: PathBuf, meta: &fs::Metadata) {
        if self.seen_link(meta) {
            return;
        }
        let size = meta.len();
        part.bytes += size;
        part.files += 1;
        let k = part.kinds.entry(kind_of(&path)).or_default();
        k.bytes += size;
        k.files += 1;
        let info = FileInfo {
            path,
            size,
            modified: secs(meta.modified()),
            accessed: secs(meta.accessed()),
        };
        // Access times are often only updated now and then: count a change as use too.
        let last_use = info.accessed.max(info.modified);
        if size >= self.opts.old_min && last_use > 0 && last_use < self.old_before {
            part.old.push(info.clone());
        }
        part.largest.push(info);
        if part.largest.len() > self.opts.top * 4 {
            keep_top(&mut part.largest, self.opts.top);
        }
        let files = self.seen_files.fetch_add(1, Ordering::Relaxed) + 1;
        let bytes = self.seen_bytes.fetch_add(size, Ordering::Relaxed) + size;
        if files.is_multiple_of(2048) {
            (self.progress)(files, bytes);
        }
    }
}

/// Walks `root` on all cores. `None` when cancelled. `progress(files, bytes)` is
/// called now and then from the walking threads.
pub fn scan(root: &Path, opts: &ScanOptions, cancel: &Cancel, progress: &(dyn Fn(u64, u64) + Sync)) -> Option<Report> {
    let meta = fs::metadata(root).ok()?;
    let now = secs(Ok(SystemTime::now()));
    let ctx = Ctx {
        opts,
        rules: opts.exclusions.compiled(),
        device: crate::platform::device(&meta),
        old_before: now.saturating_sub(opts.old_after.as_secs()),
        cancel,
        seen_files: AtomicU64::new(0),
        seen_bytes: AtomicU64::new(0),
        progress,
        linked: Mutex::new(HashSet::new()),
    };
    // The root's own items one by one, so each child's size is known.
    let mut total = Partial {
        dirs: 1,
        ..Default::default()
    };
    let mut children = BTreeMap::new();
    let mut subdirs = Vec::new();
    for entry in fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if skipped(&ctx.rules, &path, &name) {
            total.excluded += 1;
            continue;
        }
        let Ok(m) = entry.metadata() else {
            total.errors += 1;
            continue;
        };
        if m.is_dir() {
            if opts.exclusions.one_filesystem && crate::platform::device(&m) != ctx.device {
                total.excluded += 1;
            } else {
                subdirs.push((name, path));
            }
        } else if m.is_file() {
            children.insert(name, m.len());
            ctx.file(&mut total, path, &m);
        }
    }
    let parts: Vec<(String, Partial)> = subdirs
        .into_par_iter()
        .map(|(name, path)| (name, ctx.walk(&path)))
        .collect();
    for (name, part) in parts {
        children.insert(name, part.bytes);
        total = total.merge(part, opts.top);
    }
    if cancel.is_cancelled() {
        return None;
    }
    total.largest.sort_by_key(|f| std::cmp::Reverse(f.size));
    total.largest.truncate(opts.top);
    total.old.sort_by_key(|f| std::cmp::Reverse(f.size));
    total.old.truncate(OLD_KEEP);
    Some(Report {
        root: root.to_path_buf(),
        scanned_at: now,
        bytes: total.bytes,
        files: total.files,
        dirs: total.dirs,
        errors: total.errors,
        excluded: total.excluded,
        kinds: total.kinds,
        largest: total.largest,
        old: total.old,
        children,
    })
}

/// How one item changed between two reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub name: String,
    pub before: Option<u64>,
    pub after: Option<u64>,
}

impl Change {
    pub fn delta(&self) -> i64 {
        self.after.unwrap_or(0) as i64 - self.before.unwrap_or(0) as i64
    }
}

/// What grew, shrank, appeared or went away, biggest growth first; unchanged items
/// are left out.
pub fn compare(before: &Report, after: &Report) -> Vec<Change> {
    let mut names: Vec<&String> = before.children.keys().chain(after.children.keys()).collect();
    names.sort();
    names.dedup();
    let mut out: Vec<Change> = names
        .into_iter()
        .map(|n| Change {
            name: n.clone(),
            before: before.children.get(n).copied(),
            after: after.children.get(n).copied(),
        })
        .filter(|c| c.before != c.after)
        .collect();
    out.sort_by_key(|c| std::cmp::Reverse(c.delta()));
    out
}

/// Where the last report of `root` is kept, under `dir`.
pub fn snapshot_path(dir: &Path, root: &Path) -> PathBuf {
    let hash = blake3::hash(root.as_os_str().as_encoded_bytes());
    dir.join(format!("{}.json", &hash.to_hex()[..24]))
}

pub fn save_snapshot(dir: &Path, report: &Report) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let json = serde_json::to_vec(report).map_err(std::io::Error::other)?;
    fs::write(snapshot_path(dir, &report.root), json)
}

pub fn load_snapshot(dir: &Path, root: &Path) -> Option<Report> {
    serde_json::from_slice(&fs::read(snapshot_path(dir, root)).ok()?).ok()
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

/// The report as CSV: totals by kind, then the largest and the old files.
pub fn to_csv(r: &Report) -> String {
    let mut out = String::from("section,name,bytes,files,modified,accessed\n");
    for (k, v) in &r.kinds {
        out.push_str(&format!("kind,{},{},{},,\n", k.label(), v.bytes, v.files));
    }
    for (name, bytes) in &r.children {
        out.push_str(&format!("item,{},{bytes},,,\n", csv_field(name)));
    }
    for (section, list) in [("largest", &r.largest), ("old", &r.old)] {
        for f in list {
            out.push_str(&format!(
                "{section},{},{},1,{},{}\n",
                csv_field(&f.path.to_string_lossy()),
                f.size,
                f.modified,
                f.accessed
            ));
        }
    }
    out
}

pub fn to_json(r: &Report) -> String {
    serde_json::to_string_pretty(r).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_wildcards() {
        assert_eq!(kind_of(Path::new("a/main.RS")), FileKind::Code);
        assert_eq!(kind_of(Path::new("x.mkv")), FileKind::Video);
        assert_eq!(kind_of(Path::new("x.tar.gz")), FileKind::Archives);
        assert_eq!(kind_of(Path::new("README")), FileKind::Other);
        assert!(wildcard("*.iso", "Ubuntu.ISO"));
        assert!(wildcard("node_modules", "node_modules"));
        assert!(wildcard("cache?", "cache1"));
        assert!(!wildcard("*.iso", "iso.txt"));
    }

    #[test]
    fn csv_quotes_fields() {
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
    }
}
