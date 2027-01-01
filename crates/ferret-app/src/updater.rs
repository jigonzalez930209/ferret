//! Update checking, download, SHA-256 verification, and cross-platform installation.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::cmp::Ordering;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering as AtomicOrdering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use ferret_core::worker::Waker;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[path = "updater_github.rs"]
mod github;
#[path = "updater_safety.rs"]
pub mod safety;
pub use github::{DEFAULT_MANIFEST_URL, fetch_manifest_for};

/// One downloadable release asset.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateAsset {
    pub name: String,
    pub url: String,
    /// Lowercase 64-character SHA-256 hex digest.
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

/// The update manifest (`latest.json`) attached to each GitHub release.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub channel: String,
    pub assets: Vec<UpdateAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallOutcome {
    pub restart: bool,
    pub restart_exe: Option<PathBuf>,
    pub message: String,
}

const MAX_UPDATE_BYTES: u64 = 256 * 1024 * 1024;

/// Lock-free progress tracker for an in-flight update download.
#[derive(Debug, Default)]
pub struct DownloadProgress {
    downloaded: AtomicU64,
    total: AtomicU64,
    verifying: AtomicBool,
}

impl DownloadProgress {
    pub fn new(total: u64) -> Self {
        Self {
            downloaded: AtomicU64::new(0),
            total: AtomicU64::new(total),
            verifying: AtomicBool::new(false),
        }
    }

    pub fn set_total(&self, total: u64) {
        self.total.store(total, AtomicOrdering::Relaxed);
    }

    pub fn set_downloaded(&self, downloaded: u64) {
        self.downloaded.store(downloaded, AtomicOrdering::Relaxed);
    }

    pub fn set_verifying(&self, verifying: bool) {
        self.verifying.store(verifying, AtomicOrdering::Relaxed);
    }

    /// Returns `(downloaded_bytes, total_bytes, is_verifying)`.
    pub fn snapshot(&self) -> (u64, u64, bool) {
        (
            self.downloaded.load(AtomicOrdering::Relaxed),
            self.total.load(AtomicOrdering::Relaxed),
            self.verifying.load(AtomicOrdering::Relaxed),
        )
    }
}

/// Active download receiver paired with live progress state.
pub struct DownloadHandle {
    pub rx: Receiver<UpdateEvent>,
    pub progress: Arc<DownloadProgress>,
}

/// UI state for the manual update flow.
pub enum UpdateState {
    Checking(Receiver<UpdateEvent>),
    Available {
        manifest: UpdateManifest,
        manifest_url: String,
        downloading: Option<DownloadHandle>,
    },
    Downloaded {
        path: PathBuf,
        target_version: Option<String>,
        installing: Option<Receiver<UpdateEvent>>,
    },
    Installed {
        restart: bool,
        restart_exe: Option<PathBuf>,
        message: String,
    },
    Info(String),
    Failed(String),
}

/// Launch-time background update: one check, then at most one verified download.
pub enum AutoUpdate {
    Checking(Receiver<UpdateEvent>),
    Downloading {
        target_version: String,
        rx: Receiver<UpdateEvent>,
    },
}

#[derive(Debug)]
pub enum UpdateEvent {
    Available(UpdateManifest),
    UpToDate,
    Downloaded(PathBuf),
    Installed(InstallOutcome),
    Failed(String),
}

pub fn start_check(manifest_url: String, current_version: String, waker: Waker) -> Receiver<UpdateEvent> {
    start_check_signed_by(safety::release_key(), manifest_url, current_version, waker)
}

/// [`start_check`] for releases signed with `key` (`None`: not signed). The application
/// always uses the project's key; tests sign with one of their own.
pub fn start_check_signed_by(
    key: Option<Vec<u8>>,
    manifest_url: String,
    current_version: String,
    waker: Waker,
) -> Receiver<UpdateEvent> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let event = match fetch_manifest_for(&manifest_url, &current_version, key.as_deref()) {
            Ok(manifest) => {
                if update_is_offered(&manifest.version, &current_version) {
                    UpdateEvent::Available(manifest)
                } else {
                    UpdateEvent::UpToDate
                }
            }
            Err(error) => UpdateEvent::Failed(error),
        };
        let _ = sender.send(event);
        waker();
    });
    receiver
}

pub fn start_download(manifest_url: String, asset: UpdateAsset, waker: Waker) -> Receiver<UpdateEvent> {
    start_download_with_progress(manifest_url, asset, waker).rx
}

pub fn start_download_with_progress(manifest_url: String, asset: UpdateAsset, waker: Waker) -> DownloadHandle {
    let (sender, receiver) = mpsc::channel();
    let progress = Arc::new(DownloadProgress::new(asset.size));
    let worker_progress = Arc::clone(&progress);
    thread::spawn(move || {
        let event = match download_asset_with_progress(&manifest_url, &asset, Some(&worker_progress), Some(&waker)) {
            Ok(path) => UpdateEvent::Downloaded(path),
            Err(error) => UpdateEvent::Failed(error),
        };
        let _ = sender.send(event);
        waker();
    });
    DownloadHandle { rx: receiver, progress }
}

pub(crate) fn friendly_http_error(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Timeout(_) => {
            tr("The request timed out. Please check your internet connection and try again.").to_owned()
        }
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Io(_) => {
            tr("Could not connect to the update server. Please check your internet connection and try again.")
                .to_owned()
        }
        ureq::Error::Tls(_) => tr("Secure connection failed while contacting the update server.").to_owned(),
        other => trf!("Network error: {other}", other = other),
    }
}

pub(crate) fn friendly_http_status(code: u16) -> String {
    match code {
        429 => tr("Too many requests to the update server (HTTP 429). Please try again in a few minutes.").to_owned(),
        404 => tr("The update package could not be found on the server (HTTP 404).").to_owned(),
        500..=599 => trf!(
            "The update server is temporarily unavailable (HTTP {code}). Please try again later.",
            code = code
        ),
        _ => trf!("Update server returned HTTP {code}.", code = code),
    }
}

fn sanitized_asset_name(asset: &UpdateAsset) -> &str {
    Path::new(&asset.name)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
        .unwrap_or("ferret-rs-update")
}

/// Destination path where a verified update archive is cached.
pub fn update_cache_path(asset: &UpdateAsset) -> PathBuf {
    ferret_core::settings::cache_dir()
        .unwrap_or_else(|| std::env::temp_dir().join(ferret_core::settings::APP))
        .join("updates")
        .join(sanitized_asset_name(asset))
}

/// Checks whether `path` already holds the asset matching `asset.sha256`.
fn cached_asset_at(path: &Path, expected_sha256: &str) -> Option<PathBuf> {
    if !path.is_file() || !is_valid_sha256_hex(expected_sha256) {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    verify_sha256(&bytes, expected_sha256).then(|| path.to_path_buf())
}

/// Returns the cached archive path if it already exists and matches the asset's SHA-256 checksum.
pub fn cached_asset_path(asset: &UpdateAsset) -> Option<PathBuf> {
    cached_asset_at(&update_cache_path(asset), &asset.sha256)
}

/// Checks whether the directory containing `exe` is writable without elevation.
pub fn install_elevation_warning_for(exe: &Path) -> Option<String> {
    static NEXT_PROBE: AtomicU64 = AtomicU64::new(0);
    let parent = exe.parent()?;
    let seq = NEXT_PROBE.fetch_add(1, AtomicOrdering::Relaxed);
    let probe = parent.join(format!(".ferret-write-test-{}-{seq}", std::process::id()));
    match fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            None
        }
        Err(_) => Some(trf!(
            "Administrator privileges are required to update {path}. Run Ferret as Administrator or use the .msi / setup.exe installer.",
            path = exe.display()
        )),
    }
}

/// Warns before downloading on Windows when the running executable directory requires elevation.
pub fn install_elevation_warning() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        let exe = current_exe_path().ok()?;
        install_elevation_warning_for(&exe)
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

pub fn start_install(path: PathBuf, waker: Waker) -> Receiver<UpdateEvent> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let event = match install_update(&path) {
            Ok(outcome) => UpdateEvent::Installed(outcome),
            Err(error) => UpdateEvent::Failed(error),
        };
        let _ = sender.send(event);
        waker();
    });
    receiver
}

pub fn download_asset(manifest_url: &str, asset: &UpdateAsset) -> Result<PathBuf, String> {
    download_asset_with_progress(manifest_url, asset, None, None)
}

pub fn download_asset_with_progress(
    manifest_url: &str,
    asset: &UpdateAsset,
    progress: Option<&DownloadProgress>,
    waker: Option<&Waker>,
) -> Result<PathBuf, String> {
    if !is_valid_sha256_hex(&asset.sha256) {
        return Err(tr("The release asset has an invalid SHA-256 digest.").to_owned());
    }
    if let Some(existing) = cached_asset_path(asset) {
        if let Some(p) = progress {
            let size = fs::metadata(&existing).map(|m| m.len()).unwrap_or(asset.size);
            p.set_total(size);
            p.set_downloaded(size);
        }
        return Ok(existing);
    }
    let url = absolute_url(manifest_url, &asset.url);
    validate_url(&url)?;
    let agent = ureq::config::Config::builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let response = agent
        .get(&url)
        .header("User-Agent", concat!("Ferret/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|error| friendly_http_error(&error))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(friendly_http_status(status));
    }
    let path = update_cache_path(asset);
    let directory = path
        .parent()
        .ok_or_else(|| tr("Could not determine update download folder.").to_owned())?;
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    static NEXT_PART: AtomicU64 = AtomicU64::new(0);
    let name = sanitized_asset_name(asset);
    let seq = NEXT_PART.fetch_add(1, AtomicOrdering::Relaxed);
    let tmp = directory.join(format!(".{name}.{}.{seq}.part", std::process::id()));
    let body = response.into_body();
    let total = body.content_length().unwrap_or(asset.size);
    if let Some(p) = progress {
        p.set_total(total);
        p.set_downloaded(0);
        p.set_verifying(false);
    }
    let mut reader = body.into_reader();
    let mut file = fs::File::create(&tmp).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let mut last_wake = Instant::now();
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(error) => {
                let _ = fs::remove_file(&tmp);
                let msg = if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) {
                    tr("The download timed out. Please check your internet connection and try again.").to_owned()
                } else {
                    tr("Could not finish downloading the update. Please check your internet connection and try again.")
                        .to_owned()
                };
                return Err(msg);
            }
        };
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > MAX_UPDATE_BYTES {
            let _ = fs::remove_file(&tmp);
            return Err(tr("The update package exceeds the maximum allowed size.").to_owned());
        }
        let chunk = &buf[..n];
        if let Err(error) = file.write_all(chunk) {
            let _ = fs::remove_file(&tmp);
            return Err(error.to_string());
        }
        hasher.update(chunk);
        if let Some(p) = progress {
            p.set_downloaded(downloaded);
        }
        if let Some(w) = waker
            && last_wake.elapsed() >= Duration::from_millis(50)
        {
            w();
            last_wake = Instant::now();
        }
    }
    if let Err(error) = file.flush() {
        let _ = fs::remove_file(&tmp);
        return Err(error.to_string());
    }
    drop(file);
    if let Some(p) = progress {
        p.set_verifying(true);
    }
    if let Some(w) = waker {
        w();
    }
    let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !actual.eq_ignore_ascii_case(asset.sha256.trim()) {
        let _ = fs::remove_file(&tmp);
        return Err(tr("The downloaded file does not match its SHA-256 checksum.").to_owned());
    }
    fs::rename(&tmp, &path).map_err(|error| {
        let _ = fs::remove_file(&tmp);
        error.to_string()
    })?;
    Ok(path)
}

pub fn parse_manifest(text: &str) -> Result<UpdateManifest, String> {
    let manifest: UpdateManifest =
        serde_json::from_str(text).map_err(|error| trf!("Invalid update manifest: {error}", error = error))?;
    if manifest.version.trim().is_empty() {
        return Err(tr("The update manifest has no version.").to_owned());
    }
    Ok(manifest)
}

pub fn update_is_offered(offered: &str, current: &str) -> bool {
    version_is_newer(offered, current) && (!parse_version(current).1.is_empty() || parse_version(offered).1.is_empty())
}

pub fn version_is_newer(offered: &str, current: &str) -> bool {
    let (offered_core, offered_pre) = parse_version(offered);
    let (current_core, current_pre) = parse_version(current);
    for index in 0..offered_core.len().max(current_core.len()) {
        let left = *offered_core.get(index).unwrap_or(&0);
        let right = *current_core.get(index).unwrap_or(&0);
        if left != right {
            return left > right;
        }
    }
    match (offered_pre.is_empty(), current_pre.is_empty()) {
        (false, true) => false,
        (true, false) => true,
        (false, false) => compare_prerelease(&offered_pre, &current_pre) == Ordering::Greater,
        (true, true) => false,
    }
}

pub(crate) fn parse_version(version: &str) -> (Vec<u64>, Vec<&str>) {
    let trimmed = version.trim().trim_start_matches('v');
    let without_build = trimmed.split('+').next().unwrap_or(trimmed);
    let (core, prerelease) = match without_build.split_once('-') {
        Some((core, prerelease)) => (core, Some(prerelease)),
        None => (without_build, None),
    };
    let core = core.split('.').map(|part| part.parse::<u64>().unwrap_or(0)).collect();
    let prerelease = prerelease
        .map(|value| value.split('.').filter(|part| !part.is_empty()).collect())
        .unwrap_or_default();
    (core, prerelease)
}

fn compare_prerelease(left: &[&str], right: &[&str]) -> Ordering {
    for (left, right) in left.iter().zip(right) {
        let order = match (left.parse::<u64>(), right.parse::<u64>()) {
            (Ok(left), Ok(right)) => left.cmp(&right),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => left.cmp(right),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len())
}

pub fn is_valid_sha256_hex(expected: &str) -> bool {
    let s = expected.trim();
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn verify_sha256(bytes: &[u8], expected: &str) -> bool {
    if !is_valid_sha256_hex(expected) {
        return false;
    }
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    actual.eq_ignore_ascii_case(expected.trim())
}

pub fn validate_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.starts_with("https://")
        || trimmed.starts_with("http://127.0.0.1")
        || trimmed.starts_with("http://localhost")
    {
        Ok(())
    } else {
        Err(tr("Update URLs must use HTTPS.").to_owned())
    }
}

fn absolute_url(manifest_url: &str, asset_url: &str) -> String {
    if asset_url.starts_with("http://") || asset_url.starts_with("https://") {
        return asset_url.to_owned();
    }
    let base = manifest_url
        .rsplit_once('/')
        .map(|(base, _)| base)
        .unwrap_or(manifest_url);
    format!("{base}/{}", asset_url.trim_start_matches('/'))
}

pub fn select_asset(manifest: &UpdateManifest) -> Option<&UpdateAsset> {
    select_asset_for_target(manifest, std::env::consts::OS, std::env::consts::ARCH)
}

pub fn select_asset_for_target<'a>(manifest: &'a UpdateManifest, os: &str, arch: &str) -> Option<&'a UpdateAsset> {
    let suffixes: &[&str] = match (os, arch) {
        ("linux", "x86_64") => &[
            "linux-x86_64.tar.gz",
            "linux-x86_64.AppImage",
            "_amd64.deb",
            ".x86_64.rpm",
            "linux-x86_64.flatpak",
        ],
        ("linux", "aarch64") => &[
            "linux-aarch64.tar.gz",
            "linux-aarch64.AppImage",
            "_arm64.deb",
            ".aarch64.rpm",
        ],
        ("windows", "aarch64") => &[
            "windows-aarch64.zip",
            "windows-aarch64.msi",
            "windows-aarch64-setup.exe",
            "windows-aarch64.exe",
        ],
        ("windows", _) => &[
            "windows-x86_64.zip",
            "windows-x86_64.msi",
            "windows-x86_64-setup.exe",
            "windows-x86_64.exe",
        ],
        ("macos", "aarch64") => &["macos-aarch64.zip", "macos-aarch64.dmg", "macos-aarch64.pkg"],
        ("macos", "x86_64") => &["macos-x86_64.zip", "macos-x86_64.dmg", "macos-x86_64.pkg"],
        _ => return None,
    };
    suffixes
        .iter()
        .find_map(|suffix| manifest.assets.iter().find(|asset| asset.name.ends_with(suffix)))
}

/// Whether the downloaded archive can be installed automatically on this OS.
pub fn can_auto_install(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if cfg!(target_os = "linux") {
        name.ends_with(".tar.gz")
    } else if cfg!(target_os = "windows") || cfg!(target_os = "macos") {
        name.ends_with(".zip")
    } else {
        false
    }
}

pub fn install_update(path: &Path) -> Result<InstallOutcome, String> {
    if cfg!(target_os = "macos") {
        let status = Command::new("open")
            .arg(path)
            .status()
            .map_err(|e| trf!("Could not open update archive: {e}", e = e))?;
        if !status.success() {
            return Err(trf!("open exited with {status}", status = status));
        }
        return Ok(InstallOutcome {
            restart: false,
            restart_exe: None,
            message: tr("The update archive was extracted. Move Ferret.app to Applications and reopen it.").to_owned(),
        });
    }

    let exe = current_exe_path().map_err(|e| trf!("Cannot locate running executable: {e}", e = e))?;
    let outcome = install_checked(path, &exe, &safety::probe)?;
    if let Some(dir) = ferret_core::settings::config_dir().filter(|_| outcome.restart) {
        safety::note_installed(&dir);
    }
    Ok(outcome)
}

pub fn install_update_to(path: &Path, exe: &Path) -> Result<InstallOutcome, String> {
    install_checked(path, exe, &|_| Ok(()))
}

/// Tries a new program before it replaces the old one.
type Check<'a> = &'a dyn Fn(&Path) -> Result<(), String>;

fn install_checked(path: &Path, exe: &Path, check: Check<'_>) -> Result<InstallOutcome, String> {
    let parent = path
        .parent()
        .ok_or_else(|| tr("Invalid update file path.").to_owned())?;
    let stage = parent.join(format!("stage-{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage).map_err(|e| trf!("Cannot create staging folder: {e}", e = e))?;

    let result = if cfg!(target_os = "linux") {
        install_linux_tarball(path, &stage, exe, check)
    } else if cfg!(target_os = "windows") {
        install_windows_zip(path, &stage, exe, check)
    } else if cfg!(target_os = "macos") {
        install_macos_zip_to(path, &stage, exe, check)
    } else {
        Err(tr("Automatic installation is not supported on this platform.").to_owned())
    };
    let _ = fs::remove_dir_all(&stage);
    result
}

fn install_linux_tarball(archive: &Path, stage: &Path, exe: &Path, check: Check<'_>) -> Result<InstallOutcome, String> {
    let status = Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(stage)
        .status()
        .map_err(|e| trf!("Could not run tar: {e}", e = e))?;
    if !status.success() {
        return Err(trf!("tar exited with {status}", status = status));
    }
    let new_bin = find_file_named(stage, "ferret-rs")
        .ok_or_else(|| tr("The update archive does not contain bin/ferret-rs.").to_owned())?;
    check(&new_bin)?;
    match replace_running_exe(exe, &new_bin) {
        Ok(()) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(exe, fs::Permissions::from_mode(0o755));
            }
            Ok(InstallOutcome {
                restart: true,
                restart_exe: Some(exe.to_path_buf()),
                message: tr("Update installed. Restart Ferret to use the new version.").to_owned(),
            })
        }
        Err(ReplaceError::PermissionDenied) => install_linux_elevated(exe, &new_bin),
        Err(ReplaceError::Other(msg)) => Err(msg),
    }
}

fn install_linux_elevated(exe: &Path, new_bin: &Path) -> Result<InstallOutcome, String> {
    match Command::new("pkexec")
        .args(["install", "-m", "0755", "--"])
        .arg(new_bin)
        .arg(exe)
        .status()
    {
        Ok(status) if status.success() => Ok(InstallOutcome {
            restart: true,
            restart_exe: Some(exe.to_path_buf()),
            message: tr("Update installed. Restart Ferret to use the new version.").to_owned(),
        }),
        Ok(status) if status.code() == Some(126) => Err(tr("Administrator authentication was cancelled.").to_owned()),
        _ => Err(trf!(
            "Administrator privileges are required to update {path}. Install the .deb/.rpm package or run `sudo install -m 0755` from the extracted archive.",
            path = exe.display()
        )),
    }
}

fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn install_windows_zip(archive: &Path, stage: &Path, exe: &Path, check: Check<'_>) -> Result<InstallOutcome, String> {
    let mut cmd = Command::new("tar");
    cmd.arg("-xf").arg(archive).arg("-C").arg(stage);
    let status = no_window(&mut cmd)
        .status()
        .map_err(|e| trf!("Could not run tar: {e}", e = e))?;
    if !status.success() {
        return Err(trf!("tar exited with {status}", status = status));
    }
    let new_bin = find_file_named(stage, "ferret-rs.exe")
        .ok_or_else(|| tr("The update archive does not contain ferret-rs.exe.").to_owned())?;
    check(&new_bin)?;
    match replace_running_exe(exe, &new_bin) {
        Ok(()) => Ok(InstallOutcome {
            restart: true,
            restart_exe: Some(exe.to_path_buf()),
            message: tr("Update installed. Restart Ferret to use the new version.").to_owned(),
        }),
        Err(ReplaceError::PermissionDenied) => Err(trf!(
            "Administrator privileges are required to update {path}. Run Ferret as Administrator or use the .msi / setup.exe installer.",
            path = exe.display()
        )),
        Err(ReplaceError::Other(msg)) => Err(msg),
    }
}

fn install_macos_zip_to(archive: &Path, stage: &Path, exe: &Path, check: Check<'_>) -> Result<InstallOutcome, String> {
    let status = Command::new("unzip")
        .args(["-q", "-o"])
        .arg(archive)
        .arg("-d")
        .arg(stage)
        .status()
        .map_err(|e| trf!("Could not run unzip: {e}", e = e))?;
    if !status.success() {
        return Err(trf!("unzip exited with {status}", status = status));
    }
    let new_bin = find_file_named(stage, "ferret-rs")
        .ok_or_else(|| tr("The update archive does not contain ferret-rs.").to_owned())?;
    check(&new_bin)?;
    match replace_running_exe(exe, &new_bin) {
        Ok(()) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(exe, fs::Permissions::from_mode(0o755));
            }
            Ok(InstallOutcome {
                restart: true,
                restart_exe: Some(exe.to_path_buf()),
                message: tr("Update installed. Restart Ferret to use the new version.").to_owned(),
            })
        }
        Err(ReplaceError::PermissionDenied) => Err(trf!("Permission denied updating {path}", path = exe.display())),
        Err(ReplaceError::Other(msg)) => Err(msg),
    }
}

enum ReplaceError {
    PermissionDenied,
    Other(String),
}

fn replace_running_exe(exe: &Path, new_bin: &Path) -> Result<(), ReplaceError> {
    let backup = safety::backup_of(exe);
    let _ = fs::remove_file(&backup);
    if let Err(e) = fs::rename(exe, &backup) {
        return Err(if e.kind() == std::io::ErrorKind::PermissionDenied {
            ReplaceError::PermissionDenied
        } else {
            ReplaceError::Other(trf!(
                "Cannot move current executable ({path}): {e}",
                path = exe.display(),
                e = e
            ))
        });
    }
    if let Err(e) = fs::copy(new_bin, exe) {
        let _ = fs::rename(&backup, exe);
        return Err(if e.kind() == std::io::ErrorKind::PermissionDenied {
            ReplaceError::PermissionDenied
        } else {
            ReplaceError::Other(trf!("Cannot write updated executable: {e}", e = e))
        });
    }
    Ok(())
}

fn find_file_named(dir: &Path, name: &str) -> Option<PathBuf> {
    let read = fs::read_dir(dir).ok()?;
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_file() && path.file_name().and_then(|n| n.to_str()) == Some(name) {
            return Some(path);
        }
        if path.is_dir()
            && let Some(found) = find_file_named(&path, name)
        {
            return Some(found);
        }
    }
    None
}

pub fn current_exe_path() -> std::io::Result<PathBuf> {
    ferret_core::platform::this_program()
}

pub fn spawn_restart(target: Option<&Path>) -> Result<(), String> {
    let fallback;
    let exe = match target {
        Some(path) => path,
        None => {
            fallback = current_exe_path().map_err(|e| trf!("Cannot locate executable: {e}", e = e))?;
            &fallback
        }
    };
    Command::new(exe)
        .spawn()
        .map(|_| ())
        .map_err(|e| trf!("Cannot restart Ferret: {e}", e = e))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn version_comparison_and_prerelease_rules() {
        assert!(version_is_newer("0.2.0", "0.1.0"));
        assert!(version_is_newer("v0.2.0", "0.1.0"));
        assert!(version_is_newer("1.0.0", "1.0.0-rc.1"));
        assert!(!version_is_newer("1.0.0-rc.1", "1.0.0"));
        assert!(!version_is_newer("0.1.0", "0.1.0"));
        assert!(update_is_offered("0.2.0", "0.1.0"));
        assert!(!update_is_offered("0.2.0-rc.1", "0.1.0"));
        assert!(update_is_offered("0.2.0-rc.2", "0.2.0-rc.1"));
    }

    #[test]
    fn sha256_and_url_validation() {
        let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify_sha256(b"abc", digest));
        assert!(!verify_sha256(b"abcd", digest));
        assert!(!verify_sha256(b"abc", ""));
        assert!(!verify_sha256(b"abc", "not-hex"));
        assert!(validate_url("https://github.com/jigonzalez930209/ferret").is_ok());
        assert!(validate_url("http://127.0.0.1:8080/latest.json").is_ok());
        assert!(validate_url("http://example.com/latest.json").is_err());
    }

    #[test]
    fn selects_asset_for_all_targets() {
        let manifest = parse_manifest(
            r#"{
                "version": "0.2.0",
                "assets": [
                    {"name": "ferret-rs-0.2.0-linux-x86_64.tar.gz", "url": "https://x/linux.tar.gz", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"},
                    {"name": "ferret-rs-0.2.0-windows-x86_64.zip", "url": "https://x/win.zip", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"},
                    {"name": "ferret-rs-0.2.0-linux-aarch64.tar.gz", "url": "https://x/linux-arm.tar.gz", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"},
                    {"name": "ferret-rs-0.2.0-windows-aarch64.zip", "url": "https://x/win-arm.zip", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"},
                    {"name": "ferret-rs-0.2.0-macos-aarch64.zip", "url": "https://x/mac-arm.zip", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"},
                    {"name": "ferret-rs-0.2.0-macos-x86_64.zip", "url": "https://x/mac-x64.zip", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"}
                ]
            }"#,
        )
        .unwrap();
        assert_eq!(
            select_asset_for_target(&manifest, "linux", "x86_64").unwrap().name,
            "ferret-rs-0.2.0-linux-x86_64.tar.gz"
        );
        assert_eq!(
            select_asset_for_target(&manifest, "windows", "x86_64").unwrap().name,
            "ferret-rs-0.2.0-windows-x86_64.zip"
        );
        // ARM never gets the program of x86-64.
        for (os, name) in [
            ("linux", "ferret-rs-0.2.0-linux-aarch64.tar.gz"),
            ("windows", "ferret-rs-0.2.0-windows-aarch64.zip"),
        ] {
            assert_eq!(select_asset_for_target(&manifest, os, "aarch64").unwrap().name, name);
        }
        assert_eq!(
            select_asset_for_target(&manifest, "macos", "aarch64").unwrap().name,
            "ferret-rs-0.2.0-macos-aarch64.zip"
        );
        assert_eq!(
            select_asset_for_target(&manifest, "macos", "x86_64").unwrap().name,
            "ferret-rs-0.2.0-macos-x86_64.zip"
        );
    }

    #[test]
    fn replace_running_exe_updates_writable_binary() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("ferret-rs");
        let new_bin = dir.path().join("ferret-rs-new");
        fs::write(&exe, b"old-bin").unwrap();
        fs::write(&new_bin, b"new-bin").unwrap();
        assert!(replace_running_exe(&exe, &new_bin).is_ok());
        assert_eq!(fs::read(&exe).unwrap(), b"new-bin");
        assert_eq!(fs::read(exe.with_extension("old")).unwrap(), b"old-bin");
    }

    #[test]
    fn install_update_to_records_restart_exe_target() {
        let dir = tempfile::tempdir().unwrap();
        let exe_name = if cfg!(target_os = "windows") {
            "ferret-rs.exe"
        } else {
            "ferret-rs"
        };
        let exe = dir.path().join(exe_name);
        fs::write(&exe, b"old-bin").unwrap();

        let payload_dir = dir.path().join("payload");
        fs::create_dir_all(&payload_dir).unwrap();
        let packaged = payload_dir.join(exe_name);
        fs::write(&packaged, b"new-bin").unwrap();

        let archive = if cfg!(target_os = "linux") {
            let p = dir.path().join("update.tar.gz");
            let status = Command::new("tar")
                .arg("-czf")
                .arg(&p)
                .arg("-C")
                .arg(&payload_dir)
                .arg(exe_name)
                .status()
                .unwrap();
            assert!(status.success());
            p
        } else if cfg!(target_os = "windows") {
            let p = dir.path().join("update.zip");
            let status = Command::new("tar")
                .arg("-a")
                .arg("-cf")
                .arg(&p)
                .arg("-C")
                .arg(&payload_dir)
                .arg(exe_name)
                .status()
                .unwrap();
            assert!(status.success());
            p
        } else {
            let p = dir.path().join("update.zip");
            let status = Command::new("zip")
                .args(["-q", "-j"])
                .arg(&p)
                .arg(&packaged)
                .status()
                .unwrap();
            assert!(status.success());
            p
        };

        let outcome = install_update_to(&archive, &exe).unwrap();
        assert!(outcome.restart);
        assert_eq!(outcome.restart_exe.as_deref(), Some(exe.as_path()));
        assert_eq!(fs::read(&exe).unwrap(), b"new-bin");
    }

    #[test]
    fn friendly_errors_and_status_messages() {
        assert_eq!(
            friendly_http_error(&ureq::Error::Timeout(ureq::Timeout::Global)),
            "The request timed out. Please check your internet connection and try again."
        );
        assert_eq!(
            friendly_http_error(&ureq::Error::HostNotFound),
            "Could not connect to the update server. Please check your internet connection and try again."
        );
        assert_eq!(
            friendly_http_error(&ureq::Error::ConnectionFailed),
            "Could not connect to the update server. Please check your internet connection and try again."
        );
        assert!(friendly_http_error(&ureq::Error::Tls("bad cert")).contains("Secure connection failed"));
        assert!(friendly_http_status(429).contains("Too many requests"));
        assert!(friendly_http_status(404).contains("HTTP 404"));
        assert!(friendly_http_status(503).contains("temporarily unavailable"));
    }

    #[test]
    fn cached_asset_validates_sha256() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ferret-test.bin");
        fs::write(&file, b"abc").unwrap();
        let good = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let bad = "0000000000000000000000000000000000000000000000000000000000000000";
        assert_eq!(cached_asset_at(&file, good).as_deref(), Some(file.as_path()));
        assert!(cached_asset_at(&file, bad).is_none());
        assert!(cached_asset_at(&dir.path().join("missing.bin"), good).is_none());
    }

    #[test]
    fn streaming_download_reports_progress() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;

        let payload = vec![b'x'; 96 * 1024];
        let mut hasher = Sha256::new();
        hasher.update(&payload);
        let sha256: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = payload.clone();
        let server = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut req = [0u8; 1024];
                let _ = stream.read(&mut req);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        let manifest_url = format!("http://{addr}/latest.json");
        let asset = UpdateAsset {
            name: format!("ferret-progress-test-{}.bin", std::process::id()),
            url: format!("http://{addr}/asset.bin"),
            sha256,
            size: payload.len() as u64,
        };
        let progress = DownloadProgress::new(0);
        let path = download_asset_with_progress(&manifest_url, &asset, Some(&progress), None).unwrap();
        server.join().unwrap();
        assert_eq!(progress.snapshot(), (payload.len() as u64, payload.len() as u64, true));
        assert_eq!(fs::read(&path).unwrap().len(), payload.len());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn elevation_warning_detects_writable_vs_unwritable_dir() {
        let dir = tempfile::tempdir().unwrap();
        let writable_exe = dir.path().join("ferret-rs.exe");
        assert!(install_elevation_warning_for(&writable_exe).is_none());

        let missing_dir_exe = dir.path().join("no-such-folder").join("ferret-rs.exe");
        let warning = install_elevation_warning_for(&missing_dir_exe).unwrap();
        assert!(warning.contains("Administrator privileges are required"));
        assert!(warning.contains("ferret-rs.exe"));
    }
}
