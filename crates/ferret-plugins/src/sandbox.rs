//! Confining plugin processes.
//!
//! On Linux with bubblewrap (`bwrap`), a sandboxed plugin sees the whole file system
//! read-only, a private `/tmp` (except the shared `ferret-plugin-frames` folder its
//! previews are written to), its own folder and that of its data writable, and no network. Granted
//! permissions open it up: `write` makes the folders it is run on writable, `network`
//! keeps the network. Without `exec` it cannot start other programs. `prlimit` caps its memory, file sizes and open files. Where
//! neither tool exists the plugin runs as before, without confinement.
//!
//! On Windows (`ferret-confine`) it has no privileges, a cap for its memory and that of what it
//! starts, and ends with Ferret. Without `write` nor `exec` it can only change its data and a
//! temporary folder of its own, and without `exec` it cannot start other programs. The network is not
//! cut there: [`cuts_network`].
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Permission;

/// How one plugin's calls are run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    /// Confine it (when the tools exist).
    pub sandbox: bool,
    /// What the user allowed.
    pub granted: BTreeSet<Permission>,
    /// It may start other programs although `exec` is not in `granted`: it asks for it, and
    /// the user has not answered yet.
    pub exec: bool,
    /// Address-space cap in MB (0 = none).
    pub memory_mb: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            sandbox: false,
            granted: BTreeSet::new(),
            exec: false,
            memory_mb: 4096,
        }
    }
}

/// How many times to start a sandbox again that [`lost_a_mount`], and how long to wait.
pub(crate) const RETRIES: u32 = 10;
pub(crate) const RETRY_AFTER: std::time::Duration = std::time::Duration::from_millis(50);

/// Whether this is bubblewrap saying that it could not put the file system in place. It goes
/// through everything mounted, one by one, and fails if something is unmounted meanwhile, as
/// Docker does with its temporary folders. The plugin has not started then.
pub(crate) fn lost_a_mount(error: &str) -> bool {
    error.trim_start().starts_with("bwrap: Can't bind mount ")
}

/// Whether confinement works here: bubblewrap is installed and allowed to run (some
/// systems forbid the user namespaces it needs). Checked once.
pub fn available() -> bool {
    if cfg!(windows) {
        return true;
    }
    static WORKS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WORKS.get_or_init(|| cfg!(target_os = "linux") && which("bwrap").is_some_and(|bwrap| works(&bwrap)))
}

fn works(bwrap: &Path) -> bool {
    // A moment of bad luck here would leave every plugin unconfined until Ferret is closed.
    for attempt in 0..=RETRIES {
        if attempt > 0 {
            std::thread::sleep(RETRY_AFTER);
        }
        let run = std::process::Command::new(bwrap)
            .args(["--ro-bind", "/", "/", "--unshare-net", "--die-with-parent", "true"])
            .stdin(std::process::Stdio::null())
            .output();
        match run {
            Ok(out) if out.status.success() => return true,
            Ok(out) if lost_a_mount(&String::from_utf8_lossy(&out.stderr)) => {}
            _ => return false,
        }
    }
    false
}

fn which(tool: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(tool)).find(|p| p.is_file())
}

/// The folder the official SDK writes preview frames to: shared with Ferret.
pub fn frames_dir() -> PathBuf {
    temp_dir().join("ferret-plugin-frames")
}

/// The temporary folder of the plugins. On Windows a confined one could not write in that of
/// the user.
#[cfg(windows)]
pub(crate) fn temp_dir() -> PathBuf {
    std::env::temp_dir().join("ferret-plugin-temp")
}
#[cfg(not(windows))]
fn temp_dir() -> PathBuf {
    std::env::temp_dir()
}

/// Whether the sandbox can keep a plugin from the network here.
pub fn cuts_network() -> bool {
    cfg!(target_os = "linux") && available()
}

/// Whether the sandbox can forbid starting other programs here.
pub fn enforces_exec() -> bool {
    #[cfg(target_os = "linux")]
    return available() && crate::seccomp::KNOWN;
    #[cfg(not(target_os = "linux"))]
    cfg!(windows)
}

/// Lets confined plugins write in `folder`, which is slow with many files: once is enough.
#[cfg(windows)]
fn open_up(folder: &Path) {
    static DONE: std::sync::Mutex<BTreeSet<PathBuf>> = std::sync::Mutex::new(BTreeSet::new());
    let mut done = DONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if folder.is_dir() && done.contains(folder) {
        return;
    }
    match std::fs::create_dir_all(folder).and_then(|()| ferret_confine::writable(folder)) {
        Ok(()) => {
            done.insert(folder.to_path_buf());
        }
        Err(e) => log::warn!("plugins cannot write in {}: {e}", folder.display()),
    }
}

impl Policy {
    /// Whether it is kept from starting other programs.
    pub(crate) fn alone(&self) -> bool {
        self.sandbox && !self.exec && !self.granted.contains(&Permission::Exec) && enforces_exec()
    }

    /// What confines it on Windows, with the folders it may change ready.
    #[cfg(windows)]
    pub(crate) fn limits(&self, data: Option<&Path>) -> Option<ferret_confine::Limits> {
        if !self.sandbox {
            return None;
        }
        // What it runs works for the user: with less, Docker does not listen to it.
        let write = [Permission::Write, Permission::Exec]
            .iter()
            .any(|p| self.granted.contains(p));
        if !write {
            for own in [Some(temp_dir()), data.map(Path::to_path_buf)].into_iter().flatten() {
                open_up(&own);
            }
        }
        Some(ferret_confine::Limits {
            memory: self.memory_mb.saturating_mul(1024 * 1024),
            others: !self.alone(),
            write,
        })
    }

    /// The program and arguments to put before the plugin's command (empty = none).
    /// It is asked about `read`, and may change the folders `write` if it is allowed to.
    pub fn wrapper(&self, plugin_dir: &Path, data: Option<&Path>, read: &[PathBuf], write: &[PathBuf]) -> Vec<String> {
        if !self.sandbox || cfg!(windows) {
            return Vec::new();
        }
        let mut out = Vec::new();
        if available()
            && let Some(bwrap) = which("bwrap")
        {
            out.extend(self.bwrap_args(&bwrap, plugin_dir, data, read, write));
        }
        if self.memory_mb > 0
            && let Some(prlimit) = which("prlimit")
        {
            out.push(prlimit.to_string_lossy().into_owned());
            out.push(format!("--as={}", self.memory_mb * 1024 * 1024));
            out.push(format!("--fsize={}", 2u64 << 30));
            out.push("--nofile=512".into());
            out.push("--".into());
        }
        out
    }

    fn bwrap_args(
        &self,
        bwrap: &Path,
        plugin_dir: &Path,
        data: Option<&Path>,
        read: &[PathBuf],
        write: &[PathBuf],
    ) -> Vec<String> {
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let mut a: Vec<String> = vec![
            s(bwrap),
            "--ro-bind".into(),
            "/".into(),
            "/".into(),
            "--dev".into(),
            "/dev".into(),
            "--proc".into(),
            "/proc".into(),
            "--tmpfs".into(),
            s(&std::env::temp_dir()),
            "--die-with-parent".into(),
            "--new-session".into(),
            "--unshare-pid".into(),
            "--unshare-ipc".into(),
        ];
        // The temporary folder is an empty one, except for what the plugin is asked about.
        let temp = std::env::temp_dir();
        for p in read
            .iter()
            .filter(|p| p.starts_with(&temp) && **p != temp && p.exists())
        {
            a.extend(["--ro-bind".into(), s(p), s(p)]);
        }
        let frames = frames_dir();
        if std::fs::create_dir_all(&frames).is_ok() {
            a.extend(["--bind".into(), s(&frames), s(&frames)]);
        }
        for own in [Some(plugin_dir), data].into_iter().flatten() {
            a.extend(["--bind".into(), s(own), s(own)]);
        }
        if !self.granted.contains(&Permission::Network) {
            a.push("--unshare-net".into());
        } else if self.granted.contains(&Permission::Exec)
            && let Some(agent) = std::env::var_os("SSH_AUTH_SOCK").map(PathBuf::from)
            && agent.starts_with(&temp)
            && agent.exists()
        {
            // The SSH agent, when it listens in the temporary folder.
            a.extend(["--ro-bind".into(), s(&agent), s(&agent)]);
        }
        if self.granted.contains(&Permission::Write) {
            let mut dirs: Vec<PathBuf> = write
                .iter()
                .filter(|d| d.is_dir() && d.parent().is_some())
                .cloned()
                .collect();
            dirs.sort();
            dirs.dedup();
            for d in dirs {
                a.extend(["--bind".into(), s(&d), s(&d)]);
            }
        }
        a.extend(["--chdir".into(), s(plugin_dir), "--".into()]);
        a
    }
}
