//! Plugin API 2 in the app: sandbox policies and consent, toolbar buttons, batch
//! actions with progress, and My PC widgets.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::worker::{self, Job};
use ferret_plugins::{Permission, Plugin, Response, sandbox};

use crate::app::App;
use crate::commands::Command;

/// The name a permission is saved under.
pub fn permission_name(p: Permission) -> &'static str {
    match p {
        Permission::Read => "read",
        Permission::Write => "write",
        Permission::Network => "network",
        Permission::Exec => "exec",
    }
}

fn permission_from(name: &str) -> Option<Permission> {
    Permission::ALL.into_iter().find(|p| permission_name(*p) == name)
}

pub enum BatchMsg {
    Progress(usize, String),
    Done(Vec<String>),
}

/// A batch action running over a selection.
pub struct Batch {
    pub title: String,
    pub total: usize,
    pub done: usize,
    pub current: String,
    pub job: Job<BatchMsg>,
}

/// (plugin id, widget id) and what it answered.
pub type WidgetResult = ((String, String), Result<Response, String>);

/// The output of a widget, refreshed every minute while My PC is shown.
#[derive(Default)]
pub struct WidgetState {
    pub results: BTreeMap<(String, String), Result<Response, String>>,
    pub job: Option<Job<Vec<WidgetResult>>>,
    pub loaded: Option<Instant>,
}

/// What a permission lets a plugin do.
pub(crate) fn permission_text(permission: Permission) -> &'static str {
    match permission {
        Permission::Read => tr("Read your files"),
        Permission::Write => tr("Change files in the folder you run it on"),
        Permission::Network => tr("Use the internet"),
        Permission::Exec => tr("Run other programs"),
    }
}

impl App {
    /// Puts the user's choices (sandbox, grants, memory cap) on every plugin, so each
    /// call made from a clone of it is confined as chosen.
    pub fn apply_plugin_policies(&mut self) {
        let confine = self.settings.plugin_sandbox && sandbox::available();
        let language = ferret_core::i18n::current().code();
        let mut changed = false;
        for p in &mut self.plugins {
            p.language = language.to_owned();
            let granted = self
                .settings
                .plugin_grants
                .get(&p.manifest.id)
                .map(|names| {
                    names
                        .iter()
                        .filter_map(|n| permission_from(n))
                        // Only what the plugin asked for.
                        .filter(|perm| p.manifest.permissions.contains(perm))
                        .collect()
                })
                .unwrap_or_default();
            let keeps = p.manifest.requires.iter().any(|c| c == "data");
            p.data = keeps
                .then(|| crate::plugins::plugin_data_dir(&p.manifest.id, self.config_dir.as_deref()))
                .flatten();
            let policy = sandbox::Policy {
                sandbox: confine,
                // To enable a viewer that works by running a program is enough for it.
                exec: p.manifest.permissions.contains(&Permission::Exec)
                    && !self.settings.plugin_grants.contains_key(&p.manifest.id),
                granted,
                memory_mb: self
                    .settings
                    .plugin_memory
                    .get(&p.manifest.id)
                    .copied()
                    .unwrap_or(self.settings.plugin_memory_mb),
            };
            changed |= p.policy != policy;
            p.policy = policy;
        }
        if changed {
            ferret_plugins::sessions::renew();
        }
        self.share_plugins();
    }

    /// Whether the user still has to answer for this plugin's permissions.
    pub fn needs_consent(&self, plugin: &Plugin) -> bool {
        !self.not_asked(plugin).is_empty()
    }

    /// What it needs and nobody has answered yet: all of it the first time, and later what
    /// an update of the plugin has added.
    pub fn not_asked(&self, plugin: &Plugin) -> Vec<Permission> {
        let mut needed = plugin.manifest.consent_needed();
        let id = &plugin.manifest.id;
        let Some(granted) = self.settings.plugin_grants.get(id) else {
            return needed;
        };
        let asked = self.settings.plugin_asked.get(id);
        // Answers from before the questions were kept: with nothing allowed, it was a no.
        if asked.is_none() && granted.is_empty() {
            return Vec::new();
        }
        needed.retain(|p| {
            let name = permission_name(*p);
            !granted.iter().chain(asked.into_iter().flatten()).any(|n| n == name)
        });
        needed
    }

    /// Whether it may run for a preview. Enabling a plugin is enough, until the user
    /// takes away its permission to run other programs. It is not even called then, also where
    /// the sandbox cannot forbid it: a previewer that works by running one (the Git viewer) is not called.
    pub fn may_preview(&self, plugin: &Plugin) -> bool {
        !plugin.manifest.permissions.contains(&Permission::Exec)
            || self
                .settings
                .plugin_grants
                .get(&plugin.manifest.id)
                .is_none_or(|granted| granted.iter().any(|g| g == permission_name(Permission::Exec)))
    }

    pub fn set_plugin_grants(&mut self, id: &str, granted: &[Permission]) {
        let names = |list: &[Permission]| list.iter().map(|p| permission_name(*p).to_owned()).collect();
        if let Some(plugin) = self.plugins.iter().find(|p| p.manifest.id == id) {
            let asked = names(&plugin.manifest.consent_needed());
            self.settings.plugin_asked.insert(id.to_owned(), asked);
        }
        self.settings.plugin_grants.insert(id.to_owned(), names(granted));
        self.save_settings();
        self.apply_plugin_policies();
    }

    /// "Plugin X wants to…": asked the first time an action needs more than reading.
    pub fn ui_plugin_consent(&mut self, ctx: &egui::Context) -> Vec<Command> {
        let mut commands = Vec::new();
        let Some(pending) = self.plugin_consent.clone() else {
            return commands;
        };
        let id = pending.plugin.clone();
        let Some(plugin) = self.plugins.iter().find(|p| p.manifest.id == id).cloned() else {
            self.plugin_consent = None;
            return commands;
        };
        let asked = self.not_asked(&plugin);
        // Those it has already, which stay whatever is answered now.
        let before: Vec<Permission> = plugin.policy.granted.iter().copied().collect();
        let updated = self.settings.plugin_grants.contains_key(&id);
        let mut decision: Option<Vec<Permission>> = None;
        let window = egui::Window::new(tr("Permission needed"))
            // Also over a document at full window.
            .order(egui::Order::Foreground)
            .id(egui::Id::unique("ferret-plugin-consent"))
            .frame(crisol::dialog_frame(ctx))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let t = theme::current(ui.ctx());
                let name = &plugin.manifest.name;
                ui.label(if updated {
                    trf!("Since it was updated, {name} also asks to:", name = name)
                } else {
                    trf!("Before it runs, {name} asks to:", name = name)
                });
                ui.add_space(4.0);
                for p in &asked {
                    ui.label(RichText::new(format!("• {}", permission_text(*p))).strong());
                }
                ui.add_space(6.0);
                let note = if self.settings.plugin_sandbox && sandbox::available() {
                    if sandbox::cuts_network() {
                        tr("Without them it still runs, in a sandbox: it can read files but not change them or go online.")
                    } else {
                        tr("Without them it still runs, in a sandbox: it can read files but not change them.")
                    }
                } else {
                    tr("The sandbox is off or not available here, so the plugin is trusted either way.")
                };
                ui.label(RichText::new(note).color(t.text_muted).size(11.5));
                ui.label(
                    RichText::new(tr("You can change this later in Settings, under Plugins."))
                        .color(t.text_muted)
                        .size(11.5),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if Button::new(tr("Allow"))
                        .variant(ButtonVariant::Primary)
                        .show(ui)
                        .clicked()
                    {
                        decision = Some(before.iter().chain(&asked).copied().collect());
                    }
                    if Button::new(tr("Don't allow"))
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .clicked()
                    {
                        decision = Some(before.clone());
                    }
                });
            });
        if let Some(window) = window {
            ctx.move_to_top(window.response.layer_id);
        }
        if let Some(granted) = decision {
            self.plugin_consent = None;
            self.set_plugin_grants(&id, &granted);
            commands.push(Command::RunPluginOn(Box::new(pending)));
        }
        commands
    }

    /// Every button the enabled plugins have for the toolbar, to choose among them.
    pub(crate) fn offered_plugin_buttons(&self) -> Vec<(String, String, String)> {
        let language = ferret_core::i18n::current().code();
        self.enabled_plugins()
            .flat_map(|p| {
                p.manifest
                    .actions
                    .iter()
                    .filter(|a| a.toolbar)
                    .map(move |a| (p.manifest.id.clone(), a.id.clone(), a.title_in(language).to_owned()))
            })
            .collect()
    }

    /// Toolbar buttons of enabled plugins: (plugin, action, icon, title).
    pub fn plugin_toolbar_buttons(&self) -> Vec<(String, String, String, String)> {
        let language = ferret_core::i18n::current().code();
        let in_repository = self.marks.in_repository();
        self.enabled_plugins()
            .flat_map(|p| {
                let here = |a: &&ferret_plugins::Action| {
                    a.toolbar
                        && a.repository
                            .is_none_or(|side| (side == ferret_plugins::Side::Inside) == in_repository)
                };
                p.manifest.actions.iter().filter(here).map(move |a| {
                    (
                        p.manifest.id.clone(),
                        a.id.clone(),
                        a.icon.clone().unwrap_or_else(|| "puzzle".into()),
                        a.title_in(language).to_owned(),
                    )
                })
            })
            .collect()
    }

    /// Runs a batch action once per path, with progress and Cancel. What was typed for it is
    /// the same for all.
    pub fn start_batch(&mut self, plugin: Plugin, call: crate::plugin_v3::Pending) {
        let crate::plugin_v3::Pending {
            action,
            paths,
            input,
            form,
            ..
        } = call;
        let title = plugin
            .manifest
            .actions
            .iter()
            .find(|a| a.id == action)
            .map_or_else(|| action.clone(), |a| a.title_in(&plugin.language).to_owned());
        let total = paths.len();
        let job = worker::spawn("plugin-batch", self.waker.clone(), move |out, cancel| {
            let mut errors = Vec::new();
            for (i, path) in paths.iter().enumerate() {
                if cancel.is_cancelled() {
                    break;
                }
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                out.send(BatchMsg::Progress(i, name.clone()));
                let path = std::slice::from_ref(path);
                let limit = Duration::from_secs(60);
                let (input, form) = (input.as_deref(), form.as_ref());
                let done = plugin.run_action_filled(&action, path, None, input, form, limit, &mut |_| true);
                if let Err(e) = done {
                    errors.push(format!("{name}: {e}"));
                }
            }
            out.send(BatchMsg::Done(errors));
        });
        self.batch = Some(Batch {
            title,
            total,
            done: 0,
            current: String::new(),
            job,
        });
    }

    pub fn poll_batch(&mut self) {
        let Some(b) = &mut self.batch else { return };
        let mut finished = None;
        for msg in b.job.drain() {
            match msg {
                BatchMsg::Progress(i, name) => {
                    b.done = i;
                    b.current = name;
                }
                BatchMsg::Done(errors) => finished = Some(errors),
            }
        }
        if let Some(errors) = finished {
            let title = b.title.clone();
            let total = b.total;
            let cancelled = b.job.cancel.is_cancelled();
            self.batch = None;
            let result = if errors.is_empty() && !cancelled {
                Ok(trf!(
                    "{title}: {items} done",
                    title = title,
                    items = ferret_core::format::items(total as u64)
                ))
            } else if cancelled {
                Ok(trf!("{title}: stopped", title = title))
            } else {
                Err(trf!(
                    "{title}: {n} failed. {join}",
                    title = title,
                    n = errors.len(),
                    join = errors.join("; ")
                ))
            };
            self.toast_result(result);
            self.reload_current();
        }
    }

    pub fn ui_batch(&mut self, ctx: &egui::Context) {
        let Some(b) = &self.batch else { return };
        let mut cancel = false;
        egui::Window::new(b.title.clone())
            .order(egui::Order::Foreground)
            .id(egui::Id::unique("ferret-plugin-batch"))
            .frame(crisol::dialog_frame(ctx))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -40.0])
            .default_width(320.0)
            .show(ctx, |ui| {
                let t = theme::current(ui.ctx());
                let frac = if b.total == 0 {
                    1.0
                } else {
                    b.done as f32 / b.total as f32
                };
                ui.add(egui::ProgressBar::new(frac).desired_width(300.0));
                ui.label(
                    RichText::new(trf!(
                        "{x} of {total} · {current}",
                        x = b.done + 1,
                        total = b.total,
                        current = b.current
                    ))
                    .color(t.text_muted)
                    .size(11.5),
                );
                if Button::new(tr("Cancel"))
                    .variant(ButtonVariant::Secondary)
                    .show(ui)
                    .clicked()
                {
                    cancel = true;
                }
            });
        if cancel && let Some(b) = &self.batch {
            b.job.cancel.cancel();
        }
        ctx.request_repaint_after(Duration::from_millis(150));
    }

    /// Asks every enabled plugin widget for its content (at most once a minute).
    pub fn refresh_widgets(&mut self, force: bool) {
        let w = &mut self.widgets;
        if w.job.is_some() || (!force && w.loaded.is_some_and(|t| t.elapsed() < Duration::from_secs(60))) {
            return;
        }
        let list: Vec<(Plugin, String)> = self
            .enabled_plugins()
            .filter(|p| self.may_preview(p))
            .flat_map(|p| p.manifest.widgets.iter().map(move |w| (p.clone(), w.id.clone())))
            .collect();
        if list.is_empty() {
            return;
        }
        self.widgets.loaded = Some(Instant::now());
        let dark = self.is_dark();
        self.widgets.job = Some(worker::spawn("plugin-widgets", self.waker.clone(), move |out, _| {
            let results = list
                .into_iter()
                .map(|(p, w)| {
                    let r = p
                        .render_widget(&w, dark, Duration::from_secs(10))
                        .map_err(|e| e.to_string());
                    ((p.manifest.id.clone(), w), r)
                })
                .collect();
            out.send(results);
        }));
    }

    pub fn poll_widgets(&mut self) {
        if let Some(job) = &self.widgets.job
            && let Some(results) = job.drain().pop()
        {
            self.widgets.results = results.into_iter().collect();
            self.widgets.job = None;
        }
    }

    /// My PC's "Widgets" section.
    pub fn ui_widgets(&mut self, ui: &mut egui::Ui) {
        let defs: Vec<(String, String, String, Option<String>)> = self
            .enabled_plugins()
            .filter(|p| self.may_preview(p))
            .flat_map(|p| {
                p.manifest
                    .widgets
                    .iter()
                    .filter(|w| w.place == ferret_plugins::Place::MyPc)
                    .map(move |w| (p.manifest.id.clone(), w.id.clone(), w.title.clone(), w.icon.clone()))
            })
            .collect();
        if defs.is_empty() {
            return;
        }
        self.refresh_widgets(false);
        let t = theme::current(ui.ctx());
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            Label::new(tr("WIDGETS")).size(Size::Sm).tone(Tone::Muted).show(ui);
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(4.0);
            for (plugin, widget, title, icon) in defs {
                egui::Frame::new()
                    .fill(t.surface_raised)
                    .stroke(egui::Stroke::new(1.0, t.border))
                    .corner_radius(crisol::style::get(ui.ctx()).container())
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_width(250.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                                self.icons.paint(
                                    ui,
                                    icon.as_deref().unwrap_or("puzzle"),
                                    rect.center(),
                                    14.0,
                                    t.accent,
                                );
                                ui.label(RichText::new(&title).strong());
                            });
                            match self.widgets.results.get(&(plugin.clone(), widget.clone())) {
                                None => {
                                    ui.spinner();
                                }
                                Some(Ok(r)) => {
                                    if let Some(m) = &r.message {
                                        ui.label(RichText::new(m).size(15.0));
                                    }
                                    if let Some(text) = &r.text {
                                        ui.label(RichText::new(text).color(t.text_muted).size(11.5));
                                    }
                                }
                                Some(Err(e)) => {
                                    ui.label(RichText::new(e).color(t.danger).size(11.5));
                                }
                            }
                        });
                    });
            }
        });
        ui.add_space(12.0);
    }
}
