//! Archives: list, extract, compress and test ZIP, TAR (plain, gz, bz2, xz, zst) and 7z.
//! RAR archives are only read.
//!
//! Everything here is pure Rust and blocking: call it from a worker. Extraction is
//! hardened: entry names that leave the target folder (zip-slip), absolute names and
//! links are refused, and a size budget stops decompression bombs.
use crate::i18n::tr;
use crate::trf;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::worker::Cancel;

mod rar;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Zip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
    SevenZ,
    Rar,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::Tar => "TAR",
            Self::TarGz => "TAR.GZ",
            Self::TarBz2 => "TAR.BZ2",
            Self::TarXz => "TAR.XZ",
            Self::TarZst => "TAR.ZST",
            Self::SevenZ => "7Z",
            Self::Rar => "RAR",
        }
    }

    /// File extension written by [`compress`].
    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Tar => "tar",
            Self::TarGz => "tar.gz",
            Self::TarBz2 => "tar.bz2",
            Self::TarXz => "tar.xz",
            Self::TarZst => "tar.zst",
            Self::SevenZ => "7z",
            Self::Rar => "rar",
        }
    }

    /// The formats [`compress`] can write.
    pub const WRITABLE: [Format; 4] = [Self::Zip, Self::TarGz, Self::TarXz, Self::Tar];
}

/// The archive format of `path`, from its name (`.zip`, `.tar.gz`, `.tgz`, `.7z`…), or
/// from its first bytes when the name says nothing.
pub fn detect(path: &Path) -> Option<Format> {
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    let by_name = [
        (".tar.gz", Format::TarGz),
        (".tgz", Format::TarGz),
        (".tar.bz2", Format::TarBz2),
        (".tbz2", Format::TarBz2),
        (".tbz", Format::TarBz2),
        (".tar.xz", Format::TarXz),
        (".txz", Format::TarXz),
        (".tar.zst", Format::TarZst),
        (".tzst", Format::TarZst),
        (".tar", Format::Tar),
        (".zip", Format::Zip),
        (".jar", Format::Zip),
        (".apk", Format::Zip),
        (".epub", Format::Zip),
        (".cbz", Format::Zip),
        (".7z", Format::SevenZ),
        (".rar", Format::Rar),
    ];
    if let Some((_, f)) = by_name.iter().find(|(ext, _)| name.ends_with(ext)) {
        return Some(*f);
    }
    // Office files are ZIPs too, but opening them as folders would surprise people.
    None
}

/// Whether double-clicking `path` should browse it as a folder. Documents that are ZIPs
/// inside (books, packages) open in their own app instead.
pub fn browse_as_folder(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let documents = [".epub", ".jar", ".apk", ".cbz", ".aab", ".xpi", ".vsix"];
    detect(path).is_some() && !documents.iter().any(|e| name.ends_with(e))
}

/// One file or folder inside an archive. `path` uses `/` and has no leading slash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub compressed: Option<u64>,
    pub modified: Option<SystemTime>,
    pub encrypted: bool,
}

impl ArchiveEntry {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("{}", tr("not an archive Ferret can open"))]
    Unsupported,
    #[error("{}", tr("this archive needs a password"))]
    PasswordRequired,
    #[error("{}", tr("wrong password"))]
    WrongPassword,
    #[error("{0}")]
    Corrupt(String),
    #[error("{}", trf!("stopped: {e}", e = _0))]
    Limit(String),
    #[error("{}", tr("cancelled"))]
    Cancelled,
}

impl From<zip::result::ZipError> for ArchiveError {
    fn from(e: zip::result::ZipError) -> Self {
        use zip::result::ZipError;
        match e {
            ZipError::Io(e) => Self::Io(e),
            ZipError::InvalidPassword => Self::WrongPassword,
            ZipError::UnsupportedArchive(m) if m == ZipError::PASSWORD_REQUIRED => Self::PasswordRequired,
            other => Self::Corrupt(other.to_string()),
        }
    }
}

impl From<sevenz_rust2::Error> for ArchiveError {
    fn from(e: sevenz_rust2::Error) -> Self {
        use sevenz_rust2::Error as E;
        match e {
            E::PasswordRequired => Self::PasswordRequired,
            E::MaybeBadPassword(_) => Self::WrongPassword,
            E::Io(e, _) => Self::Io(e),
            other => Self::Corrupt(other.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, ArchiveError>;

/// Limits against decompression bombs.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Most bytes one extraction may write.
    pub max_total: u64,
    /// Most entries one extraction may create.
    pub max_entries: u64,
    /// Highest uncompressed / compressed ratio accepted for a big entry (ZIP, 7z).
    pub max_ratio: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_total: 256 << 30,
            max_entries: 2_000_000,
            max_ratio: 2_000,
        }
    }
}

/// Every entry of the archive, with the folders that are only implied by paths added.
pub fn list(path: &Path, password: Option<&str>) -> Result<Vec<ArchiveEntry>> {
    let format = detect(path).ok_or(ArchiveError::Unsupported)?;
    let mut out = match format {
        Format::Zip => list_zip(path)?,
        Format::SevenZ => list_7z(path, password)?,
        Format::Rar => rar::list(path, password)?,
        _ => list_tar(path, format)?,
    };
    add_implied_dirs(&mut out);
    Ok(out)
}

fn list_zip(path: &Path) -> Result<Vec<ArchiveEntry>> {
    let mut zip = zip::ZipArchive::new(BufReader::new(File::open(path)?))?;
    let mut out = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        // Metadata only: works for encrypted entries without the password.
        let f = zip.by_index_raw(i)?;
        let Some(name) = f.enclosed_name() else { continue };
        let path = to_slash(&name);
        if path.is_empty() {
            continue;
        }
        out.push(ArchiveEntry {
            path,
            is_dir: f.is_dir(),
            size: f.size(),
            compressed: Some(f.compressed_size()),
            modified: f.last_modified().and_then(zip_time),
            encrypted: f.encrypted(),
        });
    }
    Ok(out)
}

fn zip_time(t: zip::DateTime) -> Option<SystemTime> {
    let date = jiff::civil::date(t.year() as i16, t.month() as i8, t.day() as i8);
    let dt = date.at(t.hour() as i8, t.minute() as i8, t.second() as i8, 0);
    let ts = jiff::tz::TimeZone::system().to_timestamp(dt).ok()?;
    SystemTime::try_from(ts).ok()
}

fn list_7z(path: &Path, password: Option<&str>) -> Result<Vec<ArchiveEntry>> {
    let pw = password
        .map(sevenz_rust2::Password::from)
        .unwrap_or_else(sevenz_rust2::Password::empty);
    let archive = sevenz_rust2::Archive::open_with_password(path, &pw)?;
    Ok(archive
        .files
        .iter()
        .filter_map(|e| {
            let path = sanitize(e.name())?;
            Some(ArchiveEntry {
                path: to_slash(&path),
                is_dir: e.is_directory(),
                size: e.size(),
                compressed: Some(e.compressed_size),
                modified: e.has_last_modified_date.then(|| SystemTime::from(e.last_modified_date)),
                encrypted: false,
            })
        })
        .collect())
}

fn tar_reader(path: &Path, format: Format) -> Result<Box<dyn Read>> {
    let file = BufReader::new(File::open(path)?);
    Ok(match format {
        Format::Tar => Box::new(file),
        Format::TarGz => Box::new(flate2::read::MultiGzDecoder::new(file)),
        Format::TarBz2 => Box::new(bzip2::read::MultiBzDecoder::new(file)),
        Format::TarXz => Box::new(lzma_rust2::XzReader::new(file, true)),
        Format::TarZst => {
            Box::new(ruzstd::decoding::StreamingDecoder::new(file).map_err(|e| ArchiveError::Corrupt(e.to_string()))?)
        }
        Format::Zip | Format::SevenZ | Format::Rar => return Err(ArchiveError::Unsupported),
    })
}

fn list_tar(path: &Path, format: Format) -> Result<Vec<ArchiveEntry>> {
    let mut archive = tar::Archive::new(tar_reader(path, format)?);
    let mut out = Vec::new();
    for entry in archive.entries()? {
        let entry = entry?;
        let header = entry.header();
        let raw = entry.path()?.into_owned();
        let Some(clean) = sanitize(&raw.to_string_lossy()) else {
            continue;
        };
        let kind = header.entry_type();
        if !(kind.is_file() || kind.is_dir()) {
            continue;
        }
        out.push(ArchiveEntry {
            path: to_slash(&clean),
            is_dir: kind.is_dir(),
            size: header.size().unwrap_or(0),
            compressed: None,
            modified: header
                .mtime()
                .ok()
                .map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s)),
            encrypted: false,
        });
    }
    Ok(out)
}

fn add_implied_dirs(entries: &mut Vec<ArchiveEntry>) {
    let mut known: std::collections::HashSet<String> =
        entries.iter().filter(|e| e.is_dir).map(|e| e.path.clone()).collect();
    let mut extra = Vec::new();
    for e in entries.iter() {
        let mut p = e.path.as_str();
        while let Some((parent, _)) = p.rsplit_once('/') {
            if known.insert(parent.to_owned()) {
                extra.push(ArchiveEntry {
                    path: parent.to_owned(),
                    is_dir: true,
                    size: 0,
                    compressed: None,
                    modified: None,
                    encrypted: false,
                });
            }
            p = parent;
        }
    }
    entries.extend(extra);
}

/// The immediate children of folder `dir` (`""` is the root). Folders get the total
/// size of what they contain.
pub fn children(entries: &[ArchiveEntry], dir: &str) -> Vec<ArchiveEntry> {
    let prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    let mut out: BTreeMap<String, ArchiveEntry> = BTreeMap::new();
    for e in entries {
        let Some(rest) = e.path.strip_prefix(&prefix) else {
            continue;
        };
        if rest.is_empty() {
            continue;
        }
        let (first, deeper) = match rest.split_once('/') {
            Some((first, _)) => (first, true),
            None => (rest, false),
        };
        if deeper {
            let slot = out.entry(first.to_owned()).or_insert_with(|| ArchiveEntry {
                path: format!("{prefix}{first}"),
                is_dir: true,
                size: 0,
                compressed: None,
                modified: None,
                encrypted: false,
            });
            if !e.is_dir {
                slot.size += e.size;
            }
        } else if e.is_dir {
            let slot = out.entry(first.to_owned()).or_insert_with(|| e.clone());
            slot.modified = slot.modified.or(e.modified);
        } else {
            out.insert(first.to_owned(), e.clone());
        }
    }
    out.into_values().collect()
}

/// A safe relative path for an entry name, or `None` for names that would escape the
/// target folder (`..`, absolute paths, drive letters).
pub fn sanitize(name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    let mut out = PathBuf::new();
    for part in Path::new(&name).components() {
        match part {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let s = out.to_string_lossy();
    // `C:` inside a name on Unix would become a drive on Windows.
    if s.contains(':') && cfg!(windows) {
        return None;
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

fn to_slash(p: &Path) -> String {
    p.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// What [`extract`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtractReport {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    /// Entries refused (unsafe names, links): their names.
    pub skipped: Vec<String>,
}

/// Extracts the archive (or only the entries under the given inner paths) into `dest`.
/// `progress(done_bytes, total_bytes)` is called as data is written.
pub fn extract(
    archive: &Path,
    dest: &Path,
    only: Option<&[String]>,
    password: Option<&str>,
    limits: Limits,
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<ExtractReport> {
    let format = detect(archive).ok_or(ArchiveError::Unsupported)?;
    fs::create_dir_all(dest)?;
    let wanted = |p: &str| match only {
        None => true,
        Some(list) => list.iter().any(|w| p == w || p.starts_with(&format!("{w}/"))),
    };
    let total: u64 = list(archive, password)?
        .iter()
        .filter(|e| !e.is_dir && wanted(&e.path))
        .map(|e| e.size)
        .sum();
    let mut sink = Sink {
        dest,
        limits,
        cancel,
        total,
        report: ExtractReport::default(),
        progress,
    };
    match format {
        Format::Zip => extract_zip(archive, password, &wanted, &mut sink)?,
        Format::SevenZ => extract_7z(archive, password, &wanted, &mut sink)?,
        Format::Rar => rar::extract(archive, password, &wanted, &mut sink)?,
        _ => extract_tar(archive, format, &wanted, &mut sink)?,
    }
    Ok(sink.report)
}

/// Writes entries under `dest`, enforcing the limits.
struct Sink<'a> {
    dest: &'a Path,
    limits: Limits,
    cancel: &'a Cancel,
    total: u64,
    report: ExtractReport,
    progress: &'a mut dyn FnMut(u64, u64),
}

impl Sink<'_> {
    fn target(&mut self, name: &str) -> Option<PathBuf> {
        match sanitize(name) {
            Some(rel) => Some(self.dest.join(rel)),
            None => {
                self.report.skipped.push(name.to_owned());
                None
            }
        }
    }

    fn dir(&mut self, name: &str) -> Result<()> {
        if let Some(path) = self.target(name) {
            fs::create_dir_all(path)?;
            self.report.dirs += 1;
        }
        Ok(())
    }

    fn file(&mut self, name: &str, declared: u64, compressed: Option<u64>, data: &mut dyn Read) -> Result<()> {
        if self.cancel.is_cancelled() {
            return Err(ArchiveError::Cancelled);
        }
        let Some(path) = self.target(name) else { return Ok(()) };
        self.report.files += 1;
        if self.report.files + self.report.dirs > self.limits.max_entries {
            return Err(ArchiveError::Limit(trf!(
                "more than {max_entries} entries",
                max_entries = self.limits.max_entries
            )));
        }
        if let Some(c) = compressed
            && declared > 1 << 20
            && declared / c.max(1) > self.limits.max_ratio
        {
            return Err(ArchiveError::Limit(trf!(
                "{name} expands {max}× (looks like a zip bomb)",
                name = name,
                max = declared / c.max(1)
            )));
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        // Never write through a link planted by an earlier entry.
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            fs::remove_file(&path)?;
        }
        let mut out = BufWriter::new(File::create(&path)?);
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            if self.cancel.is_cancelled() {
                drop(out);
                let _ = fs::remove_file(&path);
                return Err(ArchiveError::Cancelled);
            }
            let n = match data.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    drop(out);
                    let _ = fs::remove_file(&path);
                    return Err(e.into());
                }
            };
            self.report.bytes += n as u64;
            if self.report.bytes > self.limits.max_total {
                drop(out);
                let _ = fs::remove_file(&path);
                return Err(ArchiveError::Limit(trf!(
                    "more than {size} would be written",
                    size = crate::format::size(self.limits.max_total)
                )));
            }
            out.write_all(buf.get(..n).unwrap_or_default())?;
            (self.progress)(self.report.bytes, self.total);
        }
        out.flush()?;
        Ok(())
    }
}

fn extract_zip(
    archive: &Path,
    password: Option<&str>,
    wanted: &dyn Fn(&str) -> bool,
    sink: &mut Sink<'_>,
) -> Result<()> {
    let mut zip = zip::ZipArchive::new(BufReader::new(File::open(archive)?))?;
    for i in 0..zip.len() {
        let (raw_name, is_dir, encrypted, size, compressed, is_link) = {
            let f = zip.by_index_raw(i)?;
            (
                f.name()?.into_owned(),
                f.is_dir(),
                f.encrypted(),
                f.size(),
                f.compressed_size(),
                f.is_symlink(),
            )
        };
        let Some(clean) = sanitize(&raw_name).map(|p| to_slash(&p)) else {
            sink.report.skipped.push(raw_name);
            continue;
        };
        if !wanted(&clean) {
            continue;
        }
        if is_link {
            sink.report.skipped.push(raw_name);
            continue;
        }
        if is_dir {
            sink.dir(&clean)?;
            continue;
        }
        let mut f = match (encrypted, password) {
            (true, Some(pw)) => zip.by_index_decrypt(i, pw.as_bytes())?,
            (true, None) => return Err(ArchiveError::PasswordRequired),
            (false, _) => zip.by_index(i)?,
        };
        sink.file(&clean, size, Some(compressed), &mut f)?;
    }
    Ok(())
}

fn extract_tar(archive: &Path, format: Format, wanted: &dyn Fn(&str) -> bool, sink: &mut Sink<'_>) -> Result<()> {
    let mut tar = tar::Archive::new(tar_reader(archive, format)?);
    for entry in tar.entries()? {
        let mut entry = entry?;
        let raw = entry.path()?.to_string_lossy().into_owned();
        let Some(clean) = sanitize(&raw).map(|p| to_slash(&p)) else {
            sink.report.skipped.push(raw);
            continue;
        };
        if !wanted(&clean) {
            continue;
        }
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            sink.dir(&clean)?;
        } else if kind.is_file() {
            let size = entry.header().size().unwrap_or(0);
            sink.file(&clean, size, None, &mut entry)?;
        } else {
            // Links, devices and fifos are never recreated.
            sink.report.skipped.push(raw);
        }
    }
    Ok(())
}

fn extract_7z(
    archive: &Path,
    password: Option<&str>,
    wanted: &dyn Fn(&str) -> bool,
    sink: &mut Sink<'_>,
) -> Result<()> {
    let pw = password
        .map(sevenz_rust2::Password::from)
        .unwrap_or_else(sevenz_rust2::Password::empty);
    let mut reader = sevenz_rust2::ArchiveReader::open(archive, pw)?;
    let mut failure: Option<ArchiveError> = None;
    reader.for_each_entries(|entry, data| {
        let name = entry.name().to_owned();
        let result = match sanitize(&name).map(|p| to_slash(&p)) {
            None => {
                sink.report.skipped.push(name);
                Ok(())
            }
            Some(clean) if !wanted(&clean) => io::copy(data, &mut io::sink()).map(|_| ()).map_err(Into::into),
            Some(clean) if entry.is_directory() => sink.dir(&clean),
            Some(clean) => sink.file(&clean, entry.size(), Some(entry.compressed_size), data),
        };
        match result {
            Ok(()) => Ok(true),
            Err(e) => {
                failure = Some(e);
                Ok(false)
            }
        }
    })?;
    match failure {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Where "Extract Here" puts an archive's contents: straight into `parent` when the
/// archive holds a single top-level item, else into a new folder named after it, so
/// an archive never spills hundreds of files into the folder (no "tarbomb").
pub fn extract_here_target(archive: &Path, entries: &[ArchiveEntry]) -> PathBuf {
    let parent = archive.parent().unwrap_or(Path::new("."));
    let tops: std::collections::BTreeSet<&str> =
        entries.iter().map(|e| e.path.split('/').next().unwrap_or("")).collect();
    if tops.len() == 1 {
        return parent.to_path_buf();
    }
    let stem = stem_of(archive);
    crate::ops::unique_path(parent, &stem)
}

/// `photos.tar.gz` → `photos`.
pub fn stem_of(archive: &Path) -> String {
    let name = archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".into());
    let lower = name.to_ascii_lowercase();
    for ext in [
        ".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tgz", ".tbz2", ".txz", ".tar", ".zip", ".7z",
    ] {
        if lower.ends_with(ext) {
            return name[..name.len() - ext.len()].to_owned();
        }
    }
    name
}

/// What [`test`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestReport {
    pub ok: u64,
    pub bytes: u64,
    /// `(entry, problem)` for each bad entry.
    pub bad: Vec<(String, String)>,
}

/// Reads every entry to the end (checking CRCs where the format has them).
pub fn test(archive: &Path, password: Option<&str>, cancel: &Cancel) -> Result<TestReport> {
    let format = detect(archive).ok_or(ArchiveError::Unsupported)?;
    let mut report = TestReport::default();
    let check = |name: String, data: &mut dyn Read, report: &mut TestReport| -> Result<()> {
        if cancel.is_cancelled() {
            return Err(ArchiveError::Cancelled);
        }
        match io::copy(data, &mut io::sink()) {
            Ok(n) => {
                report.ok += 1;
                report.bytes += n;
            }
            Err(e) => report.bad.push((name, e.to_string())),
        }
        Ok(())
    };
    match format {
        Format::Zip => {
            let mut zip = zip::ZipArchive::new(BufReader::new(File::open(archive)?))?;
            for i in 0..zip.len() {
                let header = zip
                    .by_index_raw(i)
                    .and_then(|f| Ok((f.name()?.into_owned(), f.is_dir(), f.encrypted())));
                let (name, dir, enc) = match header {
                    Ok(h) => h,
                    Err(e) => {
                        report.bad.push((trf!("entry {x}", x = i + 1), e.to_string()));
                        continue;
                    }
                };
                if dir {
                    continue;
                }
                let opened = match (enc, password) {
                    (true, Some(pw)) => zip.by_index_decrypt(i, pw.as_bytes()),
                    (true, None) => return Err(ArchiveError::PasswordRequired),
                    (false, _) => zip.by_index(i),
                };
                match opened {
                    Ok(mut f) => check(name, &mut f, &mut report)?,
                    Err(zip::result::ZipError::InvalidPassword) => return Err(ArchiveError::WrongPassword),
                    Err(e) => report.bad.push((name, e.to_string())),
                }
            }
        }
        Format::SevenZ => {
            let pw = password
                .map(sevenz_rust2::Password::from)
                .unwrap_or_else(sevenz_rust2::Password::empty);
            let mut reader = sevenz_rust2::ArchiveReader::open(archive, pw)?;
            let mut failure = None;
            reader.for_each_entries(|entry, data| {
                if entry.is_directory() {
                    return Ok(true);
                }
                match check(entry.name().to_owned(), data, &mut report) {
                    Ok(()) => Ok(true),
                    Err(e) => {
                        failure = Some(e);
                        Ok(false)
                    }
                }
            })?;
            if let Some(e) = failure {
                return Err(e);
            }
        }
        Format::Rar => rar::test(archive, password, &mut |name, data| check(name, data, &mut report))?,
        _ => {
            let mut tar = tar::Archive::new(tar_reader(archive, format)?);
            let entries = match tar.entries() {
                Ok(e) => e,
                Err(e) => return Err(ArchiveError::Corrupt(e.to_string())),
            };
            for entry in entries {
                match entry {
                    Ok(mut entry) => {
                        let name = entry
                            .path()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        if entry.header().entry_type().is_file() {
                            check(name, &mut entry, &mut report)?;
                        }
                    }
                    Err(e) => {
                        report.bad.push(("(stream)".into(), e.to_string()));
                        break;
                    }
                }
            }
        }
    }
    Ok(report)
}

/// Options for [`compress`].
#[derive(Clone, Debug)]
pub struct CompressOptions {
    pub format: Format,
    /// 0 (store / fastest) to 9 (smallest).
    pub level: u32,
    /// Glob-like patterns (`*.log`, `node_modules`, `target`) matched against names.
    pub exclude: Vec<String>,
}

impl Default for CompressOptions {
    fn default() -> Self {
        Self {
            format: Format::Zip,
            level: 6,
            exclude: Vec::new(),
        }
    }
}

/// `*.log` / `name` / `pre*` match against one path component.
pub fn excluded(name: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| {
        let p = p.trim();
        if p.is_empty() {
            return false;
        }
        match p.split_once('*') {
            None => name == p,
            Some((pre, post)) => name.len() >= pre.len() + post.len() && name.starts_with(pre) && name.ends_with(post),
        }
    })
}

/// The files to pack: `(path on disk, name in the archive)`, folders recursed,
/// links not followed, excluded names dropped.
fn collect(sources: &[PathBuf], exclude: &[String]) -> io::Result<Vec<(PathBuf, String, bool)>> {
    let mut out = Vec::new();
    fn walk(path: &Path, name: String, exclude: &[String], out: &mut Vec<(PathBuf, String, bool)>) -> io::Result<()> {
        let meta = fs::symlink_metadata(path)?;
        if meta.is_dir() {
            out.push((path.to_path_buf(), name.clone(), true));
            let mut children: Vec<_> = fs::read_dir(path)?.filter_map(|e| e.ok()).collect();
            children.sort_by_key(|e| e.file_name());
            for child in children {
                let child_name = child.file_name().to_string_lossy().into_owned();
                if excluded(&child_name, exclude) {
                    continue;
                }
                walk(&child.path(), format!("{name}/{child_name}"), exclude, out)?;
            }
        } else if meta.is_file() {
            out.push((path.to_path_buf(), name, false));
        }
        Ok(())
    }
    for src in sources {
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if excluded(&name, exclude) {
            continue;
        }
        walk(src, name, exclude, &mut out)?;
    }
    Ok(out)
}

/// Packs `sources` into a new archive at `out`, written to a temporary sibling and
/// renamed into place when complete. Returns the number of files packed.
pub fn compress(
    sources: &[PathBuf],
    out: &Path,
    options: &CompressOptions,
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<u64> {
    let items = collect(sources, &options.exclude)?;
    pack(items, out, options, None, cancel, progress)
}

/// Adds `sources` to the folder `inner` ("" = top) of an archive. What has the same name
/// there is replaced. Zip and tar; the archive changes only when all went well.
pub fn add(
    archive: &Path,
    inner: &str,
    sources: &[PathBuf],
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<u64> {
    let format = detect(archive).ok_or(ArchiveError::Unsupported)?;
    let mut items = collect(sources, &[])?;
    let same = fs::canonicalize(archive).ok();
    // The archive itself, inside one of the folders added.
    items.retain(|(path, _, _)| fs::canonicalize(path).ok() != same);
    let inner = inner.trim_matches('/');
    if !inner.is_empty() {
        for (_, name, _) in &mut items {
            *name = format!("{inner}/{name}");
        }
    }
    let options = CompressOptions {
        format,
        ..Default::default()
    };
    pack(items, archive, &options, Some(archive), cancel, progress)
}

/// Extracts some entries straight into `dest`, without the folders above them. Existing
/// names get a number.
pub fn take(
    archive: &Path,
    entries: &[String],
    dest: &Path,
    password: Option<&str>,
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<ExtractReport> {
    let stage = tempfile::Builder::new().prefix(".ferret-extract").tempdir_in(dest)?;
    let report = extract(
        archive,
        stage.path(),
        Some(entries),
        password,
        Limits::default(),
        cancel,
        progress,
    )?;
    for entry in entries {
        let Some(rel) = sanitize(entry) else { continue };
        let from = stage.path().join(&rel);
        if let Some(name) = rel.file_name()
            && fs::symlink_metadata(&from).is_ok()
        {
            fs::rename(&from, crate::ops::unique_path(dest, &name.to_string_lossy()))?;
        }
    }
    Ok(report)
}

/// Writes `items` to a new archive at `out`, after what `base` has (of the same format).
fn pack(
    items: Vec<(PathBuf, String, bool)>,
    out: &Path,
    options: &CompressOptions,
    base: Option<&Path>,
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<u64> {
    let mut names: std::collections::HashSet<String> = items.iter().map(|(_, n, _)| n.clone()).collect();
    let total: u64 = items
        .iter()
        .filter(|(_, _, dir)| !dir)
        .filter_map(|(p, _, _)| fs::metadata(p).ok())
        .map(|m| m.len())
        .sum();
    let dir = out.parent().unwrap_or(Path::new("."));
    let part = tempfile::Builder::new().prefix(".ferret-pack").tempfile_in(dir)?;
    let file = part.reopen()?;
    let mut done = 0u64;
    let mut files = 0u64;
    let mut copy = |from: &Path, to: &mut dyn Write| -> Result<()> {
        let mut input = File::open(from)?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            if cancel.is_cancelled() {
                return Err(ArchiveError::Cancelled);
            }
            let n = input.read(&mut buf)?;
            if n == 0 {
                return Ok(());
            }
            to.write_all(buf.get(..n).unwrap_or_default())?;
            done += n as u64;
            progress(done, total);
        }
    };
    match options.format {
        Format::Zip => {
            let mut zip = zip::ZipWriter::new(BufWriter::new(file));
            if let Some(base) = base {
                let mut old = zip::ZipArchive::new(BufReader::new(File::open(base)?))?;
                for i in 0..old.len() {
                    if cancel.is_cancelled() {
                        return Err(ArchiveError::Cancelled);
                    }
                    let entry = old.by_index_raw(i)?;
                    let name = entry.name()?.trim_end_matches('/').to_owned();
                    if entry.is_dir() {
                        // Already there: no need to write the folder again.
                        names.remove(&name);
                    }
                    if entry.is_dir() || !names.contains(&name) {
                        zip.raw_copy_file(entry)?;
                    }
                }
            }
            let method = if options.level == 0 {
                zip::CompressionMethod::Stored
            } else {
                zip::CompressionMethod::Deflated
            };
            for (path, name, is_dir) in &items {
                let mut opts = zip::write::SimpleFileOptions::default()
                    .compression_method(method)
                    .large_file(fs::metadata(path).map(|m| m.len() >= 1 << 32).unwrap_or(false));
                if options.level > 0 {
                    opts = opts.compression_level(Some(i64::from(options.level.min(9))));
                }
                #[cfg(unix)]
                if let Ok(m) = fs::metadata(path) {
                    use std::os::unix::fs::PermissionsExt;
                    opts = opts.unix_permissions(m.permissions().mode() & 0o777);
                }
                if *is_dir {
                    if !names.contains(name) {
                        continue;
                    }
                    zip.add_directory(format!("{name}/"), opts)?;
                } else {
                    zip.start_file(name.as_str(), opts)?;
                    copy(path, &mut zip)?;
                    files += 1;
                }
            }
            zip.finish()?.flush()?;
        }
        Format::Tar | Format::TarGz | Format::TarXz => {
            let writer: Box<dyn Write> = match options.format {
                Format::TarGz => Box::new(flate2::write::GzEncoder::new(
                    BufWriter::new(file),
                    flate2::Compression::new(options.level.min(9)),
                )),
                Format::TarXz => Box::new(
                    lzma_rust2::XzWriter::new(
                        BufWriter::new(file),
                        lzma_rust2::XzOptions::with_preset(options.level.min(9)),
                    )
                    .map_err(ArchiveError::Io)?
                    .auto_finish(),
                ),
                _ => Box::new(BufWriter::new(file)),
            };
            let mut tar = tar::Builder::new(writer);
            tar.follow_symlinks(false);
            if let Some(base) = base {
                let mut old = tar::Archive::new(tar_reader(base, options.format)?);
                for entry in old.entries()? {
                    if cancel.is_cancelled() {
                        return Err(ArchiveError::Cancelled);
                    }
                    let mut entry = entry?;
                    let path = entry.path()?.into_owned();
                    let name = to_slash(&path);
                    let name = name.trim_start_matches("./").trim_end_matches('/').to_owned();
                    let is_dir = entry.header().entry_type().is_dir();
                    if is_dir {
                        names.remove(&name);
                    } else if names.contains(&name) {
                        continue;
                    }
                    let mut header = entry.header().clone();
                    if let Some(link) = entry.link_name()? {
                        tar.append_link(&mut header, &path, &link)?;
                    } else {
                        tar.append_data(&mut header, &path, &mut entry)?;
                    }
                }
            }
            for (path, name, is_dir) in &items {
                if *is_dir {
                    if !names.contains(name) {
                        continue;
                    }
                    tar.append_dir(name, path)?;
                } else {
                    let meta = fs::metadata(path)?;
                    let mut header = tar::Header::new_gnu();
                    header.set_metadata(&meta);
                    // Stream big files through `copy` for progress and cancel.
                    let mut counted = CountingReader {
                        inner: File::open(path)?,
                        cancel,
                        done: &mut done,
                        total,
                        progress,
                    };
                    tar.append_data(&mut header, name, &mut counted)?;
                    files += 1;
                }
            }
            let mut inner = tar.into_inner()?;
            inner.flush()?;
            drop(inner);
        }
        _ => return Err(ArchiveError::Unsupported),
    }
    if let Some(meta) = base.and_then(|b| fs::metadata(b).ok()) {
        fs::set_permissions(part.path(), meta.permissions())?;
    }
    part.persist(out).map_err(|e| ArchiveError::Io(e.error))?;
    Ok(files)
}

struct CountingReader<'a> {
    inner: File,
    cancel: &'a Cancel,
    done: &'a mut u64,
    total: u64,
    progress: &'a mut dyn FnMut(u64, u64),
}

impl Read for CountingReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(io::Error::other("cancelled"));
        }
        let n = self.inner.read(buf)?;
        *self.done += n as u64;
        (self.progress)(*self.done, self.total);
        Ok(n)
    }
}

/// Extracts one entry to a private temporary folder (for opening or previewing a file
/// inside an archive) and returns its path. Same entry, same archive state → same path.
pub fn materialize(archive: &Path, inner: &str, password: Option<&str>) -> Result<PathBuf> {
    let stamp = fs::metadata(archive)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let key = blake3::hash(format!("{}|{stamp}", archive.display()).as_bytes()).to_hex();
    let base = std::env::temp_dir().join("ferret-archive").join(&key.as_str()[..16]);
    let rel = sanitize(inner).ok_or_else(|| ArchiveError::Corrupt(tr("unsafe entry name").into()))?;
    let target = base.join(&rel);
    if target.exists() {
        return Ok(target);
    }
    let only = [to_slash(&rel)];
    extract(
        archive,
        &base,
        Some(&only),
        password,
        Limits::default(),
        &Cancel::new(),
        &mut |_, _| {},
    )?;
    if target.exists() {
        Ok(target)
    } else {
        Err(ArchiveError::Corrupt(trf!(
            "{inner} not found in the archive",
            inner = inner
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_to_an_archive_and_takes_out() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |n: &str| tmp.path().join(n);
        fs::create_dir_all(at("docs/sub")).unwrap();
        fs::write(at("docs/one.txt"), "one").unwrap();
        fs::write(at("docs/sub/two.txt"), "two").unwrap();
        fs::write(at("three.txt"), "three").unwrap();
        let go = Cancel::new();
        for format in [Format::Zip, Format::Tar, Format::TarGz, Format::TarXz] {
            let file = at(&format!("a.{}", format.extension()));
            let options = CompressOptions {
                format,
                ..Default::default()
            };
            compress(&[at("docs")], &file, &options, &go, &mut |_, _| {}).unwrap();
            fs::write(at("docs/one.txt"), "changed").unwrap();
            assert_eq!(add(&file, "", &[at("docs")], &go, &mut |_, _| {}).unwrap(), 2);
            add(&file, "docs/sub", &[at("three.txt")], &go, &mut |_, _| {}).unwrap();
            let mut names: Vec<_> = list(&file, None).unwrap().into_iter().map(|e| e.path).collect();
            names.sort();
            let all = [
                "docs",
                "docs/one.txt",
                "docs/sub",
                "docs/sub/three.txt",
                "docs/sub/two.txt",
            ];
            assert_eq!(names, all, "{format:?}");
            assert!(test(&file, None, &go).unwrap().bad.is_empty());

            let out = at(&format!("out-{}", format.extension()));
            fs::create_dir(&out).unwrap();
            for _ in 0..2 {
                take(
                    &file,
                    &["docs/sub".into(), "docs/one.txt".into()],
                    &out,
                    None,
                    &go,
                    &mut |_, _| {},
                )
                .unwrap();
            }
            assert_eq!(fs::read_to_string(out.join("one.txt")).unwrap(), "changed");
            assert_eq!(fs::read_to_string(out.join("sub/three.txt")).unwrap(), "three");
            assert_eq!(fs::read_dir(&out).unwrap().count(), 4, "the second time with a number");
        }
        assert!(add(&at("three.txt"), "", &[], &go, &mut |_, _| {}).is_err());
    }

    #[test]
    fn sanitize_refuses_escapes() {
        assert_eq!(sanitize("a/b.txt"), Some(PathBuf::from("a/b.txt")));
        assert_eq!(sanitize("./a//b"), Some(PathBuf::from("a/b")));
        assert_eq!(sanitize("../evil"), None);
        assert_eq!(sanitize("a/../../evil"), None);
        assert_eq!(sanitize("/etc/passwd"), None);
        assert_eq!(sanitize("..\\..\\win"), None);
        assert_eq!(sanitize(""), None);
    }

    #[test]
    fn detect_by_name() {
        assert_eq!(detect(Path::new("a.TAR.GZ")), Some(Format::TarGz));
        assert_eq!(detect(Path::new("a.tgz")), Some(Format::TarGz));
        assert_eq!(detect(Path::new("a.zip")), Some(Format::Zip));
        assert_eq!(detect(Path::new("a.7z")), Some(Format::SevenZ));
        assert_eq!(detect(Path::new("a.docx")), None);
        assert_eq!(stem_of(Path::new("/x/photos.tar.gz")), "photos");
    }

    #[test]
    fn excludes() {
        let p = vec!["*.log".to_owned(), "node_modules".to_owned(), "tmp*".to_owned()];
        assert!(excluded("a.log", &p));
        assert!(excluded("node_modules", &p));
        assert!(excluded("tmpdir", &p));
        assert!(!excluded("a.txt", &p));
    }
}
