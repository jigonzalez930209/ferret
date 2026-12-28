//! Another name for a USB stick or a card, and the dialog to format it.
use std::path::PathBuf;

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::drive_tools::{self, FileSystem, Target};
use ferret_core::format;
use ferret_core::i18n::tr;
use ferret_core::places::Volume;
use ferret_core::trf;
use ferret_core::worker::{self, Job};

use crate::app::App;
use crate::button::Button;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Rename,
    Format,
}

pub enum Msg {
    /// What the drive is, and how it can be formatted here.
    Looked(Result<(Target, Vec<FileSystem>), String>),
    /// Whether it went on, if the system asked by its own.
    Done(Result<bool, String>),
}

/// The open dialog.
pub struct DriveTool {
    pub task: Task,
    pub volume: Volume,
    /// The drive that is going to change: another one in its place is refused.
    pub target: Option<Target>,
    pub kinds: Vec<FileSystem>,
    pub kind: FileSystem,
    pub label: String,
    /// The name of the drive, written by the user.
    pub typed: String,
    pub error: Option<String>,
    job: Option<Job<Msg>>,
    working: bool,
}

impl DriveTool {
    /// What has to be written before formatting.
    pub fn word(&self) -> String {
        let Some(target) = &self.target else {
            return String::new();
        };
        match target.label.trim() {
            "" => target.device.trim_start_matches("/dev/").to_owned(),
            label => label.to_owned(),
        }
    }

    fn label_problem(&self) -> Option<String> {
        let kind = match (self.task, &self.target) {
            (Task::Format, _) => Some(self.kind),
            (Task::Rename, Some(target)) => FileSystem::from_id(&target.fs_type),
            (Task::Rename, None) => None,
        };
        kind.and_then(|k| k.name_problem(self.label.trim()))
    }

    /// Whether the button works.
    pub fn ready(&self) -> bool {
        let Some(target) = &self.target else { return false };
        if self.working || self.job.is_some() {
            return false;
        }
        match self.task {
            Task::Rename => self.label.trim() != target.label && self.label_problem().is_none(),
            Task::Format => {
                let kind = drive_tools::OWN_WINDOW || self.kinds.contains(&self.kind) && self.label_problem().is_none();
                kind && self.typed.trim() == self.word()
            }
        }
    }
}

impl App {
    pub(crate) fn open_drive_tool(&mut self, task: Task, mount: &PathBuf) {
        let Some(volume) = self.volumes.iter().find(|v| v.mount == *mount).cloned() else {
            return;
        };
        let seen = volume.clone();
        let job = worker::spawn("drive-look", self.waker.clone(), move |out, _| {
            out.send(Msg::Looked(
                drive_tools::target(&seen).map(|t| (t, drive_tools::can_format())),
            ));
        });
        self.drive_tool = Some(DriveTool {
            task,
            volume,
            target: None,
            kinds: Vec::new(),
            kind: FileSystem::default(),
            label: String::new(),
            typed: String::new(),
            error: None,
            job: Some(job),
            working: false,
        });
    }

    /// Does what the open dialog says.
    pub fn apply_drive_tool(&mut self) {
        let Some(tool) = self.drive_tool.as_mut().filter(|t| t.ready()) else {
            return;
        };
        let Some(target) = tool.target.clone() else { return };
        let (task, kind, label) = (tool.task, tool.kind, tool.label.trim().to_owned());
        tool.error = None;
        tool.working = true;
        let mount = tool.volume.mount.clone();
        self.leave_mount(&mount);
        if self.suppress_window_spawn {
            return;
        }
        let waker = self.waker.clone();
        if let Some(tool) = &mut self.drive_tool {
            tool.job = Some(worker::spawn("drive-change", waker, move |out, _| {
                let done = match task {
                    Task::Rename => drive_tools::rename(&target, &label).map(|()| true),
                    Task::Format => drive_tools::format(&target, kind, &label),
                };
                out.send(Msg::Done(done));
            }));
        }
    }

    pub(crate) fn poll_drive_tool(&mut self) {
        let Some(tool) = &mut self.drive_tool else { return };
        let Some(msg) = tool.job.as_ref().and_then(|j| j.drain().into_iter().next()) else {
            return;
        };
        tool.job = None;
        tool.working = false;
        match msg {
            Msg::Looked(Ok((target, kinds))) => tool.looked(target, kinds),
            Msg::Looked(Err(e)) => tool.error = Some(e),
            Msg::Done(Err(e)) => {
                tool.error = Some(e);
                self.refresh_volumes();
            }
            Msg::Done(Ok(went_on)) => {
                let said = match tool.task {
                    Task::Rename => trf!("The drive is now {name}", name = tool.label.trim()),
                    Task::Format => trf!("{name} is formatted", name = tool.volume.label),
                };
                self.drive_tool = None;
                if went_on {
                    self.toasts.success(said);
                }
                self.device_info = None;
                self.refresh_volumes();
            }
        }
    }

    pub(crate) fn ui_drive_tool(&mut self, ctx: &egui::Context) {
        let Some(tool) = &mut self.drive_tool else { return };
        let t = theme::current(ctx);
        let (mut open, mut go, mut close) = (true, false, false);
        let formatting = tool.task == Task::Format;
        let title = if formatting {
            trf!("Format {name}", name = tool.volume.label)
        } else {
            trf!("Rename {name}", name = tool.volume.label)
        };
        Dialog::new("ferret-drive-tool", &title, &mut open)
            .close(tr("Close"))
            .width(460.0)
            .show(ctx, |ui| {
                if let Some(target) = &tool.target {
                    let size = format::size(target.size);
                    let what = [target.model.as_str(), &size, &target.fs_type, &target.device];
                    let what: Vec<&str> = what.into_iter().filter(|w| !w.is_empty()).collect();
                    ui.label(RichText::new(what.join(" · ")).color(t.text_muted));
                    ui.add_space(6.0);
                } else if tool.error.is_none() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Looking at the drive…"));
                    });
                }
                if tool.target.is_some() {
                    let used = tool.volume.total.saturating_sub(tool.volume.free);
                    ui.add_enabled_ui(!tool.working, |ui| {
                        if formatting {
                            let text = if tool.volume.unmounted {
                                tr("Everything on this drive will be deleted. It cannot be undone.").to_owned()
                            } else {
                                trf!(
                                    "Everything on this drive will be deleted: {used}. It cannot be undone.",
                                    used = format::size(used)
                                )
                            };
                            ui.label(RichText::new(text).color(t.danger));
                            ui.add_space(6.0);
                        }
                        if formatting && !drive_tools::OWN_WINDOW {
                            for kind in &tool.kinds {
                                ui.radio_value(&mut tool.kind, *kind, kind.name())
                                    .on_hover_text(kind.about());
                            }
                            ui.label(RichText::new(tool.kind.about()).color(t.text_muted));
                            ui.add_space(6.0);
                        }
                        if !(formatting && drive_tools::OWN_WINDOW) {
                            ui.horizontal(|ui| {
                                let label = ui.label(tr("Name"));
                                ui.add(crate::fonts::field(&mut tool.label).desired_width(220.0))
                                    .labelled_by(label.id);
                            });
                            if let Some(why) = tool.label_problem() {
                                ui.label(RichText::new(why).color(t.danger));
                            }
                        }
                        if formatting {
                            ui.add_space(6.0);
                            let label = ui.label(trf!("To go on, write {word}", word = tool.word()));
                            ui.add(crate::fonts::field(&mut tool.typed).desired_width(220.0))
                                .labelled_by(label.id);
                            if drive_tools::OWN_WINDOW {
                                ui.label(
                                    RichText::new(tr("Windows then opens its own window to choose how."))
                                        .color(t.text_muted),
                                );
                            }
                        }
                    });
                }
                if tool.working {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Do not take the drive out…"));
                    });
                }
                if let Some(e) = &tool.error {
                    ui.label(RichText::new(e).color(t.danger));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let (text, variant) = if formatting {
                        (tr("Delete all and format"), ButtonVariant::Destructive)
                    } else {
                        (tr("Rename"), ButtonVariant::Primary)
                    };
                    let ready = tool.ready();
                    ui.add_enabled_ui(ready, |ui| {
                        go = Button::new(text).variant(variant).show(ui).clicked();
                    });
                    if !tool.working {
                        close = Button::new(tr("Cancel"))
                            .variant(ButtonVariant::Ghost)
                            .show(ui)
                            .clicked();
                    }
                });
            });
        // It goes on by itself: the dialog says how it ends.
        if (!open || close) && !tool.working {
            self.drive_tool = None;
        } else if go {
            self.apply_drive_tool();
        }
    }
}

impl DriveTool {
    /// The drive as it is.
    pub fn looked(&mut self, target: Target, kinds: Vec<FileSystem>) {
        self.job = None;
        self.label.clone_from(&target.label);
        let now = FileSystem::from_id(&target.fs_type).filter(|k| kinds.contains(k));
        self.kind = now.or(kinds.first().copied()).unwrap_or_default();
        if self.task == Task::Format && kinds.is_empty() && !drive_tools::OWN_WINDOW {
            self.error = Some(tr("This computer has no tools to format. Install exfatprogs or dosfstools.").into());
        }
        self.kinds = kinds;
        self.target = Some(target);
    }
}
