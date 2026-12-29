//! What plugins do in the background (`[[listeners]]`, API 4). It is off until the user
//! turns it on, there is always something in the status bar that says it runs and stops it,
//! and what comes in is accepted by the user, one thing at a time.
use std::fs::{File, OpenOptions};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crisol::components::ToastId;
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText, Sense, vec2};
use crisol::theme;
use crossbeam_channel::Receiver;
use ferret_core::firewall;
use ferret_core::i18n::tr;
use ferret_core::trf;
use ferret_core::worker::{self, Job};
use ferret_plugins::{Event, Happened, Listener, Listening, Plugin, Ports};

use crate::app::App;
use crate::button::Button;
use crate::commands::Command;
use crate::fonts;
use crate::plugin_v3::{Pending, menu_icon};

/// Questions of a listener that wait at the same time. The rest are refused.
const MOST_ASKED: usize = 5;
const USUAL_WAIT: u64 = 120;
/// A question that comes up under the pointer cannot be accepted with a click that was for
/// something else.
const SETTLE: Duration = Duration::from_millis(700);
/// How long what was saved is seen.
const SAVED: Duration = Duration::from_secs(45);

struct Running {
    /// As it was when this began.
    plugin: Plugin,
    listener: Listener,
    status: String,
    listening: Listening,
    heard: Receiver<Happened>,
    asked: Vec<Asked>,
    /// What is coming now, with how far it is.
    coming: Vec<Event>,
    /// What has come, until when it is seen, and where it is.
    saved: Vec<(Event, Instant, PathBuf)>,
    ports: Ports,
    door: Door,
    notice: Option<ToastId>,
    /// While it is held, no other window of Ferret runs the same one.
    _only: Option<File>,
}

/// Whether the firewall lets others in.
enum Door {
    /// It does, or nobody knows.
    Open,
    /// The user has to say.
    Closed,
    /// It is being looked at.
    Looking(Job<bool>),
    /// The system asks for the password.
    Opening(Job<Result<(), String>>),
    /// Not now.
    Left,
}

struct Asked {
    event: Event,
    since: Instant,
    until: Instant,
}

impl Running {
    fn is(&self, plugin: &str, listener: &str) -> bool {
        self.plugin.manifest.id == plugin && self.listener.id == listener
    }

    fn title(&self) -> &str {
        self.listener.title_in(&self.plugin.language)
    }

    fn refuse_all(&mut self) {
        for asked in self.asked.drain(..) {
            self.listening.answer(&asked.event.id, false);
        }
    }
}

impl Running {
    fn has_cards(&self) -> bool {
        let door = matches!(self.door, Door::Closed | Door::Opening(_));
        door || !(self.asked.is_empty() && self.coming.is_empty() && self.saved.is_empty())
    }

    fn see_ports(&mut self, ports: Ports, waker: &worker::Waker) {
        let blocked = ports.blocked;
        self.ports = ports;
        if matches!(self.door, Door::Left | Door::Opening(_) | Door::Looking(_)) {
            return;
        }
        self.door = match (blocked, firewall::here()) {
            (Some(true), Some(_)) => Door::Closed,
            // It cannot know it, and Windows tells which rules there are.
            (None, Some(firewall::Firewall::Windows)) => {
                let ports = self.ports.clone();
                Door::Looking(worker::spawn("firewall", waker.clone(), move |out, _| {
                    out.send(firewall::is_open(&ports.tcp, &ports.udp));
                }))
            }
            _ => Door::Open,
        };
    }

    /// What came of it. Why it was not opened, if it was not.
    fn look_at_door(&mut self) -> Option<String> {
        match &self.door {
            Door::Looking(job) => {
                if let Some(open) = job.drain().pop() {
                    self.door = if open { Door::Open } else { Door::Closed };
                }
                None
            }
            Door::Opening(job) => match job.drain().pop()? {
                Ok(()) => {
                    self.door = Door::Open;
                    None
                }
                Err(why) => {
                    self.door = Door::Closed;
                    Some(why)
                }
            },
            _ => None,
        }
    }

    /// Where its program is, for the rules of Windows.
    fn program(&self) -> Option<PathBuf> {
        let name = self.plugin.manifest.command.first()?;
        let path = self.plugin.dir.join(name);
        let path = if path.extension().is_none() {
            path.with_extension("exe")
        } else {
            path
        };
        path.is_file().then_some(path)
    }

    fn ui_door(&mut self, ui: &mut egui::Ui, who: &str, waker: &worker::Waker) {
        let t = theme::current(ui.ctx());
        let small = fonts::size(ui.ctx(), 11.5);
        ui.label(RichText::new(who).size(small).color(t.text_muted));
        ui.label(RichText::new(tr("The firewall stops the other devices")).strong());
        ui.label(tr(
            "Nothing can reach this computer until it lets them in. Only those of your own network, and only for this.",
        ));
        if matches!(self.door, Door::Opening(_)) {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Waiting for the administrator's permission…")).size(small));
            });
            return;
        }
        ui.horizontal(|ui| {
            if Button::new(tr("Let Them In")).show(ui).clicked()
                && let Some(wall) = firewall::here()
            {
                let (ports, program) = (self.ports.clone(), self.program());
                self.door = Door::Opening(worker::spawn("firewall", waker.clone(), move |out, _| {
                    out.send(firewall::open(wall, &ports.tcp, &ports.udp, program.as_deref()));
                }));
            }
            let no = Button::new(tr("Not Now")).variant(ButtonVariant::Secondary);
            if no.show(ui).clicked() {
                self.door = Door::Left;
            }
        });
    }
}

#[derive(Default)]
pub struct Listeners {
    running: Vec<Running>,
    /// Those that start with Ferret were started.
    begun: bool,
}

impl Listeners {
    pub fn is_running(&self, plugin: &str, listener: &str) -> bool {
        self.running.iter().any(|r| r.is(plugin, listener))
    }

    /// It is on, and has said what it does.
    pub fn is_ready(&self, plugin: &str, listener: &str) -> bool {
        let mut all = self.running.iter();
        all.any(|r| r.is(plugin, listener) && !r.status.is_empty())
    }

    /// Ends them when Ferret closes, each with a moment to finish.
    pub fn end(&mut self) {
        let ends: Vec<_> = std::mem::take(&mut self.running)
            .into_iter()
            .map(|mut r| {
                r.refuse_all();
                std::thread::spawn(move || r.listening.finish(Duration::from_millis(700)))
            })
            .collect();
        for end in ends {
            let _ = end.join();
        }
    }
}

/// How one that starts with Ferret is written in the settings.
pub fn saved_as(plugin: &str, listener: &str) -> String {
    format!("{plugin}/{listener}")
}

impl App {
    /// Where what a plugin gets or exports is saved.
    pub(crate) fn downloads_dir(&self) -> Option<PathBuf> {
        if self.suppress_window_spawn {
            return self.config_dir.clone();
        }
        dirs::download_dir().or_else(dirs::home_dir)
    }

    /// Starts a listener, once its plugin has an answer about its permissions.
    pub fn start_listener(&mut self, plugin: &str, listener: &str) {
        let Some(plugin) = self.enabled_plugins().find(|p| p.manifest.id == plugin).cloned() else {
            return;
        };
        let id = &plugin.manifest.id;
        if self.listeners.is_running(id, listener) {
            return;
        }
        if self.needs_consent(&plugin) {
            // The question would be under the settings.
            self.settings_open = false;
            self.plugin_consent = Some(Pending {
                listener: Some(listener.to_owned()),
                ..Pending::new(id, "", Vec::new())
            });
            return;
        }
        match self.listen(&plugin, listener) {
            Ok(true) => {}
            Ok(false) => {
                self.toasts
                    .info(tr("It is already running in another window of Ferret."));
            }
            Err(e) => self.listener_failed(&plugin.manifest.name, e),
        }
    }

    fn listener_failed(&mut self, name: &str, why: String) {
        self.toasts.add(
            Toast::new(ToastKind::Error, name.to_owned())
                .description(why)
                .duration(10.0),
        );
    }

    /// False when another window of Ferret has it.
    fn listen(&mut self, plugin: &Plugin, listener: &str) -> Result<bool, String> {
        let Some(def) = plugin.manifest.listeners.iter().find(|l| l.id == listener) else {
            return Ok(true);
        };
        let only = match self.only_one(&plugin.manifest.id, listener) {
            Ok(only) => only,
            Err(()) => return Ok(false),
        };
        let downloads = self.downloads_dir();
        let (tell, heard) = crossbeam_channel::unbounded();
        let waker = self.waker.clone();
        let listening = plugin
            .listen(listener, downloads.as_deref(), move |happened| {
                let _ = tell.send(happened);
                waker();
            })
            .map_err(|e| e.to_string())?;
        self.listeners.running.push(Running {
            plugin: plugin.clone(),
            listener: def.clone(),
            status: String::new(),
            listening,
            heard,
            asked: Vec::new(),
            coming: Vec::new(),
            saved: Vec::new(),
            ports: Ports::default(),
            door: Door::Open,
            notice: None,
            _only: only,
        });
        Ok(true)
    }

    /// Each window is a program of its own, and only one of them can listen.
    fn only_one(&self, plugin: &str, listener: &str) -> Result<Option<File>, ()> {
        let Some(dir) = self.config_dir.as_ref().map(|d| d.join("listeners")) else {
            return Ok(None);
        };
        let open = std::fs::create_dir_all(&dir).and_then(|()| {
            let name = dir.join(format!("{plugin}.{listener}.lock"));
            OpenOptions::new().create(true).truncate(false).write(true).open(name)
        });
        match open {
            Ok(file) => match file.try_lock() {
                Ok(()) => Ok(Some(file)),
                Err(std::fs::TryLockError::WouldBlock) => Err(()),
                Err(std::fs::TryLockError::Error(e)) => {
                    log::warn!("cannot lock {}: {e}", dir.display());
                    Ok(None)
                }
            },
            Err(e) => {
                log::warn!("cannot lock in {}: {e}", dir.display());
                Ok(None)
            }
        }
    }

    /// What can be started or stopped now, for the command palette.
    pub(crate) fn listener_commands(&self) -> Vec<(String, Command)> {
        let mut commands = Vec::new();
        for p in self.enabled_plugins() {
            for l in &p.manifest.listeners {
                let title = l.title_in(&p.language);
                let (plugin, listener) = (p.manifest.id.clone(), l.id.clone());
                commands.push(if self.listeners.is_running(&plugin, &listener) {
                    let label = trf!("Stop {title}", title = title);
                    (label, Command::StopListener { plugin, listener })
                } else {
                    let label = trf!("Start {title}", title = title);
                    (label, Command::StartListener { plugin, listener })
                });
            }
        }
        commands
    }

    pub fn stop_listener(&mut self, plugin: &str, listener: &str) {
        if let Some(i) = self.listeners.running.iter().position(|r| r.is(plugin, listener)) {
            let mut running = self.listeners.running.remove(i);
            running.refuse_all();
            running.listening.stop();
        }
    }

    /// Those that the user wants from the beginning, if nothing has to be asked first.
    pub fn start_chosen_listeners(&mut self) {
        for chosen in self.settings.plugin_listeners.clone() {
            let Some((id, listener)) = chosen.split_once('/') else {
                continue;
            };
            let plugin = self.enabled_plugins().find(|p| p.manifest.id == id).cloned();
            let Some(plugin) = plugin.filter(|p| !self.needs_consent(p)) else {
                continue;
            };
            if self.listeners.is_running(id, listener) {
                continue;
            }
            if let Err(e) = self.listen(&plugin, listener) {
                self.listener_failed(&plugin.manifest.name, e);
            }
        }
    }

    pub(crate) fn poll_listeners(&mut self, ctx: &egui::Context) {
        if !std::mem::replace(&mut self.listeners.begun, true) {
            self.start_chosen_listeners();
        }
        // One that is not enabled any more, or that may do other things now, does not go on.
        let gone = |r: &Running| {
            let id = &r.plugin.manifest.id;
            let now = self.enabled_plugins().find(|p| p.manifest.id == *id);
            !now.is_some_and(|p| {
                p.policy == r.plugin.policy && p.manifest == r.plugin.manifest && p.dir == r.plugin.dir
            })
        };
        let gone: Vec<bool> = self.listeners.running.iter().map(gone).collect();
        let mut kept = Vec::new();
        for (mut running, gone) in std::mem::take(&mut self.listeners.running).into_iter().zip(gone) {
            if gone {
                let title = running.title().to_owned();
                self.toasts.info(trf!("{title}: stopped", title = title));
                running.refuse_all();
                running.listening.stop();
            } else if self.hear(ctx, &mut running) {
                kept.push(running);
            }
        }
        self.listeners.running = kept;
    }

    /// What a listener has said. False when it is over.
    fn hear(&mut self, ctx: &egui::Context, running: &mut Running) -> bool {
        while let Ok(happened) = running.heard.try_recv() {
            match happened {
                Happened::Status(text) => running.status = text,
                Happened::Withdrawn(id) => {
                    running.asked.retain(|a| a.event.id != id);
                    running.coming.retain(|c| c.id != id);
                }
                Happened::Ports(ports) => {
                    running.see_ports(ports, &self.waker);
                }
                Happened::Event(event) if event.ask => {
                    if running.asked.len() >= MOST_ASKED || running.asked.iter().any(|a| a.event.id == event.id) {
                        running.listening.answer(&event.id, false);
                        continue;
                    }
                    let wait = event.expires_secs.unwrap_or(USUAL_WAIT).clamp(5, 600);
                    let since = Instant::now();
                    running.asked.push(Asked {
                        event,
                        since,
                        until: since + Duration::from_secs(wait),
                    });
                    if !ctx.input(|i| i.focused) {
                        let attention = egui::UserAttentionType::Informational;
                        ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(attention));
                    }
                }
                Happened::Event(event) if event.progress.is_some() => {
                    let full = running.coming.len() >= MOST_ASKED;
                    match running.coming.iter_mut().find(|c| c.id == event.id) {
                        Some(before) => *before = event,
                        None if !full => running.coming.push(event),
                        None => {}
                    }
                }
                Happened::Event(event) if event.saved.is_some() => {
                    running.coming.retain(|c| c.id != event.id);
                    let downloads = self.downloads_dir();
                    // Only what is where it was let to write.
                    let inside = |p: &PathBuf| {
                        let up = p.components().any(|c| c == std::path::Component::ParentDir);
                        !up && downloads.as_ref().is_some_and(|d| p.starts_with(d) && p != d)
                    };
                    if let Some(path) = event.saved.clone().filter(inside) {
                        if running.saved.len() >= MOST_ASKED {
                            running.saved.remove(0);
                        }
                        running.saved.push((event, Instant::now() + SAVED, path));
                    }
                }
                Happened::Event(event) => {
                    running.coming.retain(|c| c.id != event.id);
                    // The last one replaces the one before: many would cover the window.
                    if let Some(before) = running.notice.take() {
                        self.toasts.dismiss(before);
                    }
                    let title = if event.title.is_empty() {
                        running.title()
                    } else {
                        &event.title
                    };
                    let toast = Toast::new(ToastKind::Info, title.to_owned()).description(event.text);
                    running.notice = Some(self.toasts.add(toast));
                }
                Happened::Ended(why) => {
                    let title = running.title().to_owned();
                    match why {
                        Some(why) => self.listener_failed(&title, why),
                        None => {
                            self.toasts.info(trf!("{title}: stopped", title = title));
                        }
                    }
                    return false;
                }
            }
        }
        let now = Instant::now();
        let listening = &running.listening;
        running.asked.retain(|a| {
            let waits = a.until > now;
            if !waits {
                listening.answer(&a.event.id, false);
            }
            waits
        });
        running.saved.retain(|s| s.1 > now);
        if let Some(why) = running.look_at_door() {
            self.listener_failed(running.title(), why);
        }
        true
    }

    /// What the listeners ask about. Nothing here is chosen beforehand.
    pub(crate) fn ui_listener_asks(&mut self, ctx: &egui::Context) -> Vec<Command> {
        let mut commands = Vec::new();
        if !self.listeners.running.iter().any(Running::has_cards) {
            return commands;
        }
        let waker = self.waker.clone();
        ctx.request_repaint_after(Duration::from_millis(250));
        let height = (ctx.content_rect().height() - 160.0).max(160.0);
        egui::Window::new("listener-asks")
            .id(egui::Id::unique("ferret-listener-asks"))
            .frame(crisol::dialog_frame(ctx))
            .order(egui::Order::Foreground)
            .title_bar(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_TOP, [-16.0, 56.0])
            .show(ctx, |ui| {
                ui.set_width(330.0_f32.min(ctx.content_rect().width() - 72.0));
                let area = egui::ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height);
                area.show(ui, |ui| {
                    let mut first = true;
                    for running in &mut self.listeners.running {
                        let who = format!("{} · {}", running.plugin.manifest.name, running.title());
                        if matches!(running.door, Door::Closed | Door::Opening(_)) {
                            if !std::mem::take(&mut first) {
                                ui.separator();
                            }
                            ui.push_id((&who, "door"), |ui| running.ui_door(ui, &who, &waker));
                        }
                        let mut stopped = None;
                        for event in &running.coming {
                            if !std::mem::take(&mut first) {
                                ui.separator();
                            }
                            ui.push_id((&who, "coming", &event.id), |ui| {
                                if ui_coming(ui, event) {
                                    stopped = Some(event.id.clone());
                                }
                            });
                        }
                        if let Some(id) = stopped {
                            running.listening.answer(&id, false);
                            running.coming.retain(|c| c.id != id);
                        }
                        let mut seen = None;
                        for (i, (event, _, path)) in running.saved.iter().enumerate() {
                            if !std::mem::take(&mut first) {
                                ui.separator();
                            }
                            ui.push_id((&who, "saved", &event.id), |ui| {
                                if let Some(show) = ui_saved(ui, event) {
                                    seen = Some(i);
                                    commands.extend(show.then(|| Command::Reveal(path.clone())));
                                }
                            });
                        }
                        if let Some(i) = seen {
                            running.saved.remove(i);
                        }
                        let mut answered = None;
                        for asked in &running.asked {
                            if !std::mem::take(&mut first) {
                                ui.separator();
                            }
                            ui.push_id((&who, &asked.event.id), |ui| {
                                if let Some(yes) = ui_ask(ui, &who, asked) {
                                    answered = Some((asked.event.id.clone(), yes));
                                }
                            });
                        }
                        if let Some((id, yes)) = answered {
                            running.listening.answer(&id, yes);
                            running.asked.retain(|a| a.event.id != id);
                        }
                    }
                });
            });
        commands
    }

    /// The ones that run, at the end of the status bar: a click on the cross stops one.
    pub(crate) fn ui_listener_pills(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let t = theme::current(ui.ctx());
        for running in &self.listeners.running {
            let title = running.title();
            let small = fonts::size(ui.ctx(), 11.0);
            egui::Frame::new()
                .fill(t.accent.gamma_multiply(0.16))
                .corner_radius(9.0)
                .inner_margin(egui::Margin::symmetric(7, 0))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    // From right to left, as the end of the bar.
                    let (rect, stop) = ui.allocate_exact_size(vec2(14.0, 16.0), Sense::click());
                    let label = trf!("Stop {title}", title = title);
                    stop.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                    let color = if stop.hovered() || stop.has_focus() {
                        t.danger
                    } else {
                        t.text_muted
                    };
                    self.icons.paint(ui, "x", rect.center(), 11.0, color);
                    if stop.on_hover_text(label).clicked() {
                        commands.push(Command::StopListener {
                            plugin: running.plugin.manifest.id.clone(),
                            listener: running.listener.id.clone(),
                        });
                    }
                    let text = RichText::new(title).size(small).color(t.text);
                    let shown = ui.add(egui::Label::new(text).truncate());
                    let icon = menu_icon(running.listener.icon.as_deref());
                    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 16.0), Sense::hover());
                    self.icons.paint(ui, icon, rect.center(), 11.0, t.accent);
                    let name = &running.plugin.manifest.name;
                    let tip = if running.status.is_empty() {
                        tr("It is running")
                    } else {
                        &running.status
                    };
                    shown.on_hover_text(format!("{name}\n{tip}"));
                });
        }
        commands
    }

    /// The listeners of a plugin in its card of the settings.
    pub(crate) fn ui_plugin_listeners(&mut self, ui: &mut egui::Ui, plugin: &Plugin) {
        let id = &plugin.manifest.id;
        let t = theme::current(ui.ctx());
        let small = fonts::size(ui.ctx(), 11.5);
        for def in &plugin.manifest.listeners {
            let title = def.title_in(&plugin.language);
            let running = self.listeners.running.iter().find(|r| r.is(id, &def.id));
            let status = running.map(|r| r.status.clone());
            ui.push_id(("listener", &def.id), |ui| {
                ui.horizontal_wrapped(|ui| {
                    let (label, variant) = if status.is_some() {
                        (trf!("Stop {title}", title = title), ButtonVariant::Secondary)
                    } else {
                        (trf!("Start {title}", title = title), ButtonVariant::Primary)
                    };
                    if Button::new(&label).variant(variant).size(Size::Sm).show(ui).clicked() {
                        if status.is_some() {
                            self.stop_listener(id, &def.id);
                        } else {
                            self.start_listener(id, &def.id);
                        }
                    }
                    let saved = saved_as(id, &def.id);
                    let mut always = self.settings.plugin_listeners.contains(&saved);
                    if ui.checkbox(&mut always, tr("Start with Ferret")).changed() {
                        self.settings.plugin_listeners.retain(|s| *s != saved);
                        if always {
                            self.settings.plugin_listeners.push(saved);
                        }
                        self.save_settings();
                    }
                });
                let about = match &status {
                    Some(status) if !status.is_empty() => status,
                    _ => def.description_in(&plugin.language),
                };
                if !about.is_empty() {
                    ui.label(RichText::new(about).size(small).color(t.text_muted));
                }
            });
        }
    }
}

/// A question, with who makes it. The answer, when there is one.
fn ui_ask(ui: &mut egui::Ui, who: &str, asked: &Asked) -> Option<bool> {
    let t = theme::current(ui.ctx());
    let small = fonts::size(ui.ctx(), 11.5);
    ui.label(RichText::new(who).size(small).color(t.text_muted));
    if !asked.event.title.is_empty() {
        ui.label(RichText::new(&asked.event.title).strong());
    }
    if !asked.event.text.is_empty() {
        ui.label(&asked.event.text);
    }
    let mut answer = None;
    ui.horizontal(|ui| {
        let settled = asked.since.elapsed() >= SETTLE;
        if Button::new(tr("Accept")).enabled(settled).show(ui).clicked() {
            answer = Some(true);
        }
        let no = Button::new(tr("Decline")).variant(ButtonVariant::Secondary);
        if no.show(ui).clicked() {
            answer = Some(false);
        }
        let left = asked.until.saturating_duration_since(Instant::now()).as_secs() + 1;
        let color: Color32 = if left <= 10 { t.warning } else { t.text_muted };
        ui.label(RichText::new(trf!("{n} s left", n = left)).size(small).color(color));
    });
    answer
}

/// Something that is coming. True when the user does not want it any more.
fn ui_coming(ui: &mut egui::Ui, event: &Event) -> bool {
    let t = theme::current(ui.ctx());
    let small = fonts::size(ui.ctx(), 11.5);
    ui.label(RichText::new(&event.title).strong());
    let done = event.progress.unwrap_or_default();
    ui.add(egui::ProgressBar::new(done).show_percentage());
    ui.add(egui::Label::new(RichText::new(&event.text).size(small).color(t.text_muted)).truncate());
    let stop = Button::new(tr("Cancel")).variant(ButtonVariant::Secondary);
    stop.show(ui).clicked()
}

/// Something that was saved. True to go to it, false to forget it.
fn ui_saved(ui: &mut egui::Ui, event: &Event) -> Option<bool> {
    ui.label(RichText::new(&event.title).strong());
    ui.label(&event.text);
    ui.horizontal(|ui| {
        if Button::new(tr("Show in Folder")).show(ui).clicked() {
            return Some(true);
        }
        let close = Button::new(tr("Close")).variant(ButtonVariant::Secondary);
        close.show(ui).clicked().then_some(false)
    })
    .inner
}
