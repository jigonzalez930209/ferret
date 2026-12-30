//! Undo and redo of file operations (`Ctrl+Z` / `Ctrl+Shift+Z`), the Undo button of the
//! toasts, the history window, and the files and folders remembered for Recent.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::{Path, PathBuf};

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::undo::Step;
use ferret_core::worker;

use crate::app::App;
use crate::button::Button;
use crate::commands::Command;
use crate::sheet::{self, Sheet, footer, note};

/// A step taken back (or done again) on a worker.
pub struct Undone {
    step: Step,
    redo: bool,
    result: Result<(), String>,
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A step as a stop of the line of the history. The undone ones are hollow.
fn history_row(app: &mut App, ui: &mut egui::Ui, step: &Step, undone: bool, next: bool, line: (bool, bool)) {
    let t = theme::current(ui.ctx());
    let s = sheet::scale(ui.ctx());
    let (icon, color) = match step {
        Step::Rename { .. } => ("pencil", t.accent),
        Step::Move { .. } => ("folder-input", t.done),
        Step::Copy { .. } => ("copy", t.success),
        Step::Create { .. } => ("plus", t.success),
        Step::Trash { .. } => ("trash-2", t.danger),
        Step::Label { .. } => ("tag", t.warning),
    };
    let color = if undone { t.text_muted } else { color };
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0 * s, 36.0 * s), egui::Sense::hover());
        let c = rect.center();
        let top = if line.0 { rect.top() } else { c.y };
        let bottom = if line.1 { rect.bottom() } else { c.y };
        ui.painter().vline(c.x, top..=bottom, egui::Stroke::new(2.0, t.border));
        ui.painter().circle_filled(c, 12.0 * s, t.surface);
        ui.painter()
            .circle_filled(c, 12.0 * s, sheet::tint(color, if undone { 0.0 } else { 0.2 }));
        ui.painter().circle_stroke(c, 12.0 * s, egui::Stroke::new(1.5, color));
        app.icons.paint(ui, icon, c, 13.0 * s, color);
        let text = if undone {
            trf!("{describe} (undone)", describe = step.describe())
        } else {
            step.describe()
        };
        ui.label(RichText::new(text).color(if undone { t.text_muted } else { t.text }));
        if next {
            sheet::keycaps(ui, "Ctrl+Z", t.text_muted);
        }
    });
}

impl App {
    /// Remembers a finished operation; `message` shows a toast with an Undo button.
    pub fn record_step(&mut self, step: Step, message: Option<String>) {
        if let Some(message) = message {
            let id = self
                .toasts
                .add(Toast::new(ToastKind::Success, message).action(tr("Undo")).duration(8.0));
            self.toast_actions.push((id, Command::UndoStep(Box::new(step.clone()))));
        }
        self.journal.record(step);
        self.save_journal();
    }

    fn save_journal(&mut self) {
        if let Some(dir) = &self.config_dir
            && let Err(e) = self.journal.save(&dir.join("undo.json"))
        {
            log::warn!("undo history not saved: {e}");
        }
    }

    pub fn undo_last(&mut self) {
        self.run_step(false);
    }

    pub fn redo_last(&mut self) {
        self.run_step(true);
    }

    fn run_step(&mut self, redo: bool) {
        if self.undo_job.is_some() {
            return;
        }
        let from = if redo {
            &mut self.journal.redo
        } else {
            &mut self.journal.undo
        };
        let Some(step) = from.pop() else {
            self.toasts.info(if redo {
                tr("Nothing to redo.")
            } else {
                tr("Nothing to undo.")
            });
            return;
        };
        // Renames and labels are instant; the rest can take a while.
        if matches!(step, Step::Rename { .. } | Step::Label { .. }) {
            let result = if redo { step.redo() } else { step.undo() };
            self.finish_step(Undone { step, redo, result });
            return;
        }
        self.undo_job = Some(worker::spawn("undo", self.waker.clone(), move |out, _| {
            let result = if redo { step.redo() } else { step.undo() };
            out.send(Undone { step, redo, result });
        }));
    }

    pub(crate) fn poll_undo(&mut self) {
        if let Some(job) = &self.undo_job
            && let Some(done) = job.drain().pop()
        {
            self.undo_job = None;
            self.finish_step(done);
        }
    }

    fn finish_step(&mut self, done: Undone) {
        let Undone { mut step, redo, result } = done;
        let what = step.describe();
        match result {
            Ok(()) => {
                self.move_labels(&step, redo);
                self.toasts.info(format!(
                    "{}: {what}",
                    if redo { tr("Done again") } else { tr("Undone") }
                ));
                if redo {
                    if let Step::Trash { at, .. } = &mut step {
                        *at = unix_now() as i64;
                    }
                    self.journal.undo.push(step);
                } else {
                    self.journal.redo.push(step);
                }
            }
            // It stays out of the journal: trying again would fail the same way, and the
            // steps before it can still be undone.
            Err(e) => {
                self.toasts.add(
                    Toast::new(
                        ToastKind::Error,
                        if redo { tr("Cannot redo") } else { tr("Cannot undo") },
                    )
                    .description(format!("{what}: {e}"))
                    .duration(8.0),
                );
            }
        }
        self.save_journal();
        self.sizes.forget();
        self.reload_all();
    }

    fn move_labels(&mut self, step: &Step, redo: bool) {
        match step {
            Step::Rename { pairs } | Step::Move { pairs } => {
                for (from, to) in pairs {
                    let (a, b) = if redo { (from, to) } else { (to, from) };
                    self.follow_move(a, b);
                }
            }
            Step::Label { before, after } => {
                for (path, old) in before {
                    let label = if redo { after } else { old };
                    ferret_core::labels::set(
                        &mut self.settings.file_labels,
                        std::slice::from_ref(path),
                        label.as_deref(),
                    );
                }
            }
            _ => return,
        }
        self.save_settings();
    }

    /// What can be undone, newest first.
    pub(crate) fn ui_undo_history(&mut self, ctx: &egui::Context) {
        if !self.undo_history_open {
            return;
        }
        let t = theme::current(ctx);
        let mut open = true;
        let (mut undo, mut redo, mut clear) = (false, false, false);
        let frame = Sheet::new("ferret-undo-history", "history", tr("Undo History"))
            .subtitle(tr(
                "Operations are undone from the last one back. Nothing is ever overwritten.",
            ))
            .color(t.done)
            .width(560.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            if app.journal.undo.is_empty() {
                note(ui, tr("Nothing to undo."));
            }
            egui::ScrollArea::vertical()
                .max_height(sheet::room(ui.ctx(), 360.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let undone: Vec<_> = app.journal.redo.iter().map(|s| (s.clone(), true)).collect();
                    let done = app.journal.undo.iter().rev().map(|s| (s.clone(), false));
                    let all: Vec<_> = undone.into_iter().chain(done).collect();
                    let next = app.journal.redo.len();
                    for (n, (step, undone)) in all.iter().enumerate() {
                        history_row(app, ui, step, *undone, n == next, (n > 0, n + 1 < all.len()));
                    }
                });
            footer(ui, |ui| {
                clear = Button::new(tr("Clear History"))
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    undo = Button::new(tr("Undo Last"))
                        .enabled(!app.journal.undo.is_empty())
                        .show(ui)
                        .clicked();
                    redo = Button::new(tr("Redo"))
                        .variant(ButtonVariant::Secondary)
                        .enabled(!app.journal.redo.is_empty())
                        .show(ui)
                        .clicked();
                });
            });
        });
        if undo {
            self.undo_last();
        }
        if redo {
            self.redo_last();
        }
        if clear {
            self.journal = Default::default();
            self.save_journal();
        }
        self.undo_history_open = open;
    }

    pub(crate) fn remember_file(&mut self, path: &Path) {
        if self.settings.track_history {
            self.history.opened(path, unix_now());
            self.save_history();
        }
    }

    pub(crate) fn remember_folder(&mut self, dir: &Path) {
        if self.settings.track_history {
            self.history.visited(dir, unix_now());
            self.save_history();
        }
    }

    fn save_history(&mut self) {
        if let Some(dir) = &self.config_dir
            && let Err(e) = self.history.save(&dir.join("history.json"))
        {
            log::warn!("history not saved: {e}");
        }
    }

    pub fn clear_history(&mut self) {
        self.history = Default::default();
        self.save_history();
        self.reload_all();
        self.toasts.info(tr("Forgot the files opened and folders visited"));
    }

    /// Folders visited most, without the one in front and those that are gone.
    pub fn frequent_folders(&self, limit: usize) -> Vec<PathBuf> {
        let here = self.current_dir();
        self.history
            .frequent_folders(unix_now(), limit + 8)
            .into_iter()
            .filter(|p| Some(p) != here.as_ref() && ferret_core::reach::is_dir(p))
            .take(limit)
            .collect()
    }
}
