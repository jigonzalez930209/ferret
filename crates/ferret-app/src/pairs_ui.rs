//! Folders that are kept the same: the window with the saved pairs, what each would change,
//! and doing it.
use std::path::{Path, PathBuf};

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::pairs::{self, Act, Pair, Ready, Step};
use ferret_core::settings::ConflictPolicy;
use ferret_core::undo;
use ferret_core::worker::{self, Job};
use ferret_core::{format, trf};

use crate::app::{App, SidePane};
use crate::button::Button;

/// What is being said of the chosen pair.
#[derive(Default)]
enum View {
    /// Its folders and how it goes.
    #[default]
    Edit,
    Looking(Job<Result<Vec<Step>, String>>),
    Plan(Vec<(Step, bool)>),
    Failed(String),
}

#[derive(Default)]
pub struct PairsWindow {
    pub open: bool,
    selected: usize,
    /// The folders as they are written.
    typed: [String; 2],
    view: View,
    /// What was accepted, being prepared.
    preparing: Option<(Pair, Job<Ready>)>,
    /// Its copies, by their number.
    copying: Vec<(Pair, Vec<u64>)>,
    remembering: Vec<Job<Result<(), String>>>,
}

impl PairsWindow {
    /// The steps on screen, with those that are going to be done (tests).
    pub fn plan(&self) -> Option<&[(Step, bool)]> {
        match &self.view {
            View::Plan(steps) => Some(steps),
            _ => None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.preparing.is_some() || !self.copying.is_empty() || !self.remembering.is_empty()
    }
}

/// How each thing to do is drawn and said.
fn look(act: Act, t: &theme::Theme) -> (&'static str, egui::Color32, &'static str) {
    match act {
        Act::ToRight => ("arrow-right", t.success, tr("To the right")),
        Act::ToLeft => ("arrow-left", t.accent, tr("To the left")),
        Act::TrashLeft => ("trash-2", t.danger, tr("To the trash, on the left")),
        Act::TrashRight => ("trash-2", t.danger, tr("To the trash, on the right")),
        Act::Leave => ("triangle-alert", t.warning, tr("It changed on both sides")),
    }
}

/// The most rows of a plan on screen: the rest is counted.
const ROWS: usize = 500;

impl App {
    pub(crate) fn open_pairs(&mut self) {
        self.pairs.open = true;
        if self.settings.sync_pairs.is_empty() {
            self.add_pair();
        } else {
            self.select_pair(self.pairs.selected.min(self.settings.sync_pairs.len() - 1));
        }
    }

    /// A new one, with the folders on screen.
    fn add_pair(&mut self) {
        self.settings.sync_pairs.push(Pair {
            left: self.current_dir().unwrap_or_default(),
            right: self.other.as_ref().and_then(SidePane::dir).unwrap_or_default(),
            both_ways: true,
            ..Default::default()
        });
        self.save_settings();
        self.select_pair(self.settings.sync_pairs.len() - 1);
    }

    fn select_pair(&mut self, index: usize) {
        self.pairs.selected = index;
        self.pairs.view = View::Edit;
        if let Some(pair) = self.settings.sync_pairs.get(index) {
            self.pairs.typed = [&pair.left, &pair.right].map(|p| p.to_string_lossy().into_owned());
        }
    }

    fn remove_pair(&mut self, index: usize) {
        if index < self.settings.sync_pairs.len() {
            let pair = self.settings.sync_pairs.remove(index);
            if let Some(config) = &self.config_dir {
                pairs::forget(config, &pair);
            }
            self.save_settings();
        }
        match self.settings.sync_pairs.len() {
            0 => self.pairs.open = false,
            n => self.select_pair(index.min(n - 1)),
        }
    }

    /// Looks at both folders, and changes nothing.
    pub fn compare_pair(&mut self) {
        let (Some(pair), Some(config)) = (
            self.settings.sync_pairs.get(self.pairs.selected).cloned(),
            self.config_dir.clone(),
        ) else {
            return;
        };
        let job = worker::spawn("compare-pair", self.waker.clone(), move |out, cancel| {
            out.send(pairs::compare(&config, &pair, cancel));
        });
        self.pairs.view = View::Looking(job);
    }

    /// Does what is marked in the plan on screen.
    pub fn run_pair(&mut self) {
        let Some(pair) = self.settings.sync_pairs.get(self.pairs.selected).cloned() else {
            return;
        };
        let View::Plan(steps) = std::mem::take(&mut self.pairs.view) else {
            return;
        };
        let steps: Vec<Step> = steps.into_iter().filter(|(_, on)| *on).map(|(s, _)| s).collect();
        let to_do = pair.clone();
        let job = worker::spawn("prepare-pair", self.waker.clone(), move |out, _| {
            out.send(pairs::prepare(&to_do, &steps));
        });
        self.pairs.preparing = Some((pair, job));
        self.pairs.open = false;
    }

    pub(crate) fn poll_pairs(&mut self) {
        if let View::Looking(job) = &self.pairs.view
            && let Some(done) = job.drain().pop()
        {
            self.pairs.view = match done {
                // Nothing is chosen for what changed on both sides.
                Ok(steps) => View::Plan(
                    steps
                        .into_iter()
                        .map(|s| (!s.clash, s))
                        .map(|(on, s)| (s, on))
                        .collect(),
                ),
                Err(e) => View::Failed(e),
            };
        }
        if let Some((pair, job)) = &self.pairs.preparing
            && let Some(ready) = job.drain().pop()
        {
            let pair = pair.clone();
            self.pairs.preparing = None;
            self.copy_pair(pair, ready);
        }
        let mut ended = Vec::new();
        let copies = &self.copies;
        self.pairs.copying.retain(|(pair, ids)| {
            let at_work = |id: &u64| copies.iter().any(|c| c.id == *id && !c.finished());
            let left = ids.iter().any(at_work);
            if !left {
                ended.push(pair.clone());
            }
            left
        });
        for pair in ended {
            let Some(config) = self.config_dir.clone() else {
                continue;
            };
            self.pairs.remembering.push(worker::spawn(
                "remember-pair",
                self.waker.clone(),
                move |out, cancel| {
                    out.send(pairs::remember(&config, &pair, cancel));
                },
            ));
        }
        let mut problems = Vec::new();
        self.pairs.remembering.retain(|job| match job.drain().pop() {
            Some(done) => {
                problems.extend(done.err());
                false
            }
            None => true,
        });
        for e in problems {
            self.toasts
                .warning(trf!("What the two folders have was not written down: {e}", e = e));
        }
    }

    fn copy_pair(&mut self, pair: Pair, ready: Ready) {
        if let Some(e) = ready.problem {
            self.toasts.error(e);
        }
        if !ready.trashed.is_empty() {
            let count = format::items(ready.trashed.len() as u64);
            let step = undo::Step::Trash {
                paths: ready.trashed,
                at: crate::undo_ui::unix_now() as i64,
            };
            self.record_step(step, Some(trf!("Moved {x} to the trash", x = count)));
        }
        let mut ids = Vec::new();
        for (exact, dest) in [(ready.to_right, &pair.right), (ready.to_left, &pair.left)] {
            if exact.is_empty() {
                continue;
            }
            let before = self.copies.last().map(|c| c.id);
            self.start_exact_copy(exact, dest.clone(), ConflictPolicy::Overwrite);
            let new = self.copies.last().map(|c| c.id).filter(|id| Some(*id) != before);
            ids.extend(new);
        }
        self.pairs.copying.push((pair, ids));
    }

    pub(crate) fn ui_pairs(&mut self, ctx: &egui::Context) {
        if !self.pairs.open {
            return;
        }
        let t = theme::current(ctx);
        let mut open = true;
        let (mut select, mut add, mut remove, mut compare, mut go, mut save) =
            (None, false, false, false, false, false);
        let here = self.current_dir();
        let there = self.other.as_ref().and_then(SidePane::dir);
        let busy = self.pairs.is_busy();
        let App {
            pairs: window,
            settings,
            icons,
            ..
        } = self;
        let titles: Vec<String> = settings.sync_pairs.iter().map(Pair::title).collect();
        Dialog::new("ferret-pairs", tr("Synchronized Folders"), &mut open)
            .close(tr("Close"))
            .width(680.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (i, title) in titles.iter().enumerate() {
                        if ui.selectable_label(i == window.selected, title).clicked() {
                            select = Some(i);
                        }
                    }
                    add = Button::new(tr("New Pair"))
                        .size(Size::Sm)
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked();
                });
                ui.separator();
                let Some(pair) = settings.sync_pairs.get_mut(window.selected) else {
                    return;
                };
                if let View::Plan(steps) = &mut window.view {
                    ui_plan(ui, icons, &t, pair, steps);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let some = steps.iter().any(|(s, on)| *on && s.act != Act::Leave);
                        go = Button::new(tr("Synchronize")).enabled(some && !busy).show(ui).clicked();
                        if Button::new(tr("Back")).variant(ButtonVariant::Ghost).show(ui).clicked() {
                            select = Some(window.selected);
                        }
                    });
                    return;
                }
                save |= ui_folders(ui, pair, &mut window.typed, [here.as_deref(), there.as_deref()]);
                ui.add_space(6.0);
                save |= ui
                    .radio_value(
                        &mut pair.both_ways,
                        true,
                        tr("Both ways: each side gets what changes on the other"),
                    )
                    .changed();
                save |= ui
                    .radio_value(
                        &mut pair.both_ways,
                        false,
                        tr("Only to the right: the left is never touched"),
                    )
                    .changed();
                ui.add_space(4.0);
                let label = if pair.both_ways {
                    tr("What is deleted on one side goes to the trash on the other")
                } else {
                    tr("What is only on the right goes to the trash")
                };
                save |= ui.checkbox(&mut pair.deletions, label).changed();
                ui.add_space(8.0);
                let problem = pair.problem();
                let looking = matches!(window.view, View::Looking(_));
                if let Some(problem) = problem {
                    ui.colored_label(t.text_muted, problem);
                } else if let View::Failed(e) = &window.view {
                    ui.colored_label(t.danger, e);
                }
                ui.horizontal(|ui| {
                    let ready = problem.is_none() && !looking && !busy;
                    compare = Button::new(tr("Compare")).enabled(ready).show(ui).clicked();
                    remove = Button::new(tr("Remove This Pair"))
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked();
                    if looking || busy {
                        ui.spinner();
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(tr("Nothing changes until you see the list and accept it."))
                        .small()
                        .color(t.text_muted),
                );
            });
        if save {
            self.save_settings();
        }
        if let Some(i) = select {
            self.select_pair(i);
        } else if add {
            self.add_pair();
        } else if remove {
            self.remove_pair(self.pairs.selected);
        } else if compare {
            self.compare_pair();
        } else if go {
            self.run_pair();
        }
        if !open {
            self.pairs.open = false;
            self.pairs.view = View::Edit;
        }
    }
}

/// The two folders, that can be written or taken from the window. True when they change.
fn ui_folders(ui: &mut egui::Ui, pair: &mut Pair, typed: &mut [String; 2], on_screen: [Option<&Path>; 2]) -> bool {
    let mut changed = false;
    egui::Grid::new("pair-folders").num_columns(3).show(ui, |ui| {
        let label = ui.label(tr("Name"));
        let name = crate::fonts::field(&mut pair.name).min_size(egui::vec2(400.0, 28.0));
        let name = name.hint_text(tr("If you want one"));
        changed |= ui.add(name).labelled_by(label.id).changed();
        ui.end_row();
        let sides = [
            (tr("Left folder"), &mut pair.left),
            (tr("Right folder"), &mut pair.right),
        ];
        for ((label, folder), text) in sides.into_iter().zip(typed) {
            let label = ui.label(label);
            let field = crate::fonts::field(text).min_size(egui::vec2(400.0, 28.0));
            if ui.add(field).labelled_by(label.id).changed() {
                *folder = PathBuf::from(text.trim());
                changed = true;
            }
            ui.horizontal(|ui| {
                let names = [tr("The one in front"), tr("The other pane")];
                for (path, name) in on_screen.iter().zip(names) {
                    let Some(path) = path.filter(|p| *p != folder.as_path()) else {
                        continue;
                    };
                    let use_it = Button::new(name).size(Size::Sm).variant(ButtonVariant::Ghost).show(ui);
                    if use_it.clicked() {
                        *folder = path.to_path_buf();
                        *text = path.to_string_lossy().into_owned();
                        changed = true;
                    }
                }
            });
            ui.end_row();
        }
    });
    changed
}

fn ui_plan(ui: &mut egui::Ui, icons: &mut crisol::Icons, t: &theme::Theme, pair: &Pair, steps: &mut [(Step, bool)]) {
    ui.label(RichText::new(trf!("Left: {path}", path = pair.left.display())).color(t.text_muted));
    ui.label(RichText::new(trf!("Right: {path}", path = pair.right.display())).color(t.text_muted));
    ui.add_space(4.0);
    if steps.is_empty() {
        ui.label(tr("Both folders have the same: there is nothing to do."));
        return;
    }
    let of = |wanted: &[Act]| {
        let mine = steps.iter().filter(|(s, on)| *on && wanted.contains(&s.act));
        mine.fold((0u64, 0u64), |(n, bytes), (s, _)| (n + 1, bytes + s.bytes))
    };
    let (copies, bytes) = of(&[Act::ToRight, Act::ToLeft]);
    let (gone, _) = of(&[Act::TrashLeft, Act::TrashRight]);
    let clashes = steps.iter().filter(|(s, _)| s.clash && s.act == Act::Leave).count();
    let mut said = trf!(
        "{x} to copy ({size})",
        x = format::items(copies),
        size = format::size(bytes)
    );
    if gone > 0 {
        said = format!("{said} · {}", trf!("{x} to the trash", x = format::items(gone)));
    }
    ui.label(said);
    if clashes > 0 {
        ui.colored_label(
            t.warning,
            trf!(
                "{n} changed on both sides: choose which one stays, or leave them as they are.",
                n = clashes
            ),
        );
    }
    ui.add_space(4.0);
    let total = steps.len();
    egui::ScrollArea::vertical()
        .id_salt("pair-plan")
        .max_height(360.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (step, on) in steps.iter_mut().take(ROWS) {
                let path = step.path.to_string_lossy().into_owned();
                ui.horizontal(|ui| {
                    let (icon, color, what) = look(step.act, t);
                    if step.clash {
                        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::hover());
                        icons.paint(ui, icon, rect.center(), 14.0, color);
                        ui_clash(ui, step, on, &path);
                    } else {
                        let mark = ui.checkbox(on, "");
                        let enabled = ui.is_enabled();
                        let (checked, said) = (*on, format!("{path}, {what}"));
                        mark.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, checked, &said));
                        let (rect, icon_at) = ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::hover());
                        icons.paint(ui, icon, rect.center(), 14.0, color);
                        icon_at.on_hover_text(what);
                    }
                    let shown = if step.folder { format!("{path}/") } else { path.clone() };
                    let size = format::size(step.bytes);
                    let color = if *on || step.clash { t.text } else { t.text_muted };
                    ui.add(egui::Label::new(RichText::new(shown).color(color)).truncate())
                        .on_hover_text(format!("{path}\n{size}"));
                });
            }
            if total > ROWS {
                ui.label(trf!("… and {n} more, marked too", n = total - ROWS));
            }
        });
}

/// Which of the two stays, when both have changed.
fn ui_clash(ui: &mut egui::Ui, step: &mut Step, on: &mut bool, path: &str) {
    let newer = |left: bool| {
        if left == step.left_newer {
            format!(" ({})", tr("newer"))
        } else {
            String::new()
        }
    };
    let options = [
        (0usize, tr("Leave both").to_owned()),
        (1, format!("{}{}", tr("Keep the left one"), newer(true))),
        (2, format!("{}{}", tr("Keep the right one"), newer(false))),
    ];
    let mut at = match step.act {
        Act::ToRight => 1,
        Act::ToLeft => 2,
        _ => 0,
    };
    if Select::new(path, &mut at, &options).width(190.0).show(ui) {
        step.act = match at {
            1 => Act::ToRight,
            2 => Act::ToLeft,
            _ => Act::Leave,
        };
        *on = at != 0;
    }
}
