//! The two folders of a split working together: comparing them, copying what is missing
//! to the other side, and moving through both at once.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::BTreeMap;
use std::path::PathBuf;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText};
use crisol::theme;
use ferret_core::compare::{self, Diff, TreePlan};
use ferret_core::format;
use ferret_core::settings::{ConflictPolicy, PaneLayout};
use ferret_core::undo::Step;
use ferret_core::worker::{self, Job};

use crate::app::{App, OpDone, SidePane};
use crate::button::Button;
use crate::commands::Command;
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
        Diff::OnlyLeft => (tr("only here"), t.accent),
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
            self.toasts.info(tr("Show a folder on each side to compare them."));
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
            tr("Both folders have the same files").to_owned()
        } else {
            trf!(
                "{x} only here, {x2} only there, {x3} newer on one side, {x4} with another size",
                x = counts[0],
                x2 = counts[1],
                x3 = counts[2],
                x4 = counts[3]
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
                .info(tr("Split the window (F3) and show a folder on each side first."));
            return;
        };
        if from.starts_with(&to) || to.starts_with(&from) {
            self.toasts
                .info(tr("One folder is inside the other: there is nothing to update."));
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
        Dialog::new("ferret-sync", tr("Update Other Side"), &mut open)
            .close(tr("Close"))
            .width(560.0)
            .show(ctx, |ui| {
                ui.label(trf!("From  {path}", path = sync.from.display()));
                ui.label(trf!("To      {path}", path = sync.to.display()));
                ui.add_space(6.0);
                match &sync.plan {
                    None => {
                        ui.label(RichText::new(tr("Comparing both folders…")).color(t.text_muted));
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(t.danger));
                    }
                    Some(Ok(plan)) => {
                        ui.label(if plan.copy.is_empty() {
                            tr("Nothing is missing or older there.").to_owned()
                        } else {
                            trf!("{x} to copy ({size}): missing or older there.", x = format::items(plan.copy.len() as u64), size = format::size(plan.bytes))
                        });
                        list(ui, "sync-copy", &plan.copy);
                        if !plan.newer_there.is_empty() {
                            ui.label(trf!("{x} newer or different there stay as they are.", x = format::items(plan.newer_there.len() as u64)));
                            list(ui, "sync-newer", &plan.newer_there);
                        }
                        if !plan.extra.is_empty() {
                            ui.checkbox(
                                &mut sync.trash_extra,
                                trf!("Also move to the trash {x} that exist only there", x = format::items(plan.extra.len() as u64)),
                            );
                            list(ui, "sync-extra", &plan.extra);
                        }
                    }
                }
                ui.add_space(6.0);
                let work = matches!(&sync.plan, Some(Ok(p)) if !p.copy.is_empty() || (sync.trash_extra && !p.extra.is_empty()));
                ui.horizontal(|ui| {
                    go = Button::new(tr("Update")).enabled(work).show(ui).clicked();
                    cancel = Button::new(tr("Cancel")).variant(ButtonVariant::Ghost).show(ui).clicked();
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
                result: ferret_core::trash::put(&paths)
                    .map(|()| trf!("Moved {x} to the trash", x = format::items(paths.len() as u64)))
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
            self.toasts.info(tr("This side needs at least one tab."));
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
                    slot: 1,
                    show_preview: false,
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
        if target != there && ferret_core::reach::is_dir(&target) {
            self.open_in_other(target);
        }
    }
}

/// Folders in a split, at most.
pub const MOST: usize = 4;
/// The line between two of them.
const GAP: f32 = 5.0;

impl App {
    /// How many folders the window shows.
    pub fn pane_count(&self) -> usize {
        1 + self.other.iter().len() + self.more.len()
    }

    /// The folder in front goes after the other one.
    pub fn focused_right(&self) -> bool {
        self.other.as_ref().is_some_and(|side| self.slot > side.slot)
    }

    /// Changes places with the third or fourth pane, for a moment or for good.
    fn swap_with_more(&mut self, i: usize) {
        let Some(side) = self.more.get_mut(i) else { return };
        std::mem::swap(&mut self.tabs, &mut side.tabs);
        std::mem::swap(&mut self.active, &mut side.active);
        std::mem::swap(&mut self.closed_tabs, &mut side.closed_tabs);
        std::mem::swap(&mut self.slot, &mut side.slot);
        std::mem::swap(&mut self.settings.show_preview, &mut side.show_preview);
    }

    pub(crate) fn focus_pane(&mut self, slot: usize) {
        if let Some(i) = self.more.iter().position(|side| side.slot == slot) {
            // The one in front becomes the other one, so that F8, comparing and copying work
            // between the two used last.
            self.focus_other();
            self.swap_with_more(i);
            self.sync_session_state();
            self.save_settings();
        } else if self.other.as_ref().is_some_and(|side| side.slot == slot) {
            self.focus_other();
        }
    }

    /// The next one by its place, and after the last the first.
    pub(crate) fn focus_next_pane(&mut self) {
        let next = (self.slot + 1) % self.pane_count();
        self.focus_pane(next);
    }

    /// One more folder in the split: a tab, or a copy of the folder in front.
    pub(crate) fn add_pane(&mut self, tab: Option<usize>) {
        if self.pane_count() >= MOST {
            self.toasts.info(tr("The window already has four folders"));
            return;
        }
        let mut side = match tab {
            Some(_) if self.tabs.len() < 2 => {
                self.toasts.info(tr("This side needs at least one tab."));
                return;
            }
            Some(i) if i >= self.tabs.len() => return,
            Some(i) => {
                let tab = self.tabs.remove(i);
                if self.active > i || self.active >= self.tabs.len() {
                    self.active = self.active.saturating_sub(1);
                }
                let mut side = SidePane::new(tab.location.clone(), tab.view);
                side.tabs = vec![tab];
                side
            }
            None => SidePane::new(self.tab().location.clone(), self.tab().view),
        };
        side.slot = self.pane_count();
        side.reload(&self.settings, &self.history, &self.waker);
        if self.other.is_none() {
            self.other = Some(side);
        } else {
            self.more.push(side);
        }
        self.sync_session_state();
        self.save_settings();
    }

    /// Closes the pane in a place, or the one in front. The last one stays.
    pub(crate) fn close_pane(&mut self, slot: Option<usize>) {
        let slot = slot.unwrap_or(self.slot);
        if self.other.is_none() {
            return;
        }
        if slot == self.slot {
            self.focus_other();
        }
        if let Some(i) = self.more.iter().position(|side| side.slot == slot) {
            self.more.remove(i);
        } else {
            self.other = (!self.more.is_empty()).then(|| self.more.remove(0));
        }
        // The places after it move up.
        let sides = self.other.iter_mut().chain(&mut self.more).map(|side| &mut side.slot);
        for place in sides.chain([&mut self.slot]).filter(|place| **place > slot) {
            *place -= 1;
        }
        self.sync_session_state();
        self.save_settings();
    }

    pub(crate) fn move_tab_to_pane(&mut self, i: usize, slot: usize) {
        let Some(to) = self.more.iter().position(|side| side.slot == slot) else {
            self.move_tab_to_other(i);
            return;
        };
        // It takes the place of the other one while the tab goes there.
        if let (Some(other), Some(side)) = (self.other.as_mut(), self.more.get_mut(to)) {
            std::mem::swap(other, side);
        }
        self.move_tab_to_other(i);
        if let (Some(other), Some(side)) = (self.other.as_mut(), self.more.get_mut(to)) {
            std::mem::swap(other, side);
        }
        self.sync_session_state();
        self.save_settings();
    }

    /// The third and fourth panes of the last session, and the place of each one.
    pub(crate) fn restore_more_panes(&mut self) {
        self.more = self
            .settings
            .more_panes
            .iter()
            .take(MOST - 2)
            .filter_map(|saved| {
                let tabs = crate::app::navigation::tabs_of(&saved.tabs);
                let active = saved.active.min(tabs.len().checked_sub(1)?);
                Some(SidePane {
                    tabs,
                    active,
                    closed_tabs: Vec::new(),
                    slot: saved.slot,
                    show_preview: false,
                })
            })
            .collect();
        for side in &mut self.more {
            side.reload(&self.settings, &self.history, &self.waker);
        }
        let [front, other] = if self.more.is_empty() {
            let right = self.settings.focused_right;
            [usize::from(right), usize::from(!right)]
        } else {
            self.settings.pane_slots
        };
        self.slot = front;
        if let Some(side) = &mut self.other {
            side.slot = other;
        }
        // Whatever was written, the places are 0, 1, 2…
        let sides = self.other.iter_mut().chain(&mut self.more).map(|side| &mut side.slot);
        let mut places: Vec<&mut usize> = std::iter::once(&mut self.slot).chain(sides).collect();
        places.sort_by_key(|place| **place);
        for (i, place) in places.into_iter().enumerate() {
            *place = i;
        }
    }

    /// The panes of the split, each one with its toolbar, and the lines between them.
    pub(crate) fn ui_panes(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let area = ui.available_rect_before_wrap();
        let (count, layout) = (self.pane_count(), self.settings.pane_layout);
        let split = [self.split_ratio, self.split_ratio_down].map(|r| r.clamp(0.22, 0.78));
        let (rects, lines) = pane_places(area, count, layout, split);
        self.pane_rects.clear();
        let mut commands = Vec::new();
        for (slot, rect) in rects.into_iter().enumerate() {
            let salt = match slot {
                0 => "pane-left",
                1 => "pane-right",
                2 => "pane-third",
                _ => "pane-fourth",
            };
            if slot != self.slot {
                self.pane_rects.push((slot, rect));
            }
            let extra = self.more.iter().position(|side| side.slot == slot);
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect).id_salt(salt), |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(rect));
                commands.extend(match extra {
                    Some(i) => self.show_extra_pane(ui, i),
                    None => self.show_split_pane(ui, slot == self.slot),
                });
            });
        }
        for (line, down) in lines {
            self.pane_divider(ui, area, line, down);
        }
        ui.advance_cursor_after_rect(area);
        commands
    }

    /// The third or fourth pane. It has no previewer of its own until it is in front.
    fn show_extra_pane(&mut self, ui: &mut egui::Ui, i: usize) -> Vec<Command> {
        let mut commands = Vec::new();
        let Some(side) = self.more.get(i) else { return commands };
        let (slot, title) = (side.slot, side.tab().location.label());
        // The same way as the others, so that a click goes on when it becomes the one in front.
        ui.scope(|ui| {
            commands.extend(self.pane_heading(ui, slot, &title, false));
            let rect = ui.available_rect_before_wrap();
            if pressed_in(ui, rect) {
                commands.push(Command::FocusPane(slot));
            }
            self.swap_with_more(i);
            self.drawing_other = true;
            let theirs = self.ui_focused_pane(ui);
            let ctx = ui.ctx().clone();
            for command in theirs {
                self.handle(&ctx, command);
            }
            self.drawing_other = false;
            self.swap_with_more(i);
            self.sync_session_state();
        });
        commands
    }

    fn pane_divider(&mut self, ui: &mut egui::Ui, area: egui::Rect, line: egui::Rect, down: bool) {
        let id = ui.scope_id().with(("ferret-pane-line", down));
        let response = ui.interact(line, id, egui::Sense::drag());
        let t = theme::current(ui.ctx());
        let color = if response.hovered() || response.dragged() {
            t.accent
        } else {
            t.border
        };
        let stroke = egui::Stroke::new(1.0, color);
        let (by, ended) = if down {
            ui.painter().hline(line.x_range(), line.center().y, stroke);
            crate::states::divider_down(ui, &response, tr("Between the upper and lower folders"))
        } else {
            ui.painter().vline(line.center().x, line.y_range(), stroke);
            crate::states::divider(ui, &response, tr("Between the two folders"))
        };
        if by != 0.0 {
            let (ratio, whole) = if down {
                (&mut self.split_ratio_down, area.height())
            } else {
                (&mut self.split_ratio, area.width())
            };
            *ratio = (*ratio + by / whole.max(1.0)).clamp(0.22, 0.78);
        }
        if ended {
            self.sync_session_state();
            self.save_settings();
        }
    }
}

/// Whether the button was just pressed inside.
pub(crate) fn pressed_in(ui: &egui::Ui, rect: egui::Rect) -> bool {
    ui.input(|i| i.pointer.primary_pressed() && i.pointer.interact_pos().is_some_and(|p| rect.contains(p)))
}

/// Where each pane goes, and the lines that can be moved: with `true`, up and down.
fn pane_places(
    area: egui::Rect,
    count: usize,
    layout: PaneLayout,
    [across, down]: [f32; 2],
) -> (Vec<egui::Rect>, Vec<(egui::Rect, bool)>) {
    use egui::{Rect, pos2, vec2};
    /// Two parts of a rectangle and the line between them.
    fn cut(rect: Rect, ratio: f32, down: bool) -> [Rect; 3] {
        let (whole, least) = if down {
            (rect.height(), 120.0)
        } else {
            (rect.width(), 220.0)
        };
        let first = ((whole - GAP) * ratio)
            .clamp(least, (whole - GAP - least).max(least))
            .round();
        if down {
            let y = rect.top() + first;
            [
                Rect::from_min_max(rect.min, pos2(rect.right(), y)),
                Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), y + GAP)),
                Rect::from_min_max(pos2(rect.left(), y + GAP), rect.max),
            ]
        } else {
            let x = rect.left() + first;
            [
                Rect::from_min_max(rect.min, pos2(x, rect.bottom())),
                Rect::from_min_max(pos2(x, rect.top()), pos2(x + GAP, rect.bottom())),
                Rect::from_min_max(pos2(x + GAP, rect.top()), rect.max),
            ]
        }
    }
    let rows = layout == PaneLayout::Rows;
    if count == 2 {
        let [a, line, b] = cut(area, if rows { down } else { across }, rows);
        return (vec![a, b], vec![(line, rows)]);
    }
    if layout == PaneLayout::Auto {
        let [left, line, right] = cut(area, across, false);
        let [upper, second, lower] = cut(right, down, true);
        if count == 3 {
            return (vec![left, upper, lower], vec![(line, false), (second, true)]);
        }
        let [first, _, third] = cut(left, down, true);
        let across_all = Rect::from_min_max(pos2(area.left(), second.top()), second.max);
        return (
            vec![first, upper, third, lower],
            vec![(line, false), (across_all, true)],
        );
    }
    // In a line, all the same.
    let n = count.max(1) as f32;
    let whole = if rows { area.height() } else { area.width() };
    let size = (whole - GAP * (n - 1.0)) / n;
    let place = |i: usize| {
        let at = i as f32 * (size + GAP);
        if rows {
            Rect::from_min_size(area.min + vec2(0.0, at), vec2(area.width(), size))
        } else {
            Rect::from_min_size(area.min + vec2(at, 0.0), vec2(size, area.height()))
        }
    };
    ((0..count).map(place).collect(), Vec::new())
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
                ui.label(RichText::new(trf!("… and {x} more", x = paths.len() - 200)).color(t.text_muted));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panes_fill_the_window_without_covering_each_other() {
        let area = egui::Rect::from_min_size(egui::pos2(230.0, 40.0), egui::vec2(1000.0, 700.0));
        for layout in [PaneLayout::Auto, PaneLayout::Columns, PaneLayout::Rows] {
            for count in 2..=MOST {
                let (rects, _) = pane_places(area, count, layout, [0.6, 0.4]);
                assert_eq!(rects.len(), count);
                let mut filled = 0.0;
                for (i, rect) in rects.iter().enumerate() {
                    assert!(area.expand(0.01).contains_rect(*rect), "{layout:?} {count}: {rect:?}");
                    assert!(rects[..i].iter().all(|r| !r.shrink(1.0).intersects(*rect)));
                    filled += rect.area();
                }
                assert!(filled / area.area() > 0.97, "{layout:?} {count}");
            }
        }
    }
}
