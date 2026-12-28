//! The batch rename dialog (select several files, press F2).
use ferret_core::i18n::{later, tr};
use ferret_core::trf;
use std::collections::BTreeSet;
use std::path::PathBuf;

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::rename::{self, CaseMode, Item, Plan, Rules};
use ferret_core::undo::Step;

use crate::app::App;
use crate::states::name;

/// State of the open dialog.
pub struct BatchRename {
    pub items: Vec<Item>,
    pub rules: Rules,
    /// Names in the folder, for clash detection.
    pub existing: BTreeSet<String>,
    pub error: Option<String>,
    /// The names being edited as text, one per line, instead of with rules.
    pub text: Option<String>,
    /// Name for saving the rules.
    pub preset_name: String,
}

impl BatchRename {
    fn plans(&self) -> Result<Vec<Plan>, String> {
        match &self.text {
            Some(text) => rename::plan_lines(&self.items, text, &self.existing),
            None => Ok(rename::plan(&self.items, &self.rules, &self.existing)),
        }
    }
}

const CASES: [(CaseMode, &str); 7] = [
    (CaseMode::Keep, later("Keep case")),
    (CaseMode::Lower, later("lower case")),
    (CaseMode::Upper, later("UPPER CASE")),
    (CaseMode::Title, later("Title Case")),
    (CaseMode::Snake, later("snake_case")),
    (CaseMode::Kebab, later("kebab-case")),
    (CaseMode::Camel, later("camelCase")),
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
            text: None,
            preset_name: String::new(),
        });
    }

    pub fn ui_batch_rename(&mut self, ctx: &egui::Context) {
        let Some(state) = &mut self.batch_rename else { return };
        let t = theme::current(ctx);
        let (plans, count_error) = match state.plans() {
            Ok(plans) => (plans, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let ok = count_error.is_none() && rename::all_ok(&plans);
        let presets = self.settings.rename_presets.clone();
        let (mut save, mut remove) = (false, None);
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
        Dialog::new("ferret-batch-rename", tr("Batch Rename"), &mut open)
            .close(tr("Close"))
            .width(640.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let as_text = state.text.is_some();
                    if ui.selectable_label(!as_text, tr("With rules")).clicked() {
                        state.text = None;
                    }
                    if ui.selectable_label(as_text, tr("As text")).clicked() && !as_text {
                        // Starts from what the rules give.
                        let names: Vec<&str> = plans.iter().map(|p| p.new_name.as_str()).collect();
                        state.text = Some(names.join("\n"));
                    }
                });
                ui.add_space(4.0);
                if let Some(text) = &mut state.text {
                    ui.label(RichText::new(tr("One name per line, in the same order.")).color(t.text_muted));
                    egui::ScrollArea::vertical()
                        .id_salt("batch-rename-text")
                        .max_height(220.0)
                        .show(ui, |ui| {
                            let names = ui.add(
                                egui::TextEdit::multiline(text)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_rows(8)
                                    .desired_width(f32::INFINITY),
                            );
                            name(ui, &names, tr("The new names, one in each line"));
                        });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for (i, preset) in presets.iter().enumerate() {
                            if ui.selectable_label(state.rules == preset.rules, &preset.name).clicked() {
                                state.rules = preset.rules.clone();
                            }
                            if ui
                                .small_button("×")
                                .on_hover_text(trf!("Remove {name}", name = preset.name))
                                .clicked()
                            {
                                remove = Some(i);
                            }
                        }
                        ui.add(
                            crate::fonts::field(&mut state.preset_name)
                                .hint_text(tr("Name these rules"))
                                .desired_width(140.0),
                        );
                        save = ui
                            .add_enabled(
                                !state.preset_name.trim().is_empty(),
                                egui::Button::new(tr("Save Rules")),
                            )
                            .clicked();
                    });
                    rules_ui(ui, &mut state.rules);
                }
                ui.add_space(6.0);
                preview_table(ui, &plans);
                ui.add_space(6.0);
                if let Some(e) = state.error.as_ref().or(count_error.as_ref()) {
                    ui.label(RichText::new(e).color(t.danger));
                }
                ui.horizontal(|ui| {
                    let label = if changes == 1 {
                        tr("Rename 1 file").to_owned()
                    } else {
                        trf!("Rename {changes} files", changes = changes)
                    };
                    if ui.add_enabled(ok && changes > 0, egui::Button::new(label)).clicked() {
                        apply = true;
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        close = true;
                    }
                    if !ok && count_error.is_none() {
                        ui.label(RichText::new(tr("Fix the highlighted names first.")).color(t.warning));
                    }
                });
            });
        if save && let Some(state) = &mut self.batch_rename {
            let name = std::mem::take(&mut state.preset_name).trim().to_owned();
            let rules = state.rules.clone();
            let all = &mut self.settings.rename_presets;
            all.retain(|p| p.name != name);
            all.push(ferret_core::settings::RenamePreset { name, rules });
            self.save_settings();
        }
        if let Some(i) = remove {
            self.settings.rename_presets.remove(i);
            self.save_settings();
        }
        if apply {
            self.apply_batch_rename(&plans);
        } else if close || !open {
            self.batch_rename = None;
        }
    }

    /// Applies the open dialog's rules (what the Rename button does).
    pub fn apply_current_batch(&mut self) {
        if let Some(Ok(plans)) = self.batch_rename.as_ref().map(BatchRename::plans)
            && rename::all_ok(&plans)
        {
            self.apply_batch_rename(&plans);
        }
    }

    fn apply_batch_rename(&mut self, plans: &[Plan]) {
        let steps = rename::steps(plans);
        match rename::apply(&steps) {
            Ok(()) => {
                let applied: Vec<(PathBuf, PathBuf)> = plans
                    .iter()
                    .filter_map(|p| {
                        let dir = p.from.parent()?;
                        let to = dir.join(&p.new_name);
                        (to != p.from).then(|| (p.from.clone(), to))
                    })
                    .collect();
                let n = applied.len();
                self.batch_rename = None;
                self.reload_current();
                for (from, to) in &applied {
                    self.follow_move(from, to);
                }
                self.record_step(Step::Rename { pairs: applied }, Some(trf!("Renamed {n} files", n = n)));
            }
            Err(e) => {
                if let Some(state) = &mut self.batch_rename {
                    state.error = Some(trf!("Nothing was renamed: {e}", e = e));
                }
            }
        }
    }
}

fn rules_ui(ui: &mut egui::Ui, r: &mut Rules) {
    let t = theme::current(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(tr("Name template"));
        ui.add(
            crate::fonts::field(&mut r.template)
                .font(crate::fonts::monospace(ui.ctx(), 12.5))
                .desired_width(f32::INFINITY),
        )
        .on_hover_text("{name} {ext} {n:03} {mtime:YYYY-MM-DD} {parent} {exif:DateTimeOriginal:YYYY-MM-DD}");
    });
    ui.label(
        RichText::new(tr(
            "Tokens: {name} {ext} {n:03} {mtime:YYYY-MM-DD} {parent} {exif:DateTimeOriginal:YYYY-MM-DD}",
        ))
        .color(t.text_muted)
        .size(crate::fonts::size(ui.ctx(), 11.5)),
    );
    ui.horizontal(|ui| {
        ui.label(tr("Find"));
        let find = ui.add(crate::fonts::field(&mut r.find).desired_width(150.0));
        name(ui, &find, tr("Find"));
        ui.label(tr("Replace"));
        let replace = ui.add(crate::fonts::field(&mut r.replace).desired_width(150.0));
        name(ui, &replace, tr("Replace"));
        ui.checkbox(&mut r.regex, tr("Regex"));
    });
    ui.horizontal(|ui| {
        let mut index = CASES.iter().position(|(c, _)| *c == r.case).unwrap_or(0);
        let labels: Vec<(usize, String)> = CASES
            .iter()
            .enumerate()
            .map(|(i, (_, l))| (i, tr(l).to_owned()))
            .collect();
        if Select::new(tr("Case"), &mut index, &labels).width(150.0).show(ui) {
            r.case = CASES.get(index).map_or(CaseMode::Keep, |c| c.0);
        }
        ui.checkbox(&mut r.tidy_spaces, tr("Tidy spaces"));
        ui.checkbox(&mut r.strip_accents, tr("Strip accents"));
    });
    ui.horizontal(|ui| {
        ui.label(tr("Counter starts at"));
        let start = ui.add(egui::DragValue::new(&mut r.counter_start).range(0..=1_000_000));
        name(ui, &start, tr("Counter starts at"));
        ui.label(tr("step"));
        let step = ui.add(egui::DragValue::new(&mut r.counter_step).range(1..=1000));
        name(ui, &step, tr("step"));
    });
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
