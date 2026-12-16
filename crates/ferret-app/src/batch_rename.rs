//! The batch rename dialog (select several files, press F2) and the undo journal for
//! renames (`Ctrl+Z` / `Ctrl+Shift+Z`).
use std::collections::BTreeSet;
use std::path::PathBuf;

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::rename::{self, CaseMode, Item, Plan, Rules};

use crate::app::App;

/// State of the open dialog.
pub struct BatchRename {
    pub items: Vec<Item>,
    pub rules: Rules,
    /// Names in the folder, for clash detection.
    pub existing: BTreeSet<String>,
    pub error: Option<String>,
}

/// One undoable batch: `(original, final)` paths.
pub type Applied = Vec<(PathBuf, PathBuf)>;

const CASES: [(CaseMode, &str); 7] = [
    (CaseMode::Keep, "Keep case"),
    (CaseMode::Lower, "lower case"),
    (CaseMode::Upper, "UPPER CASE"),
    (CaseMode::Title, "Title Case"),
    (CaseMode::Snake, "snake_case"),
    (CaseMode::Kebab, "kebab-case"),
    (CaseMode::Camel, "camelCase"),
];

impl App {
    /// Opens the dialog for the selected entries (needs two or more).
    pub fn open_batch_rename(&mut self) {
        let tab = self.tab();
        let items: Vec<Item> = tab
            .selected_entries()
            .iter()
            .map(|e| Item {
                path: e.path.clone(),
                modified: e.modified,
            })
            .collect();
        if items.len() < 2 {
            return;
        }
        let existing = tab.entries.iter().map(|e| e.name.clone()).collect();
        self.batch_rename = Some(BatchRename {
            items,
            rules: Rules::default(),
            existing,
            error: None,
        });
    }

    pub fn ui_batch_rename(&mut self, ctx: &egui::Context) {
        let Some(state) = &mut self.batch_rename else { return };
        let t = theme::current(ctx);
        let plans = rename::plan(&state.items, &state.rules, &state.existing);
        let ok = rename::all_ok(&plans);
        let changes = plans
            .iter()
            .filter(|p| {
                p.from
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy() != p.new_name.as_str())
            })
            .count();
        let mut open = true;
        let mut apply = false;
        let mut close = false;
        Dialog::new("ferret-batch-rename", "Batch Rename", &mut open)
            .width(640.0)
            .show(ctx, |ui| {
                let r = &mut state.rules;
                ui.horizontal(|ui| {
                    ui.label("Name template");
                    ui.add(
                        egui::TextEdit::singleline(&mut r.template)
                            .font(crate::fonts::monospace(ui.ctx(), 12.5))
                            .desired_width(f32::INFINITY),
                    )
                    .on_hover_text("{name} {ext} {n:03} {mtime:YYYY-MM-DD} {parent}");
                });
                ui.label(
                    RichText::new("Tokens: {name} {ext} {n:03} {mtime:YYYY-MM-DD} {parent}")
                        .color(t.text_muted)
                        .size(crate::fonts::size(ui.ctx(), 11.5)),
                );
                ui.horizontal(|ui| {
                    ui.label("Find");
                    ui.add(egui::TextEdit::singleline(&mut r.find).desired_width(150.0));
                    ui.label("Replace");
                    ui.add(egui::TextEdit::singleline(&mut r.replace).desired_width(150.0));
                    ui.checkbox(&mut r.regex, "Regex");
                });
                ui.horizontal(|ui| {
                    let mut index = CASES.iter().position(|(c, _)| *c == r.case).unwrap_or(0);
                    let labels: Vec<(usize, String)> = CASES
                        .iter()
                        .enumerate()
                        .map(|(i, (_, l))| (i, (*l).to_owned()))
                        .collect();
                    if Select::new("Case", &mut index, &labels).width(150.0).show(ui) {
                        r.case = CASES.get(index).map_or(CaseMode::Keep, |c| c.0);
                    }
                    ui.checkbox(&mut r.tidy_spaces, "Tidy spaces");
                    ui.checkbox(&mut r.strip_accents, "Strip accents");
                });
                ui.horizontal(|ui| {
                    ui.label("Counter starts at");
                    ui.add(egui::DragValue::new(&mut r.counter_start).range(0..=1_000_000));
                    ui.label("step");
                    ui.add(egui::DragValue::new(&mut r.counter_step).range(1..=1000));
                });
                ui.add_space(6.0);
                preview_table(ui, &plans);
                ui.add_space(6.0);
                if let Some(e) = &state.error {
                    ui.label(RichText::new(e).color(t.danger));
                }
                ui.horizontal(|ui| {
                    let label = format!("Rename {changes} file{}", if changes == 1 { "" } else { "s" });
                    if ui.add_enabled(ok && changes > 0, egui::Button::new(label)).clicked() {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                    if !ok {
                        ui.label(RichText::new("Fix the highlighted names first.").color(t.warning));
                    }
                });
            });
        if apply {
            self.apply_batch_rename(&plans);
        } else if close || !open {
            self.batch_rename = None;
        }
    }

    /// Applies the open dialog's rules (what the Rename button does).
    pub fn apply_current_batch(&mut self) {
        if let Some(state) = &self.batch_rename {
            let plans = rename::plan(&state.items, &state.rules, &state.existing);
            if rename::all_ok(&plans) {
                self.apply_batch_rename(&plans);
            }
        }
    }

    fn apply_batch_rename(&mut self, plans: &[Plan]) {
        let steps = rename::steps(plans);
        match rename::apply(&steps) {
            Ok(()) => {
                let applied: Applied = plans
                    .iter()
                    .filter_map(|p| {
                        let dir = p.from.parent()?;
                        let to = dir.join(&p.new_name);
                        (to != p.from).then(|| (p.from.clone(), to))
                    })
                    .collect();
                let n = applied.len();
                self.record_undo(applied);
                self.batch_rename = None;
                self.reload_current();
                self.toasts.success(format!("Renamed {n} files · Ctrl+Z to undo"));
            }
            Err(e) => {
                if let Some(state) = &mut self.batch_rename {
                    state.error = Some(format!("Nothing was renamed: {e}"));
                }
            }
        }
    }

    /// Remembers a finished batch so it can be undone.
    pub fn record_undo(&mut self, applied: Applied) {
        if applied.is_empty() {
            return;
        }
        self.undo_stack.push(applied);
        self.redo_stack.clear();
        if self.undo_stack.len() > 100 {
            self.undo_stack.remove(0);
        }
    }

    /// `Ctrl+Z`: reverses the last rename batch.
    pub fn undo_last(&mut self) {
        let Some(applied) = self.undo_stack.pop() else {
            self.toasts.info("Nothing to undo.");
            return;
        };
        match rename::apply(&rename::steps(&rename::reverse(&applied))) {
            Ok(()) => {
                self.redo_stack.push(applied);
                self.reload_current();
                self.toasts.info("Undid the last rename");
            }
            Err(e) => {
                self.toasts.error(format!("Cannot undo: {e}"));
            }
        }
    }

    /// `Ctrl+Shift+Z`: renames again what was undone.
    pub fn redo_last(&mut self) {
        let Some(applied) = self.redo_stack.pop() else {
            self.toasts.info("Nothing to redo.");
            return;
        };
        let plans: Vec<Plan> = applied
            .iter()
            .map(|(from, to)| Plan {
                from: from.clone(),
                new_name: to
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                problem: None,
            })
            .collect();
        match rename::apply(&rename::steps(&plans)) {
            Ok(()) => {
                self.undo_stack.push(applied);
                self.reload_current();
                self.toasts.info("Redid the rename");
            }
            Err(e) => {
                self.toasts.error(format!("Cannot redo: {e}"));
            }
        }
    }
}

/// Before → after, one row per file; problems in red.
fn preview_table(ui: &mut egui::Ui, plans: &[Plan]) {
    let t = theme::current(ui.ctx());
    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        egui::Grid::new("batch-rename-preview")
            .num_columns(3)
            .striped(true)
            .spacing([14.0, 4.0])
            .show(ui, |ui| {
                for p in plans {
                    let old = p
                        .from
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    ui.label(RichText::new(&old).color(t.text_muted));
                    ui.label("->");
                    let color = if p.problem.is_some() { t.danger } else { t.text };
                    let mut text = RichText::new(&p.new_name).color(color);
                    if p.new_name != old {
                        text = text.strong();
                    }
                    ui.label(text);
                    if let Some(problem) = &p.problem {
                        ui.label(
                            RichText::new(problem.text())
                                .color(t.danger)
                                .size(crate::fonts::size(ui.ctx(), 11.5)),
                        );
                    }
                    ui.end_row();
                }
            });
    });
}
