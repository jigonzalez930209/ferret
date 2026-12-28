//! Permissions, owner and dates of the selected files, all at once.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::PathBuf;

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::attributes::{self, Change, Msg};
use ferret_core::format;
use ferret_core::worker::{self, Job};

use crate::app::App;
use crate::button::Button;

/// The open dialog.
#[derive(Default)]
pub struct Attributes {
    pub paths: Vec<PathBuf>,
    pub change: Change,
    pub owner: String,
    pub group: String,
    pub modified: String,
    pub accessed: String,
    pub error: Option<String>,
    has_folders: bool,
    job: Option<Job<Msg>>,
    done: u64,
}

impl Attributes {
    /// The change as written, or what is wrong with it.
    pub fn read(&self) -> Result<Change, String> {
        let time = |text: &str| match text.trim() {
            "" => Ok(None),
            t => attributes::parse_time(t)
                .map(Some)
                .ok_or(trf!("\"{t}\" is not a date like 2026-12-31 18:00", t = t)),
        };
        let id = |text: &str, group: bool| match text.trim() {
            "" => Ok(None),
            t => attributes::find_id(t, group).map(Some).ok_or(trf!(
                "There is no {x} \"{t}\"",
                x = if group { tr("group") } else { tr("user") },
                t = t
            )),
        };
        Ok(Change {
            uid: id(&self.owner, false)?,
            gid: id(&self.group, true)?,
            modified: time(&self.modified)?,
            accessed: time(&self.accessed)?,
            ..self.change.clone()
        })
    }
}

impl App {
    pub(crate) fn open_attributes(&mut self) {
        let entries = self.tab().selected_entries();
        if entries.is_empty() {
            self.toasts.info(tr("Select the files to change first."));
            return;
        }
        let paths = entries.iter().map(|e| e.path.clone()).collect();
        let has_folders = entries.iter().any(|e| e.is_dir());
        self.attributes = Some(Attributes {
            paths,
            has_folders,
            ..Default::default()
        });
    }

    /// Does what the open dialog says.
    pub fn apply_attributes(&mut self) {
        let waker = self.waker.clone();
        let Some(state) = &mut self.attributes else { return };
        match state.read() {
            Err(e) => state.error = Some(e),
            Ok(change) if change.is_empty() => state.error = Some(tr("Nothing to change yet.").into()),
            Ok(change) => {
                state.error = None;
                let paths = state.paths.clone();
                state.job = Some(worker::spawn("attributes", waker, move |out, cancel| {
                    attributes::apply(&paths, &change, out, cancel);
                }));
            }
        }
    }

    pub(crate) fn poll_attributes(&mut self) {
        let Some(state) = &mut self.attributes else { return };
        let Some(job) = &state.job else { return };
        let mut finished = None;
        for msg in job.drain() {
            match msg {
                Msg::Progress(n) => state.done = n,
                Msg::Done { changed, errors } => finished = Some((changed, errors)),
            }
        }
        let Some((changed, errors)) = finished else { return };
        state.job = None;
        match errors.as_slice() {
            [] => {
                self.attributes = None;
                self.toasts
                    .success(trf!("Changed {items}", items = format::items(changed)));
            }
            [(path, first), rest @ ..] => {
                let more = if rest.is_empty() {
                    String::new()
                } else {
                    trf!(" and {n} more", n = rest.len())
                };
                state.error = Some(trf!(
                    "Changed {items}. Could not change {path}: {first}{more}",
                    items = format::items(changed),
                    path = path.display(),
                    first = first,
                    more = more
                ));
            }
        }
        self.reload_all();
    }

    pub(crate) fn ui_attributes(&mut self, ctx: &egui::Context) {
        let Some(state) = &mut self.attributes else { return };
        let t = theme::current(ctx);
        let mut open = true;
        let (mut go, mut close) = (false, false);
        Dialog::new("ferret-attributes", tr("Permissions and Dates"), &mut open)
            .close(tr("Close"))
            .width(500.0)
            .show(ctx, |ui| {
                ui.label(trf!(
                    "For {x}. What is not set stays as it is.",
                    x = format::items(state.paths.len() as u64)
                ));
                ui.add_space(6.0);
                let c = &mut state.change;
                if ferret_core::platform::FULL_PERMISSIONS {
                    egui::Grid::new("ferret-attributes-mode")
                        .num_columns(4)
                        .spacing([14.0, 4.0])
                        .show(ui, |ui| {
                            for h in ["", tr("Read"), tr("Write"), tr("Execute")] {
                                ui.label(RichText::new(h).color(t.text_muted));
                            }
                            ui.end_row();
                            for (who, shift) in [(tr("Owner"), 6u32), (tr("Group"), 3), (tr("Others"), 0)] {
                                ui.label(who);
                                for (bit, what) in [(4u32, "read"), (2, "write"), (1, "execute")] {
                                    let mask = bit << shift;
                                    let now = if c.set & mask != 0 {
                                        tr("Yes")
                                    } else if c.clear & mask != 0 {
                                        tr("No")
                                    } else {
                                        tr("Same")
                                    };
                                    let button = ui.add_sized([64.0, 24.0], egui::Button::new(now));
                                    button.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::Role::Button,
                                            true,
                                            trf!("{who} can {what}: {now}", who = who, what = what, now = now),
                                        )
                                    });
                                    if button.on_hover_text(tr("Same, yes or no")).clicked() {
                                        match now {
                                            n if n == tr("Same") => c.set |= mask,
                                            n if n == tr("Yes") => {
                                                c.set &= !mask;
                                                c.clear |= mask;
                                            }
                                            _ => c.clear &= !mask,
                                        }
                                    }
                                }
                                ui.end_row();
                            }
                        });
                    ui.horizontal(|ui| {
                        ui.label(tr("Owner"));
                        ui.add(
                            crate::fonts::field(&mut state.owner)
                                .hint_text(tr("Same"))
                                .desired_width(110.0),
                        );
                        ui.label(tr("Group"));
                        ui.add(
                            crate::fonts::field(&mut state.group)
                                .hint_text(tr("Same"))
                                .desired_width(110.0),
                        );
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.label(tr("Read-only"));
                        for (value, name) in [(None, tr("Same")), (Some(true), tr("Yes")), (Some(false), tr("No"))] {
                            ui.selectable_value(&mut c.read_only, value, name);
                        }
                    });
                }
                ui.add_space(6.0);
                for (label, text) in [
                    (tr("Modified"), &mut state.modified),
                    (tr("Opened"), &mut state.accessed),
                ] {
                    ui.horizontal(|ui| {
                        ui.add_sized([70.0, 24.0], egui::Label::new(label));
                        ui.add(
                            crate::fonts::field(text)
                                .hint_text(tr("Same, or 2026-12-31 18:00"))
                                .desired_width(200.0),
                        );
                        if ui.button(tr("Now")).clicked() {
                            *text = format::absolute(std::time::SystemTime::now())
                                .chars()
                                .take(16)
                                .collect();
                        }
                    });
                }
                if state.has_folders {
                    ui.checkbox(&mut c.recursive, tr("Also everything inside the folders"));
                }
                if let Some(e) = &state.error {
                    ui.label(RichText::new(e).color(t.danger));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let busy = state.job.is_some();
                    go = Button::new(tr("Change")).enabled(!busy).show(ui).clicked();
                    close = Button::new(tr("Cancel"))
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked();
                    if busy {
                        ui.label(trf!("{items} done…", items = format::items(state.done)));
                    }
                });
            });
        if go {
            self.apply_attributes();
        } else if close || !open {
            self.attributes = None;
        }
    }
}
