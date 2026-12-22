//! Plugin API 3 in the app: actions that ask for a text or a confirmation, on the rows
//! and branches of a graph too; windows with what they answer, kept up to date; and
//! marks next to the files of a repository.
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText};
use crisol::{Theme, theme};
use ferret_core::i18n::tr;
use ferret_core::trf;
use ferret_core::worker::{self, Job};
use ferret_plugins::{Mark, MarkKind, Plugin, PreviewBlock, Response, When};

use crate::app::App;
use crate::button::Button;
use crate::commands::Command;
use crate::plugin_graph::{GraphAction, GraphEvent, GraphState, GraphUi};
use crate::plugins::PluginDone;

/// An action about to run: what it needs is asked for in turn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pending {
    pub plugin: String,
    pub action: String,
    pub paths: Vec<PathBuf>,
    /// The row or badge it is run on: id and name.
    pub target: Option<(String, String)>,
    pub input: Option<String>,
    pub confirmed: bool,
}

impl Pending {
    pub fn new(plugin: &str, action: &str, paths: Vec<PathBuf>) -> Self {
        Self {
            plugin: plugin.to_owned(),
            action: action.to_owned(),
            paths,
            ..Default::default()
        }
    }
}

/// What a plugin answered, in a window.
pub struct PluginWindow {
    pub title: String,
    pub text: String,
    pub blocks: Vec<PreviewBlock>,
    pub actions: Vec<String>,
    /// The call it comes from, made again when something changes.
    pub call: Pending,
    pub graph: GraphState,
}

struct FolderMarks {
    marks: BTreeMap<String, Mark>,
    repository: bool,
    /// When they are out of date.
    until: Instant,
    /// The plugin could not say.
    failed: bool,
}

/// Marks of the folders on screen.
#[derive(Default)]
pub struct Marks {
    folders: HashMap<PathBuf, FolderMarks>,
    job: Option<Job<(PathBuf, FolderMarks)>>,
    /// The folder in front.
    front: Option<PathBuf>,
}

impl Marks {
    pub fn in_repository(&self) -> bool {
        self.front
            .as_ref()
            .and_then(|f| self.folders.get(f))
            .is_some_and(|m| m.repository)
    }

    /// Ask again at the next chance.
    pub fn expire(&mut self) {
        let now = Instant::now();
        // An answer on its way may be from before the change.
        self.job = None;
        for m in self.folders.values_mut() {
            m.until = now;
        }
    }
}

/// Icons a menu can show for an action; the others get a puzzle piece.
pub(crate) fn menu_icon(name: Option<&str>) -> &'static str {
    const KNOWN: &[&str] = &[
        "archive",
        "arrow-down",
        "arrow-up",
        "badge-check",
        "camera",
        "check",
        "circle-x",
        "clapperboard",
        "combine",
        "container",
        "copy",
        "download",
        "file-diff",
        "file-image",
        "file-minus",
        "file-output",
        "file-text",
        "film",
        "git-branch",
        "git-commit-horizontal",
        "git-compare",
        "git-graph",
        "git-merge",
        "history",
        "image",
        "lock",
        "lock-open",
        "minus",
        "music",
        "play",
        "plus",
        "receipt-text",
        "refresh-cw",
        "rotate-ccw",
        "rotate-cw",
        "scan-text",
        "scissors",
        "scroll-text",
        "shrink",
        "square",
        "table",
        "tag",
        "trash-2",
        "undo-2",
        "upload",
        "user",
        "volume-x",
    ];
    KNOWN.iter().find(|k| Some(**k) == name).copied().unwrap_or("puzzle")
}

/// The actions of a plugin for a graph and for the buttons over a result.
fn graph_menu(plugin: &Plugin) -> Vec<GraphAction> {
    let language = &plugin.language;
    plugin
        .manifest
        .actions
        .iter()
        .map(|a| GraphAction {
            id: a.id.clone(),
            title: a.title_in(language).to_owned(),
            icon: menu_icon(a.icon.as_deref()),
            danger: a.confirm.is_some(),
            badges: (a.when == When::Badge).then(|| a.badges.clone()),
            button: !matches!(a.when, When::Row | When::Badge),
        })
        .collect()
}

impl App {
    pub(crate) fn plugin_icon(&self, plugin: &str, action: &str) -> &'static str {
        let plugin = self.plugins.iter().find(|p| p.manifest.id == plugin);
        let action = plugin.and_then(|p| p.manifest.actions.iter().find(|a| a.id == action));
        menu_icon(action.and_then(|a| a.icon.as_deref()))
    }

    /// Runs an action once its permission, text and confirmation are given.
    pub fn start_plugin(&mut self, pending: Pending) {
        let Some(p) = self
            .enabled_plugins()
            .find(|p| p.manifest.id == pending.plugin)
            .cloned()
        else {
            return;
        };
        if self.needs_consent(&p) {
            self.plugin_consent = Some(pending);
            return;
        }
        let Some(def) = p.manifest.actions.iter().find(|a| a.id == pending.action) else {
            return;
        };
        let ask_text = def.input.is_some() && pending.input.is_none();
        let ask_sure = def.confirm.is_some() && !pending.confirmed;
        if ask_text || ask_sure {
            self.plugin_ask = Some((pending, String::new()));
            return;
        }
        if def.batch && pending.paths.len() > 1 {
            self.start_batch(p, pending.action, pending.paths);
            return;
        }
        self.toasts.loading(trf!("{name} running…", name = p.manifest.name));
        self.call_plugin(p, pending, false);
    }

    fn call_plugin(&mut self, plugin: Plugin, call: Pending, quiet: bool) {
        let timeout = plugin
            .manifest
            .actions
            .iter()
            .find(|a| a.id == call.action)
            .map_or(Duration::from_secs(30), ferret_plugins::Action::timeout);
        let turn = self.plugin_turn;
        self.plugin_jobs
            .push(worker::spawn("plugin", self.waker.clone(), move |out, _| {
                let target = call.target.as_ref().map(|(id, _)| id.as_str());
                let result = plugin
                    .run_action_with(&call.action, &call.paths, target, call.input.as_deref(), timeout)
                    .map_err(|e| e.to_string());
                out.send(PluginDone {
                    plugin: plugin.manifest.id.clone(),
                    call,
                    quiet,
                    turn,
                    result,
                });
            }));
    }

    pub(crate) fn plugin_answered(&mut self, done: PluginDone) {
        let plugin = self.plugins.iter().find(|p| p.manifest.id == done.plugin);
        let name = plugin.map_or(done.plugin.clone(), |p| p.manifest.name.clone());
        // Something changed after it was asked: a newer answer is on its way.
        if done.quiet && done.turn != self.plugin_turn {
            return;
        }
        let r = match done.result {
            Ok(r) => r,
            // The window keeps what it had.
            Err(_) if done.quiet => return,
            Err(e) => {
                self.toasts
                    .add(Toast::new(ToastKind::Error, name).description(e).duration(10.0));
                // It may have done a part (a merge that stopped with conflicts).
                self.after_plugin_change();
                return;
            }
        };
        if done.quiet {
            if let Some(w) = self.plugin_windows.iter_mut().find(|w| w.call == done.call) {
                w.text = r.text.unwrap_or_default();
                w.blocks = r.blocks;
                w.actions = r.actions;
            }
            return;
        }
        if let Some(m) = &r.message {
            self.toasts
                .add(Toast::new(ToastKind::Success, name.clone()).description(m.clone()));
        }
        if r.refresh {
            self.after_plugin_change();
        }
        self.open_plugin_window(name, done.call, r);
    }

    fn open_plugin_window(&mut self, title: String, call: Pending, r: Response) {
        let text = r.text.unwrap_or_default();
        if text.trim().is_empty() && r.blocks.is_empty() {
            return;
        }
        self.plugin_windows.retain(|w| w.call != call);
        self.plugin_windows.push(PluginWindow {
            title,
            text,
            blocks: r.blocks,
            actions: r.actions,
            call,
            graph: GraphState::default(),
        });
    }

    /// Something changed on disk: the folder, the previews, the marks and the windows
    /// that show it are read again.
    fn after_plugin_change(&mut self) {
        self.plugin_turn += 1;
        self.marks.expire();
        self.preview.clear_cache();
        self.preview.path = None;
        self.reload_current();
        // What is unfolded may not be like that any more.
        self.preview.graph.open = None;
        for w in &mut self.plugin_windows {
            w.graph.open = None;
        }
        let calls: Vec<Pending> = self
            .plugin_windows
            .iter()
            .filter(|w| w.call.input.is_none() && !w.call.confirmed)
            .map(|w| w.call.clone())
            .collect();
        for call in calls {
            let reads_only = |p: &&Plugin| {
                let action = p.manifest.actions.iter().find(|a| a.id == call.action);
                p.manifest.id == call.plugin && action.is_some_and(|a| a.reads)
            };
            let plugin = self.enabled_plugins().find(reads_only).cloned();
            if let Some(plugin) = plugin {
                self.call_plugin(plugin, call, true);
            }
        }
    }

    /// The text or the confirmation an action asks for.
    pub(crate) fn ui_plugin_ask(&mut self, ctx: &egui::Context) {
        let Some((pending, mut text)) = self.plugin_ask.take() else {
            return;
        };
        let def = self
            .plugins
            .iter()
            .find(|p| p.manifest.id == pending.plugin)
            .and_then(|p| Some((p, p.manifest.actions.iter().find(|a| a.id == pending.action)?)));
        let Some((plugin, def)) = def else { return };
        let name = pending.target.as_ref().map_or("", |(_, name)| name.as_str());
        let named = |s: &str| s.replace("{name}", name);
        let title = named(def.title_in(&plugin.language));
        let input = def
            .input_in(&plugin.language)
            .filter(|_| pending.input.is_none())
            .map(named);
        let confirm = def
            .confirm_in(&plugin.language)
            .filter(|_| !pending.confirmed)
            .map(named);
        let answer = match &input {
            Some(label) => NameDialog::new(&title, label, &mut text)
                .description(confirm.as_deref().unwrap_or(""))
                .confirm(tr("Accept"))
                .show(ctx),
            None => ConfirmDialog::new(&title, confirm.as_deref().unwrap_or(""))
                .confirm(tr("Accept"))
                .cancel(tr("Cancel"))
                .danger(true)
                .show(ctx),
        };
        match answer {
            Some(PromptAction::Submit) => {
                let input = match input {
                    Some(_) if text.trim().is_empty() => {
                        self.plugin_ask = Some((pending, text));
                        return;
                    }
                    Some(_) => Some(text.trim().to_owned()),
                    None => pending.input.clone(),
                };
                self.start_plugin(Pending {
                    input,
                    confirmed: true,
                    ..pending
                });
            }
            Some(_) => {}
            None => self.plugin_ask = Some((pending, text)),
        }
    }

    /// The last answer that has a window of its own.
    pub(crate) fn ui_plugin_windows(&mut self, ctx: &egui::Context) -> Vec<Command> {
        let mut commands = Vec::new();
        for w in &mut self.plugin_windows {
            w.graph.poll();
        }
        let Some(mut window) = self.plugin_windows.pop() else {
            return commands;
        };
        let menu = self
            .plugins
            .iter()
            .find(|p| p.manifest.id == window.call.plugin)
            .map(graph_menu)
            .unwrap_or_default();
        let screen = ctx.content_rect();
        let plain = window.blocks.is_empty();
        let width = if plain {
            560.0
        } else {
            (screen.width() - 80.0).clamp(480.0, 1100.0)
        };
        let height = (screen.height() - 200.0).clamp(240.0, 760.0);
        let height = if plain { height.min(400.0) } else { height };
        let mut open = true;
        let mut event = None;
        // Closing one shows the one before.
        Dialog::new("ferret-plugin-output", &window.title, &mut open)
            .width(width)
            .show(ctx, |ui| {
                let t = theme::current(ui.ctx());
                let mut graph = GraphUi {
                    icons: &mut self.icons,
                    state: &mut window.graph,
                    menu: &menu,
                    event: None,
                };
                event = graph.buttons(ui, &window.actions);
                egui::ScrollArea::vertical()
                    .id_salt(("plugin-window", self.plugin_windows.len()))
                    .max_height(height)
                    // As tall as it needs: a window alone would stop at its usual height.
                    .min_scrolled_height(height)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if plain {
                            let text = RichText::new(&window.text).font(crate::fonts::monospace(ui.ctx(), 12.0));
                            ui.add(egui::Label::new(text).selectable(true));
                        } else {
                            crate::preview::show_plugin_blocks(ui, &window.blocks, &t, None, Some(&mut graph));
                        }
                    });
                event = graph.event.take().or(event.take());
                if plain
                    && Button::new(tr("Copy"))
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .clicked()
                {
                    ui.ctx().copy_text(window.text.clone());
                }
            });
        if let Some(event) = event {
            let paths = window.call.paths.clone();
            commands.extend(self.graph_event(&window.call.plugin.clone(), paths, event, &mut window.graph));
        }
        if open {
            self.plugin_windows.push(window);
        }
        commands
    }

    /// Runs what was chosen on a graph, or gets the details of a row.
    fn graph_event(
        &mut self,
        plugin: &str,
        paths: Vec<PathBuf>,
        event: GraphEvent,
        state: &mut GraphState,
    ) -> Option<Command> {
        match event {
            GraphEvent::Run(action, target) => Some(Command::RunPluginOn(Box::new(Pending {
                target,
                ..Pending::new(plugin, &action, paths)
            }))),
            GraphEvent::Open(row) => {
                let plugin = self.enabled_plugins().find(|p| p.manifest.id == plugin)?.clone();
                let path = paths.into_iter().next()?;
                state.job = Some(worker::spawn("plugin-detail", self.waker.clone(), move |out, _| {
                    let detail = plugin.graph_detail(&path, &row, Duration::from_secs(15));
                    out.send(detail.map_err(|e| e.to_string()));
                }));
                None
            }
        }
    }

    /// Does what was chosen on the graph of the previewer.
    pub(crate) fn poll_preview_graph(&mut self) {
        self.preview.graph.poll();
        let Some((plugin, path, event)) = self.preview.graph.chosen.take() else {
            return;
        };
        let mut state = std::mem::take(&mut self.preview.graph);
        let command = self.graph_event(&plugin, vec![path], event, &mut state);
        self.preview.graph = state;
        if let Some(Command::RunPluginOn(pending)) = command {
            self.start_plugin(*pending);
        }
    }

    pub(crate) fn preview_graph_menu(&self, loaded: &crate::preview::Loaded) -> Vec<GraphAction> {
        let Ok(crate::preview::Body::Plugin { plugin, .. }) = &loaded.body else {
            return Vec::new();
        };
        self.plugins
            .iter()
            .find(|p| p.manifest.id == *plugin)
            .map(graph_menu)
            .unwrap_or_default()
    }

    /// Asks for the marks of the folders in sight, now and again while they are used.
    pub(crate) fn poll_marks(&mut self, ctx: &egui::Context) {
        if let Some(job) = &self.marks.job
            && let Some((folder, mut found)) = job.drain().pop()
        {
            // Those of before are better than none, and once is often for a moment only.
            if found.failed
                && let Some(before) = self.marks.folders.remove(&folder)
            {
                found.marks = before.marks;
                if before.failed {
                    found.until = Instant::now() + Duration::from_secs(8);
                }
            }
            self.marks.job = None;
            self.marks.folders.insert(folder, found);
        }
        let front = self.tab().location.dir().map(Path::to_path_buf);
        let entered = front != self.marks.front;
        self.marks.front = front.clone();
        if self.marks.job.is_some() {
            return;
        }
        let other = self
            .other
            .as_ref()
            .and_then(|o| o.tabs.get(o.active))
            .and_then(|t| t.location.dir().map(Path::to_path_buf));
        let shown: Vec<PathBuf> = front.into_iter().chain(other).collect();
        let now = Instant::now();
        let focused = ctx.input(|i| i.focused);
        self.marks.folders.retain(|f, _| shown.contains(f));
        let due = shown.into_iter().find(|f| match self.marks.folders.get(f) {
            None => true,
            Some(m) => m.until <= now && (focused || entered),
        });
        let Some(folder) = due else { return };
        // A plugin that says the state of files works by running git.
        let plugin = self
            .enabled_plugins()
            .find(|p| p.manifest.marks && self.may_preview(p))
            .cloned();
        self.marks.job = Some(worker::spawn("plugin-marks", self.waker.clone(), move |out, _| {
            let repository = ferret_plugins::repository_of(&folder).is_some();
            let started = Instant::now();
            let answer = match plugin.filter(|_| repository) {
                Some(p) => p.folder_marks(&folder, Duration::from_secs(20)),
                None => Ok(BTreeMap::new()),
            };
            let failed = answer.is_err();
            if let Err(e) = &answer {
                log::warn!("marks of a folder: {e}");
            }
            // A repository that takes long is asked less often.
            let usual = Duration::from_secs(8).max(started.elapsed() * 30);
            let wait = if failed { Duration::from_secs(1) } else { usual };
            let found = FolderMarks {
                marks: answer.unwrap_or_default(),
                failed,
                repository,
                until: Instant::now() + wait,
            };
            out.send((folder, found));
        }));
    }

    /// The mark of a file: text, color and explanation.
    pub fn file_mark(&self, path: &Path, t: &Theme) -> Option<(String, Color32, Option<String>)> {
        let name = path.file_name()?.to_str()?;
        let mark = self.marks.folders.get(path.parent()?)?.marks.get(name)?;
        let color = match mark.kind {
            MarkKind::Success => t.success,
            MarkKind::Warning => t.warning,
            MarkKind::Danger => t.danger,
            MarkKind::Muted => t.text_muted,
        };
        Some((mark.text.clone(), color, mark.tip.clone()))
    }
}
