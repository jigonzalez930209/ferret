//! Plugin discovery and calls from the UI (always on workers).
use std::path::PathBuf;
use std::time::Duration;

use crisol::components::prelude::*;
use ferret_core::entry::Entry;
use ferret_core::worker;
use ferret_plugins::{Plugin, When};

use crate::app::App;

pub struct PluginDone {
    pub plugin: String,
    pub result: Result<ferret_plugins::Response, String>,
}

/// Folders searched, in priority order: user plugins, `FERRET_PLUGIN_PATH`, then the
/// bundled `plugins/` next to the executable (or in the source tree for dev builds).
pub fn roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(dir) = ferret_core::settings::data_dir() {
        roots.push(dir.join("plugins"));
    }
    if let Some(extra) = std::env::var_os("FERRET_PLUGIN_PATH") {
        roots.extend(std::env::split_paths(&extra));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.join("plugins"));
        roots.push(dir.join("../share/ferret/plugins"));
        // macOS: Ferret.app/Contents/MacOS/ferret → Contents/Resources/plugins.
        roots.push(dir.join("../Resources/plugins"));
    }
    #[cfg(debug_assertions)]
    roots.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins")));
    roots.into_iter().map(|r| r.canonicalize().unwrap_or(r)).collect()
}

pub fn discover() -> (Vec<Plugin>, Vec<String>) {
    ferret_plugins::discover(&roots())
}

impl App {
    pub fn enabled_plugins(&self) -> impl Iterator<Item = &Plugin> {
        self.plugins
            .iter()
            .filter(|p| self.settings.enabled_plugins.contains(&p.manifest.id))
    }

    /// (plugin id, action id, title) for the selection.
    pub fn plugin_actions_for(&self, selection: &[Entry]) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        if selection.is_empty() {
            return out;
        }
        let all_files = selection.iter().all(|e| !e.is_dir());
        let all_dirs = selection.iter().all(Entry::is_dir);
        for p in self.enabled_plugins() {
            for a in &p.manifest.actions {
                let kind_ok = match a.when {
                    When::File => all_files,
                    When::Dir => all_dirs,
                    When::Any => true,
                    When::Background => false,
                };
                let ext_ok = a.extensions.is_empty()
                    || selection
                        .iter()
                        .all(|e| a.extensions.iter().any(|x| x.eq_ignore_ascii_case(&e.extension())));
                if kind_ok && ext_ok {
                    out.push((p.manifest.id.clone(), a.id.clone(), a.title.clone()));
                }
            }
        }
        out
    }

    pub fn plugin_actions_background(&self) -> Vec<(String, String, String)> {
        self.enabled_plugins()
            .flat_map(|p| {
                p.manifest
                    .actions
                    .iter()
                    .filter(|a| a.when == When::Background)
                    .map(|a| (p.manifest.id.clone(), a.id.clone(), a.title.clone()))
            })
            .collect()
    }

    pub fn run_plugin_action(&mut self, plugin: &str, action: &str) {
        let Some(p) = self.enabled_plugins().find(|p| p.manifest.id == plugin).cloned() else {
            return;
        };
        let action_def = p.manifest.actions.iter().find(|a| a.id == action).cloned();
        let paths = match action_def.map(|a| a.when) {
            Some(When::Background) => self
                .tab()
                .location
                .dir()
                .map(|d| vec![d.to_path_buf()])
                .unwrap_or_default(),
            _ => self.tab().selected_paths(),
        };
        let action = action.to_owned();
        let id = p.manifest.id.clone();
        self.toasts.loading(format!("{} running…", p.manifest.name));
        self.plugin_jobs
            .push(worker::spawn("plugin", self.waker.clone(), move |out, _| {
                let result = p
                    .run_action(&action, &paths, Duration::from_secs(30))
                    .map_err(|e| e.to_string());
                out.send(PluginDone { plugin: id, result });
            }));
    }

    pub fn poll_plugins(&mut self) {
        let mut done = Vec::new();
        self.plugin_jobs.retain(|job| {
            let msgs = job.drain();
            let finished = !msgs.is_empty();
            done.extend(msgs);
            !finished
        });
        if !done.is_empty() {
            // The loading toast is replaced by the result.
            self.toasts.dismiss_all();
        }
        let mut refresh = false;
        for d in done {
            let name = self
                .plugins
                .iter()
                .find(|p| p.manifest.id == d.plugin)
                .map(|p| p.manifest.name.clone())
                .unwrap_or(d.plugin);
            match d.result {
                Ok(r) => {
                    refresh |= r.refresh;
                    if let Some(m) = r.message {
                        self.toasts
                            .add(Toast::new(ToastKind::Success, name.clone()).description(m));
                    }
                    if let Some(text) = r.text.filter(|t| !t.trim().is_empty()) {
                        self.plugin_output = Some((name, text));
                    }
                }
                Err(e) => {
                    self.toasts
                        .add(Toast::new(ToastKind::Error, name).description(e).duration(8.0));
                }
            }
        }
        if refresh {
            self.reload_current();
        }
    }

    pub fn rediscover_plugins(&mut self) {
        let (plugins, errors) = discover();
        self.plugins = plugins;
        self.plugin_errors = errors;
    }
}
