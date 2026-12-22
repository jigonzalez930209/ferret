//! The two folders of a split working together: comparing them, copying what is missing
//! to the other side, and moving through both at once.
use std::collections::BTreeMap;
use std::path::PathBuf;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText};
use crisol::theme;
use ferret_core::compare::{self, Diff, TreePlan};
use ferret_core::format;
use ferret_core::settings::ConflictPolicy;
use ferret_core::undo::Step;
use ferret_core::worker::{self, Job};

use crate::app::{App, OpDone, SidePane};
use crate::button::Button;
use crate::tab::{Location, Tab};

/// The differences found, by path, on both sides.
pub struct Compared {
    pub folders: [PathBuf; 2],
    pub marks: BTreeMap<PathBuf, Diff>,
}

/// The preview of copying to the other side.
pub struct SyncDialog {
    pub from: PathBuf,
    pub to: PathBuf,
    job: Option<Job<Result<TreePlan, String>>>,
    pub plan: Option<Result<TreePlan, String>>,
    pub trash_extra: bool,
}

/// Text and color of a mark, seen from its own side.
pub(crate) fn mark_look(diff: Diff, t: &theme::Theme) -> Option<(&'static str, Color32)> {
    Some(match diff {
        Diff::OnlyLeft => ("only here", t.accent),
        Diff::LeftNewer => ("newer", t.success),
        Diff::RightNewer => ("older", t.warning),
        Diff::SizeDiffers => ("different", t.warning),
        Diff::OnlyRight | Diff::Same => return None,
    })
}

fn flip(diff: Diff) -> Diff {
    match diff {
        Diff::OnlyLeft => Diff::OnlyRight,
        Diff::OnlyRight => Diff::OnlyLeft,
        Diff::LeftNewer => Diff::RightNewer,
        Diff::RightNewer => Diff::LeftNewer,
        same => same,
    }
}

impl App {
    /// Marks on both panes what differs. Asking again removes the marks.
    pub(crate) fn compare_panes(&mut self) {
        let Some(side) = &self.other else { return };
        let (Some(here), Some(there)) = (self.current_dir(), side.dir()) else {
            self.toasts.info("Show a folder on each side to compare them.");
            return;
        };
        if self
            .compared
            .as_ref()
            .is_some_and(|c| c.folders.contains(&here) && c.folders.contains(&there))
        {
            self.compared = None;
            return;
        }
        let mut marks = BTreeMap::new();
        let mut counts = [0u32; 4];
        for (name, diff) in compare::compare(&self.tab().entries, &side.tab().entries) {
            match diff {
                Diff::OnlyLeft => counts[0] += 1,
                Diff::OnlyRight => counts[1] += 1,
                Diff::Same => {}
                Diff::SizeDiffers => counts[3] += 1,
                _ => counts[2] += 1,
            }
            marks.insert(here.join(&name), diff);
            marks.insert(there.join(&name), flip(diff));
        }
        self.toasts.info(if counts == [0; 4] {
            "Both folders have the same files".to_owned()
        } else {
            format!(
                "{} only here, {} only there, {} newer on one side, {} with another size",
                counts[0], counts[1], counts[2], counts[3]
            )
        });
        self.compared = Some(Compared {
            folders: [here, there],
            marks,
        });
    }

    pub(crate) fn open_sync(&mut self) {
        let (Some(from), Some(to)) = (self.current_dir(), self.other.as_ref().and_then(SidePane::dir)) else {
            self.toasts
                .info("Split the window (F3) and show a folder on each side first.");
            return;
        };
        if from.starts_with(&to) || to.starts_with(&from) {
            self.toasts
                .info("One folder is inside the other: there is nothing to update.");
            return;
        }
        let (a, b) = (from.clone(), to.clone());
        let job = worker::spawn("compare", self.waker.clone(), move |out, cancel| {
            out.send(compare::tree(&a, &b, cancel).map_err(|e| e.to_string()));
        });
        self.sync = Some(SyncDialog {
            from,
            to,
            job: Some(job),
            plan: None,
            trash_extra: false,
        });
    }

    pub(crate) fn poll_sync(&mut self) {
        if let Some(sync) = &mut self.sync
            && let Some(job) = &sync.job
            && let Some(plan) = job.drain().pop()
        {
            sync.plan = Some(plan);
            sync.job = None;
        }
    }

    pub(crate) fn ui_sync(&mut self, ctx: &egui::Context) {
        let Some(sync) = &mut self.sync else { return };
        let t = theme::current(ctx);
        let mut open = true;
        let (mut go, mut cancel) = (false, false);
        Dialog::new("ferret-sync", "Update Other Side", &mut open)
            .width(560.0)
            .show(ctx, |ui| {
                ui.label(format!("From  {}", sync.from.display()));
                ui.label(format!("To      {}", sync.to.display()));
                ui.add_space(6.0);
                match &sync.plan {
                    None => {
                        ui.label(RichText::new("Comparing both folders…").color(t.text_muted));
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(t.danger));
                    }
                    Some(Ok(plan)) => {
                        ui.label(if plan.copy.is_empty() {
                            "Nothing is missing or older there.".to_owned()
                        } else {
                            format!(
                                "{} to copy ({}): missing or older there.",
                                format::items(plan.copy.len() as u64),
                                format::size(plan.bytes)
                            )
                        });
                        list(ui, "sync-copy", &plan.copy);
                        if !plan.newer_there.is_empty() {
                            ui.label(format!(
                                "{} newer or different there stay as they are.",
                                format::items(plan.newer_there.len() as u64)
                            ));
                            list(ui, "sync-newer", &plan.newer_there);
                        }
                        if !plan.extra.is_empty() {
                            ui.checkbox(
                                &mut sync.trash_extra,
                                format!(
                                    "Also move to the trash {} that exist only there",
                                    format::items(plan.extra.len() as u64)
                                ),
                            );
                            list(ui, "sync-extra", &plan.extra);
                        }
                    }
                }
                ui.add_space(6.0);
                let work = matches!(&sync.plan, Some(Ok(p)) if !p.copy.is_empty() || (sync.trash_extra && !p.extra.is_empty()));
                ui.horizontal(|ui| {
                    go = Button::new("Update").enabled(work).show(ui).clicked();
                    cancel = Button::new("Cancel").variant(ButtonVariant::Ghost).show(ui).clicked();
                });
            });
        if go {
            self.run_sync();
        } else if cancel || !open {
            self.sync = None;
        }
    }

    /// Does what the open preview shows.
    pub fn run_sync(&mut self) {
        let Some(SyncDialog {
            from,
            to,
            plan: Some(Ok(plan)),
            trash_extra,
            ..
        }) = self.sync.take()
        else {
            return;
        };
        self.compared = None;
        if !plan.copy.is_empty() {
            let sources = plan.roots().iter().map(|r| from.join(r)).collect();
            self.start_copy_with(
                ferret_copy::Op::Copy,
                sources,
                to.clone(),
                ConflictPolicy::OverwriteIfNewer,
            );
        }
        if trash_extra && !plan.extra.is_empty() {
            let paths: Vec<PathBuf> = plan.extra.iter().map(|e| to.join(e)).collect();
            self.run_op(move || OpDone {
                undo: Some(Step::Trash {
                    paths: paths.clone(),
                    at: crate::undo_ui::unix_now() as i64,
                }),
                result: ferret_core::ops::trash(&paths)
                    .map(|()| format!("Moved {} to the trash", format::items(paths.len() as u64)))
                    .map_err(|e| e.to_string()),
                select: None,
                rename: false,
            });
        }
    }

    /// Shows `dir` on the other side, splitting the window if needed.
    pub(crate) fn open_in_other(&mut self, dir: PathBuf) {
        let view = self.settings.view_for(&dir);
        match &mut self.other {
            Some(side) => {
                let i = side.active.min(side.tabs.len().saturating_sub(1));
                if let Some(tab) = side.tabs.get_mut(i) {
                    tab.view = view;
                    tab.go(Location::Dir(dir), true);
                }
            }
            None => self.other = Some(SidePane::new(Location::Dir(dir), view)),
        }
        self.reload_all();
        self.sync_session_state();
        self.save_settings();
    }

    /// Sends a tab to the other pane, which opens if the window was not split.
    pub(crate) fn move_tab_to_other(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if self.tabs.len() == 1 {
            self.toasts.info("This side needs at least one tab.");
            return;
        }
        let tab: Tab = self.tabs.remove(i);
        if self.active > i || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        match &mut self.other {
            Some(side) => {
                side.tabs.push(tab);
                side.active = side.tabs.len() - 1;
            }
            None => {
                self.other = Some(SidePane {
                    tabs: vec![tab],
                    active: 0,
                    closed_tabs: Vec::new(),
                });
            }
        }
        self.reload_all();
        self.sync_session_state();
        self.save_settings();
    }

    /// With synchronized panes, the other one takes the same step: into the folder of the
    /// same name, or up.
    pub(crate) fn follow_in_other(&mut self, to: &Location) {
        if !self.settings.sync_panes || self.drawing_other {
            return;
        }
        let (Some(from), Some(to), Some(side)) = (self.current_dir(), to.dir(), &self.other) else {
            return;
        };
        let Some(there) = side.dir() else { return };
        let target = if let Ok(rest) = to.strip_prefix(&from) {
            there.join(rest)
        } else if let Ok(rest) = from.strip_prefix(to) {
            match there.ancestors().nth(rest.components().count()) {
                Some(up) => up.to_path_buf(),
                None => return,
            }
        } else {
            return;
        };
        if target != there && target.is_dir() {
            self.open_in_other(target);
        }
    }
}

fn list(ui: &mut egui::Ui, id: &str, paths: &[PathBuf]) {
    let t = theme::current(ui.ctx());
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(110.0)
        .show(ui, |ui| {
            for path in paths.iter().take(200) {
                ui.label(
                    RichText::new(path.display().to_string())
                        .font(crate::fonts::monospace(ui.ctx(), 11.5))
                        .color(t.text_muted),
                );
            }
            if paths.len() > 200 {
                ui.label(RichText::new(format!("… and {} more", paths.len() - 200)).color(t.text_muted));
            }
        });
}
