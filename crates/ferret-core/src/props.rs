//! Properties: metadata, recursive size, permissions and hashes.
use crate::i18n::tr;
use crate::trf;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::worker::{Cancel, Emitter};

/// Static metadata of one path (cheap: one `lstat` + optional `stat`).
#[derive(Clone, Debug)]
pub struct Properties {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub link_target: Option<PathBuf>,
    /// What it is, for people.
    pub kind: String,
    pub mime: String,
    /// The user cannot change it.
    pub read_only: bool,
    pub size: u64,
    /// Permission bits (`0o7777`).
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub created: Option<SystemTime>,
    pub modified: Option<SystemTime>,
    pub accessed: Option<SystemTime>,
}

pub fn mime_of(path: &Path, is_dir: bool) -> String {
    if is_dir {
        return "inode/directory".into();
    }
    mime_guess::from_path(path)
        .first_raw()
        .unwrap_or("application/octet-stream")
        .to_owned()
}

/// Whether the user can only read it, by its permissions.
fn read_only(meta: &fs::Metadata) -> bool {
    let mode = crate::platform::mode(meta);
    // Who the user is: the owner of the home folder.
    let user = dirs::home_dir()
        .and_then(|h| fs::metadata(h).ok())
        .and_then(|m| crate::platform::owner(&m));
    let write = match (crate::platform::owner(meta), user) {
        (Some(_), Some((0, _))) => return false,
        (Some((uid, _)), Some((me, _))) if uid == me => 0o200,
        (Some((_, gid)), Some((_, mine))) if gid == mine => 0o020,
        (Some(_), Some(_)) => 0o002,
        _ => 0o222,
    };
    mode & write == 0
}

/// What a file is, for people: "PNG picture", "Shortcut", "Text".
pub fn kind_of(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let up = ext.to_uppercase();
    match ext.as_str() {
        "" => tr("File").into(),
        "lnk" => tr("Shortcut").into(),
        "url" | "webloc" => tr("Link to a web page").into(),
        "txt" | "log" => tr("Text").into(),
        "ini" | "cfg" | "conf" => tr("Settings file").into(),
        "exe" | "msi" | "appimage" => tr("Program").into(),
        "dll" | "so" | "sys" | "dylib" => tr("Part of a program").into(),
        "ttf" | "otf" | "woff" | "woff2" => trf!("{up} font", up = up),
        "xls" | "xlsx" | "xlsm" | "ods" | "csv" | "tsv" => trf!("{up} spreadsheet", up = up),
        "ppt" | "pptx" | "odp" => trf!("{up} presentation", up = up),
        "pdf" | "doc" | "docx" | "odt" | "rtf" | "epub" => trf!("{up} document", up = up),
        "ts" | "mts" if crate::media::is_typescript(path) => "TypeScript".into(),
        _ if crate::media::is_video(path) => trf!("{up} video", up = up),
        _ if crate::media::is_audio(path) => trf!("{up} sound", up = up),
        _ if crate::preview::is_image(path) || crate::media::is_ffmpeg_image(path) || ext == "svg" => {
            trf!("{up} picture", up = up)
        }
        _ if crate::archive::detect(path).is_some() => trf!("{up} archive", up = up),
        _ => trf!("{up} file", up = up),
    }
}

pub fn properties(path: &Path) -> Result<Properties> {
    let lmeta = fs::symlink_metadata(path).map_err(|e| Error::io(path, e))?;
    let is_symlink = lmeta.file_type().is_symlink();
    let link_target = if is_symlink {
        fs::read_link(path).ok()
    } else {
        crate::shortcut::target(path)
    };
    let meta = if is_symlink {
        fs::metadata(path).unwrap_or(lmeta)
    } else {
        lmeta
    };
    let is_dir = meta.is_dir();
    Ok(Properties {
        path: path.to_path_buf(),
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "/".into()),
        is_dir,
        is_symlink,
        link_target,
        kind: if is_dir { tr("Folder").into() } else { kind_of(path) },
        mime: mime_of(path, is_dir),
        read_only: read_only(&meta),
        size: if is_dir { 0 } else { meta.len() },
        mode: crate::platform::mode(&meta),
        uid: crate::platform::owner(&meta).map_or(0, |o| o.0),
        gid: crate::platform::owner(&meta).map_or(0, |o| o.1),
        created: meta.created().ok(),
        modified: meta.modified().ok(),
        accessed: meta.accessed().ok(),
    })
}

/// Applies permission bits (`chmod`).
pub fn set_mode(path: &Path, mode: u32) -> Result<()> {
    crate::platform::set_mode(path, mode).map_err(|e| Error::io(path, e))
}

/// Progress of a recursive size count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SizeProgress {
    pub bytes: u64,
    pub files: u64,
    pub dirs: u64,
    /// Entries that could not be read.
    pub errors: u64,
    pub done: bool,
}

/// Walks `roots` without following symlinks (hard links counted once per inode),
/// emitting progress at most every 100 ms and a final message with `done = true`.
pub fn walk_size(roots: &[PathBuf], out: &Emitter<SizeProgress>, cancel: &Cancel) {
    let mut p = SizeProgress::default();
    let mut seen = std::collections::HashSet::new();
    let mut stack: Vec<PathBuf> = roots.to_vec();
    let mut last = Instant::now();
    while let Some(path) = stack.pop() {
        if cancel.is_cancelled() {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            p.errors += 1;
            continue;
        };
        if meta.is_dir() {
            p.dirs += 1;
            match fs::read_dir(&path) {
                Ok(read) => stack.extend(read.filter_map(|e| e.ok().map(|e| e.path()))),
                Err(_) => p.errors += 1,
            }
        } else {
            p.files += 1;
            if crate::platform::file_id(&meta).is_none_or(|id| seen.insert(id)) {
                p.bytes += meta.len();
            }
        }
        if last.elapsed() >= Duration::from_millis(100) {
            last = Instant::now();
            if !out.send(p) {
                return;
            }
        }
    }
    // Roots that are directories are not their own content.
    p.dirs = p
        .dirs
        .saturating_sub(roots.iter().filter(|r| r.is_dir()).count() as u64);
    p.done = true;
    out.send(p);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HashAlgo {
    #[default]
    Blake3,
    Sha256,
}

impl HashAlgo {
    pub fn label(self) -> &'static str {
        match self {
            Self::Blake3 => "BLAKE3",
            Self::Sha256 => "SHA-256",
        }
    }
}

enum Hasher {
    Blake3(Box<blake3::Hasher>),
    Sha256(sha2::Sha256),
}

impl Hasher {
    fn new(algo: HashAlgo) -> Self {
        match algo {
            HashAlgo::Blake3 => Self::Blake3(Box::default()),
            HashAlgo::Sha256 => Self::Sha256(<sha2::Sha256 as sha2::Digest>::new()),
        }
    }
    fn update(&mut self, data: &[u8]) {
        match self {
            Self::Blake3(h) => {
                h.update(data);
            }
            Self::Sha256(h) => sha2::Digest::update(h, data),
        }
    }
    fn hex(self) -> String {
        match self {
            Self::Blake3(h) => h.finalize().to_hex().to_string(),
            Self::Sha256(h) => sha2::Digest::finalize(h).iter().map(|b| format!("{b:02x}")).collect(),
        }
    }
}

/// The checksum in a text copied from a page, for the file called `name`: alone, after its
/// algorithm (`sha256:…`), or in a list like `SHA256SUMS`, where the line of the file
/// counts. `None` without one that [`HashAlgo`] can make, or when it is not clear which.
pub fn checksum_in(text: &str, name: &str) -> Option<String> {
    let sums = |line: &str| -> Vec<String> {
        line.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| w.len() == 64 && w.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_ascii_lowercase)
            .collect()
    };
    let only = |mut found: Vec<String>| {
        found.sort_unstable();
        found.dedup();
        if found.len() == 1 { found.pop() } else { None }
    };
    let names_it = |line: &&str| {
        line.split(|c: char| c.is_whitespace() || matches!(c, '*' | '(' | ')' | '/' | '\\'))
            .any(|w| w == name)
            || (name.contains(' ') && line.contains(name))
    };
    only(text.lines().filter(names_it).flat_map(sums).collect()).or_else(|| only(sums(text)))
}

/// Hashes a file; `progress(bytes_read)` is called per 1 MiB block. Checks `cancel`.
pub fn hash_file(path: &Path, algo: HashAlgo, cancel: &Cancel, mut progress: impl FnMut(u64)) -> Result<String> {
    let file = fs::File::open(path).map_err(|e| Error::io(path, e))?;
    if !file.metadata().map_err(|e| Error::io(path, e))?.is_file() {
        return Err(Error::Invalid(tr("only regular files can be hashed").into()));
    }
    let mut file = file;
    let mut hasher = Hasher::new(algo);
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let n = file.read(&mut buf).map_err(|e| Error::io(path, e))?;
        if n == 0 {
            break;
        }
        hasher.update(buf.get(..n).unwrap_or_default());
        total += n as u64;
        progress(total);
    }
    Ok(hasher.hex())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::worker;

    #[test]
    fn finds_the_checksum_in_what_was_copied() {
        let (a, b) = ("a1".repeat(32), "b2".repeat(32));
        let find = |text: &str| checksum_in(text, "ferret.iso");
        assert_eq!(find(&format!("  {}\n", a.to_uppercase())), Some(a.clone()));
        assert_eq!(find(&format!("sha256:{a}")), Some(a.clone()));
        assert_eq!(find(&format!("SHA256 (ferret.iso) = {a}")), Some(a.clone()));
        let list = format!("{b}  ferret.iso.sig\n{a} *ferret.iso\n");
        assert_eq!(find(&list), Some(a.clone()));
        assert_eq!(find(&format!("{a}  one\n{b}  two\n")), None, "which one?");
        assert_eq!(
            checksum_in(&format!("{b}  x\n{a}  my file.txt"), "my file.txt"),
            Some(a)
        );
        assert_eq!(find("d41d8cd98f00b204e9800998ecf8427e"), None, "MD5");
        assert_eq!(find("hello"), None);
    }

    #[test]
    fn hashes_match_known_vectors() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("abc");
        fs::write(&f, "abc").unwrap();
        let c = Cancel::new();
        assert_eq!(
            hash_file(&f, HashAlgo::Sha256, &c, |_| {}).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hash_file(&f, HashAlgo::Blake3, &c, |_| {}).unwrap(),
            blake3::hash(b"abc").to_hex().to_string()
        );
        c.cancel();
        assert!(matches!(
            hash_file(&f, HashAlgo::Sha256, &c, |_| {}),
            Err(Error::Cancelled)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn recursive_size() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/b")).unwrap();
        fs::write(dir.path().join("a/one"), vec![0u8; 100]).unwrap();
        fs::write(dir.path().join("a/b/two"), vec![0u8; 50]).unwrap();
        fs::hard_link(dir.path().join("a/one"), dir.path().join("a/b/hl")).unwrap();
        crate::platform::symlink(Path::new("/"), &dir.path().join("a/root")).unwrap();
        let job = worker::spawn("size", worker::noop_waker(), {
            let root = dir.path().join("a");
            move |out, c| walk_size(&[root], out, c)
        });
        let last = job.rx.iter().find(|p| p.done).unwrap();
        assert_eq!(
            last.bytes,
            150 + fs::symlink_metadata(dir.path().join("a/root")).unwrap().len()
        );
        assert_eq!(last.files, 4);
        assert_eq!(last.dirs, 1);
    }

    #[cfg(unix)]
    #[test]
    fn chmod_and_props() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("x.rs");
        fs::write(&f, "fn main(){}").unwrap();
        set_mode(&f, 0o600).unwrap();
        let p = properties(&f).unwrap();
        assert_eq!(p.mode, 0o600);
        assert_eq!(p.size, 11);
        assert!(p.mime.contains("rust"));
        let l = dir.path().join("link");
        crate::platform::symlink(&f, &l).unwrap();
        let lp = properties(&l).unwrap();
        assert!(lp.is_symlink);
        assert_eq!(lp.link_target.as_deref(), Some(f.as_path()));
    }
}
