//! Automation rules: the editor, dry-run preview, log with undo, and the watcher
//! that runs watching rules when files settle in their folders.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::rules::{self, Condition, LogEntry, Proposal, Rule, RuleAction, Seen, Step};
use ferret_core::usage::FileKind;
use ferret_core::worker::{self, Job};
use ferret_plugins::Plugin;

use crate::app::App;
use crate::commands::Command;
use crate::tab::Location;

/// How long a new file must stay unchanged before a rule touches it.
pub const SETTLE: Duration = Duration::from_secs(5);
/// How often watching rules look at their folders.
pub const WATCH_EVERY: Duration = Duration::from_secs(10);
/// Log entries kept.
const LOG_KEEP: usize = 500;
/// Proposals kept: past this, the user does not read them.
const INBOX_KEEP: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoTab {
    #[default]
    Rules,
    /// What plugins propose, to accept or not.
    Inbox,
    Log,
}

pub enum RuleMsg {
    Preview(usize, Vec<Step>),
    Applied(Box<Applied>),
    Undone(usize, Result<(), String>),
}

/// What a run has left.
#[derive(Default)]
pub struct Applied {
    pub log: Vec<LogEntry>,
    pub proposals: Vec<Proposal>,
    /// Those that the rule does without asking.
    pub accepted: Vec<Proposal>,
    pub seen: Seen,
}

#[derive(Default)]
pub struct AutomationState {
    pub open: bool,
    pub tab: AutoTab,
    pub selected: Option<usize>,
    /// Dry run of the selected rule.
    pub preview: Option<(usize, Vec<Step>)>,
    pub job: Option<Job<RuleMsg>>,
    pub log: Vec<LogEntry>,
    pub inbox: Vec<Proposal>,
    seen: Seen,
    log_loaded: bool,
    last_watch: Option<Instant>,
}

/// A ready-made rule for the most common wish: a tidy Downloads folder.
pub fn tidy_downloads() -> Rule {
    Rule {
        name: tr("Tidy Downloads by type").into(),
        enabled: false,
        watch: true,
        ..Rule::default()
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Runs `steps` (with plugin steps through `plugins`) and leaves in `out` what they did.
fn run_steps(rule: &Rule, steps: &[Step], plugins: &[Plugin], cancel: &worker::Cancel, out: &mut Applied) {
    out.log.extend(rules::apply(&rule.name, steps, cancel));
    for step in steps {
        if cancel.is_cancelled() {
            break;
        }
        let RuleAction::Plugin { plugin, action } = &step.action else {
            continue;
        };
        let found = plugins.iter().find(|p| &p.manifest.id == plugin);
        let form = |p: &Plugin| {
            p.manifest
                .actions
                .iter()
                .any(|a| a.id == *action && !a.fields.is_empty())
        };
        let answer = match found {
            Some(p) if form(p) => Err(tr("this action has a form, and cannot run by itself").to_owned()),
            Some(p) => p
                .run_action(action, std::slice::from_ref(&step.src), Duration::from_secs(60))
                .map_err(|e| e.to_string()),
            None => Err(trf!("the plugin {plugin} is not enabled", plugin = plugin)),
        };
        let (changes, error) = match answer {
            Ok(answer) => (answer.changes, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        if changes.is_empty() {
            out.log.push(LogEntry {
                time: now_secs(),
                rule: rule.name.clone(),
                src: step.src.clone(),
                dest: None,
                action: step.action.clone(),
                error,
                undone: false,
            });
        }
        for change in changes.into_iter().filter(|c| c.from != c.to) {
            let alone = rule.auto_apply && change.from == step.src && change.to.starts_with(&rule.folder);
            let list = if alone { &mut out.accepted } else { &mut out.proposals };
            list.push(Proposal {
                time: now_secs(),
                rule: rule.name.clone(),
                action: step.action.clone(),
                from: change.from,
                to: change.to,
                marked: true,
            });
        }
    }
}

/// Whether the plugin of a rule can run. If not, a rule that watches waits for it.
fn has_plugin(rule: &Rule, plugins: &[Plugin]) -> bool {
    match &rule.action {
        RuleAction::Plugin { plugin, .. } => plugins.iter().any(|p| &p.manifest.id == plugin),
        _ => true,
    }
}

impl App {
    fn rules_log_path(&self) -> Option<PathBuf> {
        self.config_dir.as_ref().map(|d| d.join("rules-log.json"))
    }

    fn load_rules_log(&mut self) {
        if std::mem::replace(&mut self.automation.log_loaded, true) {
            return;
        }
        if let Some(text) = self.rules_log_path().and_then(|p| std::fs::read_to_string(p).ok()) {
            self.automation.log = serde_json::from_str(&text).unwrap_or_default();
        }
        if let Some(text) = self.rules_file("inbox") {
            self.automation.inbox = serde_json::from_str(&text).unwrap_or_default();
        }
        if let Some(text) = self.rules_file("seen") {
            self.automation.seen = serde_json::from_str(&text).unwrap_or_default();
        }
    }

    fn rules_file(&self, name: &str) -> Option<String> {
        let dir = self.config_dir.as_ref()?;
        std::fs::read_to_string(dir.join(format!("rules-{name}.json"))).ok()
    }

    fn save_rules_file(&self, name: &str, what: &impl serde::Serialize) {
        if let Some(dir) = &self.config_dir
            && let Ok(text) = serde_json::to_string(what)
            && let Err(e) =
                ferret_core::settings::write_atomic(&dir.join(format!("rules-{name}.json")), text.as_bytes())
        {
            log::warn!("rules-{name}.json was not saved: {e}");
        }
    }

    /// Does the marked proposals, all or none, as one step that can be undone.
    pub fn accept_proposals(&mut self) {
        let all = std::mem::take(&mut self.automation.inbox);
        let (marked, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|p| p.marked);
        self.automation.inbox = rest;
        self.apply_proposals(marked);
        self.save_rules_file("inbox", &self.automation.inbox);
    }

    /// Those that cannot be done go back to the inbox.
    fn apply_proposals(&mut self, proposals: Vec<Proposal>) {
        // The files that are gone have no more to propose.
        let proposals: Vec<_> = proposals.into_iter().filter(|p| p.from.exists()).collect();
        if proposals.is_empty() {
            return;
        }
        let pairs = proposals.iter().map(|p| (p.from.clone(), p.to.clone())).collect();
        match ferret_core::undo::rearrange(pairs) {
            Ok(step) => {
                let done = step.describe();
                self.record_step(step, Some(done));
                self.log_rules(proposals.into_iter().map(|p| LogEntry {
                    time: now_secs(),
                    rule: p.rule,
                    src: p.from,
                    dest: Some(p.to),
                    action: p.action,
                    error: None,
                    undone: false,
                }));
            }
            Err(e) => {
                self.toast_result(Err(trf!("Nothing was changed: {e}", e = e)));
                self.automation.inbox.extend(proposals);
            }
        }
        self.reload_current();
    }

    fn log_rules(&mut self, entries: impl IntoIterator<Item = LogEntry>) {
        self.automation.log.extend(entries);
        let extra = self.automation.log.len().saturating_sub(LOG_KEEP);
        self.automation.log.drain(..extra);
        self.save_rules_log();
    }

    /// What a run has left: the log, and what waits for the user.
    fn rules_applied(&mut self, done: Applied) {
        self.automation.seen = done.seen;
        self.save_rules_file("seen", &self.automation.seen);
        let failed = done.log.iter().filter(|e| e.error.is_some()).count();
        let n = done.log.len();
        if n > 0 {
            self.log_rules(done.log);
            self.toast_result(if failed == 0 {
                Ok(trf!(
                    "Rules handled {items}",
                    items = ferret_core::format::items(n as u64)
                ))
            } else {
                Err(trf!(
                    "Rules: {failed} of {n} steps failed (see the log)",
                    failed = failed,
                    n = n
                ))
            });
            self.reload_current();
        }
        let before = self.automation.inbox.len();
        self.apply_proposals(done.accepted);
        for new in done.proposals {
            // A newer one about the same file takes its place.
            self.automation.inbox.retain(|p| p.from != new.from);
            self.automation.inbox.push(new);
        }
        let extra = self.automation.inbox.len().saturating_sub(INBOX_KEEP);
        self.automation.inbox.drain(..extra);
        let waiting = self.automation.inbox.len();
        self.save_rules_file("inbox", &self.automation.inbox);
        if waiting > before {
            let text = trf!("Changes to review: {n}", n = waiting);
            let toast = Toast::new(ToastKind::Info, text).action(tr("Review")).duration(8.0);
            let id = self.toasts.add(toast);
            self.toast_actions.push((id, Command::RuleProposals));
        }
    }

    fn save_rules_log(&self) {
        if let Some(path) = self.rules_log_path()
            && let Ok(text) = serde_json::to_string(&self.automation.log)
        {
            let _ = std::fs::write(path, text);
        }
    }

    pub fn open_rules(&mut self) {
        self.load_rules_log();
        self.automation.open = true;
        if self.automation.selected.is_none() && !self.settings.rules.is_empty() {
            self.automation.selected = Some(0);
        }
    }

    pub fn preview_rule(&mut self, index: usize) {
        let Some(rule) = self.settings.rules.get(index).cloned() else {
            return;
        };
        if self.automation.job.is_some() {
            return;
        }
        self.automation.job = Some(worker::spawn("rule-preview", self.waker.clone(), move |out, _| {
            out.send(RuleMsg::Preview(index, rules::plan(&rule, SETTLE)));
        }));
    }

    /// Runs one rule now, or every watching rule (`None`).
    pub fn run_rules(&mut self, only: Option<usize>) {
        if self.automation.job.is_some() {
            return;
        }
        self.load_rules_log();
        let list: Vec<Rule> = match only {
            Some(i) => self.settings.rules.get(i).cloned().into_iter().collect(),
            None => self
                .settings
                .rules
                .iter()
                .filter(|r| r.enabled && r.watch)
                .cloned()
                .collect(),
        };
        if list.is_empty() {
            return;
        }
        let plugins: Vec<Plugin> = self.enabled_plugins().cloned().collect();
        self.automation.seen.keep_only(&self.settings.rules);
        let seen = self.automation.seen.clone();
        self.automation.job = Some(worker::spawn("rules", self.waker.clone(), move |out, cancel| {
            let mut done = Applied {
                seen,
                ..Applied::default()
            };
            for rule in &list {
                let mut steps = rules::plan(rule, SETTLE);
                if only.is_none() {
                    if !has_plugin(rule, &plugins) {
                        continue;
                    }
                    steps = done.seen.only_new(rule, steps);
                }
                run_steps(rule, &steps, &plugins, cancel, &mut done);
                if !steps.is_empty() {
                    done.seen.remember(rule, &steps);
                }
            }
            out.send(RuleMsg::Applied(Box::new(done)));
        }));
    }

    pub fn undo_rule_step(&mut self, index: usize) {
        let Some(entry) = self.automation.log.get(index).cloned() else {
            return;
        };
        if self.automation.job.is_some() {
            return;
        }
        self.automation.job = Some(worker::spawn("rule-undo", self.waker.clone(), move |out, _| {
            out.send(RuleMsg::Undone(index, rules::undo(&entry)));
        }));
    }

    /// Called every frame: polls jobs and, every few seconds, runs watching rules.
    pub fn poll_automation(&mut self) {
        if let Some(job) = &self.automation.job {
            for msg in job.drain() {
                self.automation.job = None;
                match msg {
                    RuleMsg::Preview(i, steps) => self.automation.preview = Some((i, steps)),
                    RuleMsg::Applied(done) => {
                        self.rules_applied(*done);
                        self.automation.preview = None;
                    }
                    RuleMsg::Undone(i, result) => match result {
                        Ok(()) => {
                            if let Some(e) = self.automation.log.get_mut(i) {
                                e.undone = true;
                            }
                            self.save_rules_log();
                            self.reload_current();
                        }
                        Err(e) => self.toast_result(Err(trf!("Cannot undo: {e}", e = e))),
                    },
                }
            }
        }
        let watching = self.settings.rules.iter().any(|r| r.enabled && r.watch);
        if watching
            && !self.suppress_window_spawn
            && self.automation.last_watch.is_none_or(|t| t.elapsed() >= WATCH_EVERY)
        {
            self.automation.last_watch = Some(Instant::now());
            self.run_rules(None);
        }
    }

    pub fn ui_automation(&mut self, ctx: &egui::Context) -> Vec<Command> {
        let mut commands = Vec::new();
        if !self.automation.open {
            return commands;
        }
        let mut open = true;
        let mut save = false;
        crate::floating::show(
            ctx,
            egui::Id::unique("ferret-automation"),
            tr("Automation Rules"),
            &mut open,
            |w| w.default_size([860.0, 560.0]).resizable(true),
            |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.automation.tab, AutoTab::Rules, tr("Rules"));
                    let waiting = trf!("To review ({n})", n = self.automation.inbox.len());
                    ui.selectable_value(&mut self.automation.tab, AutoTab::Inbox, waiting);
                    let n = self.automation.log.iter().filter(|e| !e.undone).count();
                    ui.selectable_value(&mut self.automation.tab, AutoTab::Log, trf!("Log ({n})", n = n));
                });
                ui.separator();
                match self.automation.tab {
                    AutoTab::Rules => save |= self.ui_rules_tab(ui, &mut commands),
                    AutoTab::Inbox => self.ui_rules_inbox(ui),
                    AutoTab::Log => self.ui_rules_log(ui),
                }
            },
        );
        if save {
            self.save_settings();
        }
        if !open {
            self.automation.open = false;
            self.automation.preview = None;
        }
        commands
    }

    fn ui_rules_tab(&mut self, ui: &mut egui::Ui, _commands: &mut Vec<Command>) -> bool {
        let t = theme::current(ui.ctx());
        let mut save = false;
        ui.horizontal_top(|ui| {
            // The list.
            ui.vertical(|ui| {
                ui.set_width(220.0);
                let mut select = None;
                for (i, r) in self.settings.rules.iter().enumerate() {
                    let mut text = RichText::new(&r.name);
                    if !r.enabled {
                        text = text.color(t.text_muted);
                    }
                    if ui.selectable_label(self.automation.selected == Some(i), text).clicked() {
                        select = Some(i);
                    }
                }
                if let Some(i) = select {
                    self.automation.selected = Some(i);
                    self.automation.preview = None;
                }
                ui.add_space(6.0);
                if Button::new(tr("New rule"))
                    .variant(ButtonVariant::Secondary)
                    .show(ui)
                    .clicked()
                {
                    let mut rule = Rule {
                        enabled: false,
                        ..Rule::default()
                    };
                    if let Some(dir) = self.tab().location.dir() {
                        rule.folder = dir.to_path_buf();
                    }
                    self.settings.rules.push(rule);
                    self.automation.selected = Some(self.settings.rules.len() - 1);
                    save = true;
                }
                if !self.settings.rules.iter().any(|r| r.name == tidy_downloads().name)
                    && Button::new(tr("Add \"Tidy Downloads\""))
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                {
                    self.settings.rules.push(tidy_downloads());
                    self.automation.selected = Some(self.settings.rules.len() - 1);
                    save = true;
                }
            });
            ui.separator();
            // The editor.
            ui.vertical(|ui| {
                let Some(i) = self.automation.selected.filter(|i| *i < self.settings.rules.len()) else {
                    ui.label(
                        RichText::new(tr(
                            "Rules act on files that appear in a folder: for example, sort Downloads into \
                             Pictures, Documents and Videos, or extract archives as they arrive.",
                        ))
                        .color(t.text_muted),
                    );
                    return;
                };
                save |= self.ui_rule_editor(ui, i);
            });
        });
        save
    }

    fn ui_rule_editor(&mut self, ui: &mut egui::Ui, i: usize) -> bool {
        let t = theme::current(ui.ctx());
        let plugins: Vec<(String, String, String)> = self
            .enabled_plugins()
            .flat_map(|p| {
                p.manifest
                    .actions
                    .iter()
                    // Nobody is there to fill in a form.
                    .filter(|a| a.fields.is_empty())
                    .map(|a| {
                        (
                            p.manifest.id.clone(),
                            a.id.clone(),
                            format!("{}: {}", p.manifest.name, a.title),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        let current_dir = self.tab().location.dir().map(std::path::Path::to_path_buf);
        let busy = self.automation.job.is_some();
        let mut changed = false;
        let mut delete = false;
        let mut preview = false;
        let mut run = false;
        {
            let rule = &mut self.settings.rules[i];
            egui::Grid::new("rule-grid")
                .num_columns(2)
                .spacing([10.0, 6.0])
                .show(ui, |ui| {
                    ui.label(tr("Name"));
                    changed |= ui.text_edit_singleline(&mut rule.name).changed();
                    ui.end_row();
                    ui.label(tr("Folder"));
                    ui.horizontal(|ui| {
                        let mut text = rule.folder.display().to_string();
                        if ui.add(crate::fonts::field(&mut text).desired_width(300.0)).changed() {
                            rule.folder = PathBuf::from(text);
                            changed = true;
                        }
                        if let Some(dir) = &current_dir
                            && Button::new(tr("Use current folder"))
                                .variant(ButtonVariant::Ghost)
                                .show(ui)
                                .clicked()
                        {
                            rule.folder = dir.clone();
                            changed = true;
                        }
                    });
                    ui.end_row();
                    ui.label(tr("When"));
                    ui.vertical(|ui| {
                        changed |= ui.checkbox(&mut rule.enabled, tr("Rule is on")).changed();
                        changed |= ui
                            .checkbox(&mut rule.watch, tr("Run by itself when new files arrive"))
                            .on_hover_text(tr("Files are handled once they have not changed for a few seconds"))
                            .changed();
                    });
                    ui.end_row();
                    ui.label(tr("If"));
                    ui.vertical(|ui| {
                        if rule.conditions.is_empty() {
                            ui.label(RichText::new(tr("Every file")).color(t.text_muted));
                        }
                        let mut remove = None;
                        for (ci, c) in rule.conditions.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                changed |= condition_editor(ui, ci, c);
                                if Button::new(tr("Remove"))
                                    .variant(ButtonVariant::Ghost)
                                    .show(ui)
                                    .clicked()
                                {
                                    remove = Some(ci);
                                }
                            });
                        }
                        if let Some(ci) = remove {
                            rule.conditions.remove(ci);
                            changed = true;
                        }
                        if Button::new(tr("Add condition"))
                            .variant(ButtonVariant::Ghost)
                            .show(ui)
                            .clicked()
                        {
                            rule.conditions.push(Condition::Extension(vec!["pdf".into()]));
                            changed = true;
                        }
                    });
                    ui.end_row();
                    ui.label(tr("Then"));
                    ui.vertical(|ui| {
                        changed |= action_editor(ui, &mut rule.action, &rule.folder, &plugins);
                        if matches!(rule.action, RuleAction::Plugin { .. }) {
                            let auto = ui
                                .checkbox(&mut rule.auto_apply, tr("Do what it proposes without asking me"))
                                .on_hover_text(tr(
                                    "New names and places wait in To review. With this, those inside this folder are done at once. They can be undone.",
                                ));
                            changed |= auto.changed();
                        }
                    });
                    ui.end_row();
                });
            ui.add_space(4.0);
            let summary = trf!(
                "When a file {x} in {path}, {describe}.",
                x = if rule.conditions.is_empty() {
                    tr("arrives").to_owned()
                } else {
                    rule.conditions
                        .iter()
                        .map(Condition::describe)
                        .collect::<Vec<_>>()
                        .join(" and ")
                },
                path = rule.folder.display(),
                describe = rule.action.describe()
            );
            ui.label(RichText::new(summary).color(t.text_muted).italics());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if Button::new(tr("Preview"))
                    .variant(ButtonVariant::Secondary)
                    .enabled(!busy)
                    .show(ui)
                    .clicked()
                {
                    preview = true;
                }
                if Button::new(tr("Run now"))
                    .variant(ButtonVariant::Primary)
                    .enabled(!busy)
                    .show(ui)
                    .clicked()
                {
                    run = true;
                }
                if Button::new(tr("Delete rule"))
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    delete = true;
                }
                if busy {
                    ui.spinner();
                }
            });
        }
        if changed {
            self.automation.preview = None;
        }
        if preview {
            self.preview_rule(i);
        }
        if run {
            self.run_rules(Some(i));
        }
        if let Some((pi, steps)) = &self.automation.preview
            && *pi == i
        {
            ui.add_space(6.0);
            if steps.is_empty() {
                ui.label(RichText::new(tr("Nothing to do right now: no file matches.")).color(t.text_muted));
            } else {
                ui.label(
                    RichText::new(trf!(
                        "Would handle {x}:",
                        x = ferret_core::format::items(steps.len() as u64)
                    ))
                    .strong(),
                );
                egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                    for s in steps {
                        let name = s
                            .src
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let to = match &s.dest {
                            Some(d) => format!("{name}  ->  {}", d.display()),
                            None => format!("{name}  ->  {}", s.action.describe()),
                        };
                        ui.label(RichText::new(to).size(11.5));
                    }
                });
            }
        }
        if delete {
            self.settings.rules.remove(i);
            self.automation.selected = None;
            self.automation.preview = None;
            return true;
        }
        changed
    }

    fn ui_rules_inbox(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        if self.automation.inbox.is_empty() {
            ui.label(
                RichText::new(tr(
                    "Nothing to review. When a rule gives a file to a plugin and it proposes another name or place, it waits here.",
                ))
                .color(t.text_muted),
            );
            return;
        }
        let marked = self.automation.inbox.iter().filter(|p| p.marked).count();
        let (mut accept, mut discard) = (false, false);
        ui.horizontal(|ui| {
            accept = Button::new(&trf!("Accept the marked ({n})", n = marked))
                .variant(ButtonVariant::Primary)
                .enabled(marked > 0)
                .show(ui)
                .clicked();
            discard = Button::new(tr("Discard the marked"))
                .variant(ButtonVariant::Ghost)
                .enabled(marked > 0)
                .show(ui)
                .clicked();
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for p in &mut self.automation.inbox {
                let name = p.from.file_name().unwrap_or_default().to_string_lossy().into_owned();
                // In the same folder, only the name.
                let folder = p.from.parent();
                let to = folder.and_then(|f| p.to.strip_prefix(f).ok()).unwrap_or(&p.to);
                let to = to.display().to_string();
                ui.horizontal(|ui| {
                    ui.checkbox(&mut p.marked, name)
                        .on_hover_text(trf!("Rule: {rule}", rule = p.rule));
                    ui.label(RichText::new("→").color(t.text_muted));
                    ui.add(egui::Label::new(RichText::new(to).color(t.accent)).truncate())
                        .on_hover_text(p.to.display().to_string());
                });
            }
        });
        if accept {
            self.accept_proposals();
        } else if discard {
            self.automation.inbox.retain(|p| !p.marked);
            self.save_rules_file("inbox", &self.automation.inbox);
        }
    }

    fn ui_rules_log(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        if self.automation.log.is_empty() {
            ui.label(RichText::new(tr("Nothing has run yet.")).color(t.text_muted));
            return;
        }
        let busy = self.automation.job.is_some();
        let mut undo = None;
        let mut reveal = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, e) in self.automation.log.iter().enumerate().rev() {
                ui.horizontal(|ui| {
                    let when = jiff::Timestamp::from_second(e.time as i64)
                        .map(|ts| {
                            jiff::tz::TimeZone::system()
                                .to_datetime(ts)
                                .strftime("%b %d %H:%M")
                                .to_string()
                        })
                        .unwrap_or_default();
                    ui.label(RichText::new(when).color(t.text_muted).size(11.5));
                    let color = if e.error.is_some() {
                        t.danger
                    } else if e.undone {
                        t.text_muted
                    } else {
                        t.text
                    };
                    let mut text = RichText::new(e.describe()).color(color).size(12.0);
                    if e.undone {
                        text = text.strikethrough();
                    }
                    ui.label(text).on_hover_text(trf!("Rule: {rule}", rule = e.rule));
                    if e.can_undo()
                        && Button::new(tr("Undo"))
                            .variant(ButtonVariant::Ghost)
                            .enabled(!busy)
                            .show(ui)
                            .clicked()
                    {
                        undo = Some(i);
                    }
                    if !e.undone
                        && let Some(d) = &e.dest
                        && d.exists()
                        && Button::new(tr("Show")).variant(ButtonVariant::Ghost).show(ui).clicked()
                    {
                        reveal = Some(d.clone());
                    }
                });
            }
        });
        if let Some(i) = undo {
            self.undo_rule_step(i);
        }
        if let Some(path) = reveal
            && let Some(dir) = path.parent()
        {
            self.navigate(Location::Dir(dir.to_path_buf()));
        }
    }
}

fn condition_editor(ui: &mut egui::Ui, index: usize, c: &mut Condition) -> bool {
    let mut changed = false;
    let kinds = [
        tr("File type is"),
        tr("Name contains"),
        tr("Kind is"),
        tr("Larger than (MB)"),
        tr("Smaller than (MB)"),
        tr("Older than (days)"),
    ];
    let current = match c {
        Condition::Extension(_) => 0,
        Condition::NameContains(_) => 1,
        Condition::Kind(_) => 2,
        Condition::LargerThanMb(_) => 3,
        Condition::SmallerThanMb(_) => 4,
        Condition::OlderThanDays(_) => 5,
    };
    let mut pick = current;
    egui::ComboBox::from_id_salt(("cond-kind", index))
        .width(150.0)
        .selected_text(kinds[current])
        .show_ui(ui, |ui| {
            for (k, label) in kinds.iter().enumerate() {
                ui.selectable_value(&mut pick, k, *label);
            }
        });
    if pick != current {
        *c = match pick {
            0 => Condition::Extension(vec!["pdf".into()]),
            1 => Condition::NameContains(String::new()),
            2 => Condition::Kind(FileKind::Pictures),
            3 => Condition::LargerThanMb(100),
            4 => Condition::SmallerThanMb(1),
            _ => Condition::OlderThanDays(30),
        };
        changed = true;
    }
    match c {
        Condition::Extension(exts) => {
            let mut text = exts.join(", ");
            if ui
                .add(
                    crate::fonts::field(&mut text)
                        .desired_width(160.0)
                        .hint_text("pdf, docx"),
                )
                .changed()
            {
                *exts = text
                    .split([',', ' '])
                    .map(|s| s.trim().trim_start_matches('.').to_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect();
                changed = true;
            }
        }
        Condition::NameContains(s) => {
            changed |= ui.add(crate::fonts::field(s).desired_width(160.0)).changed();
        }
        Condition::Kind(k) => {
            egui::ComboBox::from_id_salt(("cond-filekind", index))
                .width(160.0)
                .selected_text(k.label())
                .show_ui(ui, |ui| {
                    for kind in FileKind::ALL {
                        changed |= ui.selectable_value(k, kind, kind.label()).changed();
                    }
                });
        }
        Condition::LargerThanMb(n) | Condition::SmallerThanMb(n) => {
            changed |= ui.add(egui::DragValue::new(n).range(0..=1_000_000)).changed();
        }
        Condition::OlderThanDays(n) => {
            changed |= ui.add(egui::DragValue::new(n).range(0..=3650)).changed();
        }
    }
    changed
}

fn action_editor(
    ui: &mut egui::Ui,
    action: &mut RuleAction,
    folder: &std::path::Path,
    plugins: &[(String, String, String)],
) -> bool {
    let mut changed = false;
    let mut kinds = vec![
        tr("Sort into folders by type"),
        tr("Move to"),
        tr("Copy to"),
        tr("Extract archives"),
        tr("Move to the trash"),
    ];
    if !plugins.is_empty() {
        kinds.push(tr("Run a plugin action"));
    }
    let current = match action {
        RuleAction::OrganizeByType => 0,
        RuleAction::MoveTo(_) => 1,
        RuleAction::CopyTo(_) => 2,
        RuleAction::Extract => 3,
        RuleAction::Trash => 4,
        RuleAction::Plugin { .. } => 5,
    };
    let mut pick = current;
    egui::ComboBox::from_id_salt("rule-action")
        .width(220.0)
        .selected_text(kinds.get(current).copied().unwrap_or(tr("Run a plugin action")))
        .show_ui(ui, |ui| {
            for (k, label) in kinds.iter().enumerate() {
                ui.selectable_value(&mut pick, k, *label);
            }
        });
    if pick != current {
        let near = folder.join("Sorted");
        *action = match pick {
            0 => RuleAction::OrganizeByType,
            1 => RuleAction::MoveTo(near),
            2 => RuleAction::CopyTo(near),
            3 => RuleAction::Extract,
            4 => RuleAction::Trash,
            _ => plugins
                .first()
                .map_or(RuleAction::Trash, |(p, a, _)| RuleAction::Plugin {
                    plugin: p.clone(),
                    action: a.clone(),
                }),
        };
        changed = true;
    }
    match action {
        RuleAction::MoveTo(d) | RuleAction::CopyTo(d) => {
            let mut text = d.display().to_string();
            if ui.add(crate::fonts::field(&mut text).desired_width(300.0)).changed() {
                *d = PathBuf::from(text);
                changed = true;
            }
        }
        RuleAction::Plugin { plugin, action } => {
            let shown = plugins
                .iter()
                .find(|(p, a, _)| p == plugin && a == action)
                .map_or_else(|| format!("{plugin} / {action}"), |(_, _, l)| l.clone());
            egui::ComboBox::from_id_salt("rule-plugin")
                .width(300.0)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for (p, a, label) in plugins {
                        if ui.selectable_label(p == plugin && a == action, label).clicked() {
                            *plugin = p.clone();
                            *action = a.clone();
                            changed = true;
                        }
                    }
                });
        }
        RuleAction::Trash => {
            ui.label(RichText::new(tr("Files go to the trash, so they can be restored.")).size(11.5));
        }
        _ => {}
    }
    changed
}
