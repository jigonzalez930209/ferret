//! What happened, for a bug report: the last log lines, the last crash and the setup.
//! Everything stays on this computer until the user sends it.
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::app::App;

static LOG: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
const LINES: usize = 200;
const CRASH: &str = "crash.log";

/// Keeps a log line for the report.
pub fn remember(line: String) {
    if let Ok(mut log) = LOG.lock() {
        if log.len() >= LINES {
            log.pop_front();
        }
        log.push_back(line);
    }
}

/// Writes panics to `crash.log` in the settings folder, besides printing them.
pub fn install_crash_log(dir: PathBuf) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let trace = std::backtrace::Backtrace::force_capture();
        let thread = std::thread::current();
        let text = format!(
            "Ferret {} · {} {} · thread {}\n{info}\n\n{trace}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            thread.name().unwrap_or("?"),
        );
        let _ = std::fs::write(dir.join(CRASH), text);
        before(info);
    }));
}

/// The report of the last crash, once: it is kept as `crash-seen.log` afterwards.
pub fn take_crash(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(CRASH)).ok()?;
    let _ = std::fs::rename(dir.join(CRASH), dir.join("crash-seen.log"));
    Some(text)
}

/// Without the home folder and the user's name.
pub fn anonymous(text: &str) -> String {
    let mut out = text.to_owned();
    if let Some(home) = dirs::home_dir() {
        out = out.replace(&*home.to_string_lossy(), "~");
        if let Some(name) = home.file_name().map(|n| n.to_string_lossy().into_owned())
            && name.len() > 2
        {
            out = out.replace(&format!("/{name}/"), "/<user>/");
        }
    }
    out
}

impl App {
    pub(crate) fn diagnostics_report(&self) -> String {
        let mut out = format!(
            "Ferret {}\nSystem: {} {}\nPackage: {}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            if std::env::var_os("FLATPAK_ID").is_some() {
                "flatpak"
            } else if std::env::var_os("APPIMAGE").is_some() {
                "AppImage"
            } else {
                "native"
            },
        );
        for name in ["XDG_SESSION_TYPE", "XDG_CURRENT_DESKTOP"] {
            if let Ok(value) = std::env::var(name) {
                let _ = writeln!(out, "{name}: {value}");
            }
        }
        if ferret_core::settings::portable_dir().is_some() {
            let _ = writeln!(out, "Portable: yes");
        }
        let _ = writeln!(out, "\n== Plugins ==");
        for plugin in &self.plugins {
            let m = &plugin.manifest;
            let on = self.settings.enabled_plugins.contains(&m.id);
            let _ = writeln!(out, "{} {} ({})", m.id, m.version, if on { "on" } else { "off" });
        }
        let _ = writeln!(out, "\n== Settings (without folders, labels or servers) ==");
        out.push_str(&toml::to_string_pretty(&self.settings.portable()).unwrap_or_default());
        if let Some(crash) = self
            .config_dir
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join("crash-seen.log")).ok())
        {
            let _ = writeln!(out, "\n== Last crash ==\n{crash}");
        }
        let _ = writeln!(out, "\n== Log ==");
        if let Ok(log) = LOG.lock() {
            for line in log.iter() {
                let _ = writeln!(out, "{}", line.trim_end());
            }
        }
        anonymous(&out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_is_reported_once_and_home_is_hidden() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(CRASH), "boom").unwrap();
        assert_eq!(take_crash(dir.path()).as_deref(), Some("boom"));
        assert_eq!(take_crash(dir.path()), None);
        if let Some(home) = dirs::home_dir() {
            assert_eq!(
                anonymous(&home.join("secret").to_string_lossy()),
                format!("~{}secret", std::path::MAIN_SEPARATOR)
            );
        }
        for i in 0..LINES + 5 {
            remember(i.to_string());
        }
        assert_eq!(LOG.lock().unwrap().len(), LINES);
    }
}
