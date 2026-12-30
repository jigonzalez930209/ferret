//! The drawer below the files: what was gathered from several folders, to copy or move
//! it all to the folder in front. It opens by itself while files are dragged.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crisol::components::prelude::*;
use crisol::egui::{self, Align, Layout, Rect, RichText, Sense, StrokeKind, Vec2, pos2, vec2};
use crisol::theme;
use ferret_core::entry::Entry;
use ferret_core::i18n::tr;
use ferret_core::worker::{self, Job};
use ferret_core::{drawer, format, trf};

use crate::app::App;
use crate::button::Button;
use crate::commands::Command;
use crate::dnd::{DragKind, DropAction, PRIORITY_CELL};

/// What the drawer remembers while Ferret is open; its files are in the settings.
#[derive(Default)]
pub struct DrawerState {
    /// The files as they were last seen, or `None` when they are gone.
    seen: HashMap<PathBuf, Option<Entry>>,
    looking: Option<Job<HashMap<PathBuf, Option<Entry>>>>,
    looked: Option<Instant>,
    /// What is being dragged came out of the drawer.
    pub(crate) dragged: bool,
    /// Being moved out of it: they leave when they arrive.
    pub(crate) leaving: HashSet<PathBuf>,
}

const CHIP: Vec2 = vec2(168.0, 30.0);

impl App {
    /// Whether files that could be gathered are over the window.
    fn gathering(&self) -> bool {
        self.settings.drawer_on_drag && self.dnd.drag_kind() == Some(DragKind::Files) && !self.drawer.dragged
    }

    /// The height of the drawer, or 0 while it is closed.
    pub(crate) fn drawer_height(&self, ctx: &egui::Context) -> f32 {
        if self.chooser.is_some() {
            return 0.0;
        }
        let line = crate::fonts::size(ctx, 13.0);
        if self.settings.drawer_open {
            (line * 2.0 + CHIP.y + 26.0).round()
        } else if self.gathering() {
            (line * 2.0 + 12.0).round()
        } else {
            0.0
        }
    }

    pub(crate) fn gather(&mut self, paths: &[PathBuf]) {
        // Only files with a place of their own: not those in an archive or a server.
        let real: Vec<PathBuf> = paths
            .iter()
            .filter(|p| std::fs::symlink_metadata(p).is_ok())
            .cloned()
            .collect();
        if real.is_empty() {
            if !paths.is_empty() {
                self.toasts.info(tr("Only files of this computer can go in the drawer"));
            }
            return;
        }
        if drawer::add(&mut self.settings.drawer, &real) == 0 {
            self.toasts.info(tr("Already in the drawer"));
        }
        self.settings.drawer_open = true;
        self.save_settings();
    }

    /// Copies or moves all that is in the drawer to the folder in front.
    pub(crate) fn empty_drawer_here(&mut self, op: ferret_copy::Op) {
        let Some(dest) = self.current_dir() else {
            self.toasts.info(tr("Open the folder where the files go"));
            return;
        };
        let plan = crate::dnd::plan_move(&self.settings.drawer, &dest);
        if plan.into_self {
            self.toasts.warning(tr("Cannot move a folder into itself"));
        }
        if plan.accepted.is_empty() {
            if plan.same_place {
                self.toasts
                    .info(tr("The files of the drawer are in this folder already"));
            }
            return;
        }
        if op == ferret_copy::Op::Move {
            self.drawer.leaving.extend(plan.accepted.iter().cloned());
        }
        self.start_copy(op, plan.accepted, dest);
    }

    /// A file was moved or renamed. One that went out of the drawer leaves it; the others are
    /// followed.
    pub(crate) fn drawer_moved(&mut self, from: &Path, to: &Path) {
        if self.drawer.leaving.remove(from) {
            self.settings.drawer.retain(|p| p != from);
        } else {
            drawer::follow(&mut self.settings.drawer, from, to);
        }
    }

    /// Looks every two seconds, outside the window's thread, whether the files are still there.
    pub(crate) fn poll_drawer(&mut self, ctx: &egui::Context) {
        if self.dnd.drag_kind().is_none() {
            self.drawer.dragged = false;
        }
        if let Some(seen) = self.drawer.looking.as_ref().and_then(|job| job.drain().pop()) {
            self.drawer.seen = seen;
            self.drawer.looking = None;
        }
        if !self.settings.drawer_open || self.settings.drawer.is_empty() {
            return;
        }
        let every = Duration::from_secs(2);
        let new = self.settings.drawer.iter().any(|p| !self.drawer.seen.contains_key(p));
        let due = new || self.drawer.looked.is_none_or(|at| at.elapsed() >= every);
        if due && self.drawer.looking.is_none() {
            let paths = self.settings.drawer.clone();
            self.drawer.looked = Some(Instant::now());
            self.drawer.looking = Some(worker::spawn("drawer", self.waker.clone(), move |out, _| {
                let read = |p: PathBuf| {
                    let entry = Entry::from_path(&p, false).ok();
                    (p, entry)
                };
                out.send(paths.into_iter().map(read).collect());
            }));
        }
        ctx.request_repaint_after(every);
    }

    pub(crate) fn ui_drawer(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let t = theme::current(ui.ctx());
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, t.surface);
        ui.painter()
            .hline(rect.x_range(), rect.top(), egui::Stroke::new(1.0, t.border));
        if !self.drawer.dragged {
            self.dnd.register_rect(
                ui,
                rect,
                DropAction::Gather,
                PRIORITY_CELL,
                egui::CornerRadius::ZERO,
                tr("Drawer"),
            );
        }
        if !self.settings.drawer_open {
            let hint = tr("Drop here to gather files in the drawer");
            let zone = rect.shrink2(vec2(8.0, 5.0));
            ui.painter()
                .rect_stroke(zone, 6, egui::Stroke::new(1.0, t.border), StrokeKind::Inside);
            ui.painter().text(
                zone.center(),
                egui::Align2::CENTER_CENTER,
                hint,
                crate::fonts::proportional(ui.ctx(), 13.0),
                t.text_muted,
            );
            return commands;
        }
        let mut inside = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(10.0, 6.0)))
                .layout(Layout::top_down(Align::Min)),
        );
        self.drawer_heading(&mut inside, &mut commands);
        inside.add_space(4.0);
        if self.settings.drawer.is_empty() {
            inside.label(
                RichText::new(tr(
                    "Drag files here from any folder, then copy or move them all to another one.",
                ))
                .color(t.text_muted),
            );
        } else {
            self.drawer_chips(&mut inside, &mut commands);
        }
        commands
    }

    fn drawer_heading(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let n = self.settings.drawer.len();
        let has_dir = self.current_dir().is_some();
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Drawer")).strong());
            if n > 0 {
                ui.label(format::items(n as u64));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if crisol::close_glyph(ui, 14.0, tr("Close the Drawer")) {
                    commands.push(Command::ToggleDrawer);
                }
                let mut button = |label, variant, on, command| {
                    let clicked = Button::new(label)
                        .size(Size::Sm)
                        .variant(variant)
                        .enabled(on)
                        .show(ui)
                        .clicked();
                    if clicked {
                        commands.push(command);
                    }
                };
                button(tr("Empty"), ButtonVariant::Ghost, n > 0, Command::ClearDrawer);
                let ready = n > 0 && has_dir;
                button(
                    tr("Move All Here"),
                    ButtonVariant::Secondary,
                    ready,
                    Command::DrawerMoveHere,
                );
                button(
                    tr("Copy All Here"),
                    ButtonVariant::Primary,
                    ready,
                    Command::DrawerCopyHere,
                );
            });
        });
    }

    fn drawer_chips(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let light = !self.is_dark();
        let paths = self.settings.drawer.clone();
        let mut take = None;
        egui::ScrollArea::horizontal()
            .id_salt("ferret-drawer")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (i, path) in paths.iter().enumerate() {
                        if self.drawer_chip(ui, path, light, commands) {
                            take = Some(i);
                        }
                    }
                });
            });
        if let Some(i) = take {
            self.settings.drawer.remove(i);
            self.save_settings();
        }
    }

    /// One file of the drawer. True when it is taken out.
    fn drawer_chip(&mut self, ui: &mut egui::Ui, path: &Path, light: bool, commands: &mut Vec<Command>) -> bool {
        let t = theme::current(ui.ctx());
        let (_, rect) = ui.allocate_space(CHIP);
        if !ui.is_rect_visible(rect) {
            return false;
        }
        let id = ui.scope_id().with(("drawer", path));
        let chip = ui.interact(rect, id, Sense::click_and_drag());
        // Not looked at yet: as if it was there.
        let seen = self.drawer.seen.get(path);
        let gone = seen.is_some_and(Option::is_none);
        let entry = seen.cloned().flatten();
        let name = path
            .file_name()
            .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        chip.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, trf!("In the drawer: {name}", name = name))
        });
        let fill = if chip.hovered() { t.hover } else { t.surface_raised };
        ui.painter()
            .rect(rect, 6, fill, egui::Stroke::new(1.0, t.border), StrokeKind::Inside);
        if chip.has_focus() {
            crate::states::paint_focus_ring(ui, rect, 6);
        }
        if let Some((tex, tint)) = entry
            .as_ref()
            .and_then(|e| crate::views::file_icon(&mut self.icons, ui.ctx(), e, light, 16.0))
        {
            let at = Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(16.0));
            ui.painter().image(tex.id(), at, crisol::FULL_UV, tint);
        }
        // A file that is gone is told apart until it is taken out.
        let color = if gone { t.danger } else { t.text };
        let font = crate::fonts::proportional(ui.ctx(), 12.5);
        let galley = crate::fonts::one_line(ui, &name, font, color, rect.width() - 56.0);
        ui.painter().galley(
            pos2(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
        let cross = Rect::from_center_size(pos2(rect.right() - 14.0, rect.center().y), Vec2::splat(18.0));
        let out = ui.interact(cross, id.with("out"), Sense::click());
        out.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                trf!("Take {name} out of the drawer", name = name),
            )
        });
        let cross_color = if out.hovered() || out.has_focus() {
            t.text
        } else {
            t.text_muted
        };
        self.icons.paint(ui, "x", cross.center(), 12.0, cross_color);
        if chip.drag_started_by(egui::PointerButton::Primary) {
            self.drawer.dragged = true;
            self.dnd.start_local(ui.ctx(), vec![path.to_path_buf()]);
        }
        let place = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
        let chip = chip.on_hover_text(if gone {
            trf!("It is not in {place} anymore", place = place)
        } else {
            place
        });
        if chip.clicked() && !gone {
            commands.push(Command::Reveal(path.to_path_buf()));
        }
        out.clicked()
    }
}
