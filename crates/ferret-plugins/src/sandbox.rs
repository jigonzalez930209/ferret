//! Confining plugin processes.
//!
//! On Linux with bubblewrap (`bwrap`), a sandboxed plugin sees the whole file system
//! read-only, a private `/tmp` (except the shared `ferret-plugin-frames` folder its
//! previews are written to), its own folder writable, and no network. Granted
//! permissions open it up: `write` makes the folders it is run on writable, `network`
//! keeps the network. `prlimit` caps its memory, file sizes and open files. Where
//! neither tool exists the plugin runs as before, without confinement.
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
    /// Address-space cap in MB (0 = none).
    pub memory_mb: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            sandbox: false,
            granted: BTreeSet::new(),
            memory_mb: 4096,
        }
    }
}

/// Whether confinement works here: bubblewrap is installed and allowed to run (some
/// systems forbid the user namespaces it needs). Checked once.
pub fn available() -> bool {
    static WORKS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WORKS.get_or_init(|| {
        cfg!(target_os = "linux")
            && which("bwrap").is_some_and(|bwrap| {
                std::process::Command::new(bwrap)
                    .args(["--ro-bind", "/", "/", "--unshare-net", "--die-with-parent", "true"])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            })
    })
}

fn which(tool: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(tool)).find(|p| p.is_file())
}

/// The folder the official SDK writes preview frames to: shared with Ferret.
pub fn frames_dir() -> PathBuf {
    std::env::temp_dir().join("ferret-plugin-frames")
}

impl Policy {
    /// The program and arguments to put before the plugin's command (empty = none).
    pub fn wrapper(&self, plugin_dir: &Path, paths: &[PathBuf]) -> Vec<String> {
        if !self.sandbox {
            return Vec::new();
        }
        let mut out = Vec::new();
        if available()
            && let Some(bwrap) = which("bwrap")
        {
            out.extend(self.bwrap_args(&bwrap, plugin_dir, paths));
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

    fn bwrap_args(&self, bwrap: &Path, plugin_dir: &Path, paths: &[PathBuf]) -> Vec<String> {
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
        let frames = frames_dir();
        if std::fs::create_dir_all(&frames).is_ok() {
            a.extend(["--bind".into(), s(&frames), s(&frames)]);
        }
        a.extend(["--bind".into(), s(plugin_dir), s(plugin_dir)]);
        if !self.granted.contains(&Permission::Network) {
            a.push("--unshare-net".into());
        }
        if self.granted.contains(&Permission::Write) {
            let mut dirs: Vec<PathBuf> = paths
                .iter()
                .filter_map(|p| {
                    if p.is_dir() {
                        Some(p.clone())
                    } else {
                        p.parent().map(Path::to_path_buf)
                    }
                })
                .filter(|d| d.is_dir() && d.parent().is_some())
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
