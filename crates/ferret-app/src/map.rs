//! The disk usage map: the folder's content as rectangles whose areas are their sizes
//! (a squarified treemap), each folder in its own color with its biggest sub-folders
//! drawn inside it, and a legend listing everything by size.
//!
//! The sizes come from [`crate::sizes`]; folders appear as soon as they are measured.
use std::path::PathBuf;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, Rect, Sense, pos2, vec2};
use crisol::theme;
use ferret_core::format;
use ferret_core::treemap::{Cell, squarify};

use crate::app::App;
use crate::commands::Command;
use crate::tab::Location;

/// Items smaller than this share of the folder are grouped into one "smaller items" cell.
const MIN_SHARE: f64 = 0.002;
/// At most this many cells; the rest go into the "smaller items" cell.
const MAX_CELLS: usize = 160;
/// Sub-folders drawn inside a folder's cell.
const MAX_INNER: usize = 40;
const GAP: f32 = 1.5;

#[derive(Clone, Debug)]
struct Item {
    label: String,
    path: Option<PathBuf>,
    /// Row in the tab's visible list (folders and files of this folder).
    row: Option<usize>,
    bytes: u64,
    is_dir: bool,
    /// Index among the folders, for its color.
    hue: Option<usize>,
}

/// A distinct, theme-friendly color for the `i`th folder (golden-angle hues, so
/// neighbours never look alike).
pub fn folder_color(i: usize, dark: bool) -> Color32 {
    let hue = (0.58 + i as f32 * 0.618_034) % 1.0;
    // Gamma space: even steps of value look even.
    let (s, v) = if dark { (0.58, 0.58) } else { (0.50, 0.86) };
    egui::ecolor::HsvaGamma { h: hue, s, v, a: 1.0 }.into()
}

/// The `k`th shade of a folder color, for what is inside it.
fn shade(base: Color32, k: usize, dark: bool) -> Color32 {
    let mut hsva = egui::ecolor::HsvaGamma::from(base);
    let step = [0.0, 0.05, -0.04, 0.09, -0.07, 0.02][k % 6];
    hsva.v = (hsva.v + if dark { -0.08 } else { 0.05 } + step).clamp(0.2, 0.97);
    hsva.s = (hsva.s * 0.9).clamp(0.0, 1.0);
    hsva.into()
}

/// Black or white, whichever reads better on `fill`.
fn ink(fill: Color32) -> Color32 {
    let l = 0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if l > 150.0 {
        Color32::from_black_alpha(220)
    } else {
        Color32::from_white_alpha(235)
    }
}

fn to_rect(c: Cell) -> Rect {
    Rect::from_min_size(pos2(c.x, c.y), vec2(c.w, c.h))
}

fn to_cell(r: Rect) -> Cell {
    Cell {
        x: r.left(),
        y: r.top(),
        w: r.width(),
        h: r.height(),
    }
}

impl App {
    pub fn map_view(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        let dark = self.is_dark();
        let Some(dir) = self.tab().location.dir().map(std::path::Path::to_path_buf) else {
            ui.label("The disk usage map shows folders.");
            return;
        };
        let measuring = self.sizes.is_measuring(&dir);

        // What the folder holds, biggest first.
        let mut items = Vec::new();
        let mut waiting = 0usize;
        let tab = self.tab();
        for (row, entry) in (0..tab.visible.len()).filter_map(|r| tab.visible_entry(r).map(|e| (r, e))) {
            let bytes = if entry.is_dir() { entry.total } else { Some(entry.size) };
            match bytes {
                Some(bytes) => items.push(Item {
                    label: entry.name.clone(),
                    path: Some(entry.path.clone()),
                    row: Some(row),
                    bytes,
                    is_dir: entry.is_dir(),
                    hue: None,
                }),
                None => waiting += 1,
            }
        }
        items.sort_by_key(|i| std::cmp::Reverse(i.bytes));
        let whole: u64 = items.iter().map(|i| i.bytes).sum();
        let keep = items
            .iter()
            .take(MAX_CELLS)
            .take_while(|i| whole == 0 || i.bytes as f64 / whole as f64 >= MIN_SHARE)
            .count();
        let rest: Vec<Item> = items.split_off(keep);
        if !rest.is_empty() {
            items.push(Item {
                label: format!("{} smaller items", rest.len()),
                path: None,
                row: None,
                bytes: rest.iter().map(|i| i.bytes).sum(),
                is_dir: false,
                hue: None,
            });
        }
        for (folder_index, item) in items.iter_mut().filter(|i| i.is_dir).enumerate() {
            item.hue = Some(folder_index);
        }

        // Title: the folder, its size and what is being done.
        ui.horizontal(|ui| {
            let totals = self.sizes.totals(&dir);
            ui.label(
                egui::RichText::new(self.tab().location.label())
                    .strong()
                    .size(crate::fonts::size(ui.ctx(), 15.0)),
            );
            if let Some(totals) = totals {
                ui.label(
                    egui::RichText::new(format!(
                        "{} · {} files · {} folders",
                        format::size(totals.bytes),
                        totals.files,
                        totals.dirs
                    ))
                    .color(t.text_muted),
                );
                if totals.errors > 0 {
                    ui.label(egui::RichText::new(format!("{} unreadable", totals.errors)).color(t.warning))
                        .on_hover_text("Entries Ferret could not read are not counted.");
                }
            }
            if measuring {
                ui.label(egui::RichText::new("Measuring").color(t.text_muted));
                let (r, _) = ui.allocate_exact_size(vec2(crate::views::LOADING_DOTS_WIDTH, 12.0), Sense::hover());
                crate::views::loading_dots(ui, r.center(), t.text_muted);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Button::new("Rescan")
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .on_hover_text("Read every folder again (sizes are normally reused while folders are unchanged)")
                    .clicked()
                {
                    commands.push(Command::Rescan);
                }
                if !self.sizes.is_persistent() {
                    ui.label(egui::RichText::new("Sizes not remembered").color(t.text_muted))
                        .on_hover_text("Another Ferret window holds the size index: this one measures without it.");
                }
            });
        });
        ui.add_space(6.0);

        let body = ui.available_rect_before_wrap();
        let legend_width = if body.width() > 760.0 {
            (body.width() * 0.28).clamp(220.0, 340.0)
        } else {
            0.0
        };
        let map_rect = Rect::from_min_max(body.min, pos2(body.right() - legend_width, body.bottom()));
        ui.allocate_rect(body, Sense::hover());

        if items.is_empty() || whole == 0 {
            let msg = if waiting > 0 || measuring {
                "Measuring the folders…"
            } else {
                "Nothing here takes up space"
            };
            ui.painter().text(
                map_rect.center(),
                egui::Align2::CENTER_CENTER,
                msg,
                crate::fonts::proportional(ui.ctx(), 14.0),
                t.text_muted,
            );
            return;
        }

        let hovered_id = egui::Id::unique("ferret-map-hovered");
        let previous: Option<PathBuf> = ui.ctx().data(|d| d.get_temp(hovered_id));
        let mut hovered: Option<PathBuf> = None;
        let values: Vec<f64> = items.iter().map(|i| i.bytes as f64).collect();
        let cells = squarify(&values, to_cell(map_rect.shrink(1.0)));
        let selected = self.tab().selected.clone();
        let font = crate::fonts::proportional(ui.ctx(), 12.0);
        let small = crate::fonts::proportional(ui.ctx(), 10.5);
        let line = crate::fonts::size(ui.ctx(), 12.0) + 6.0;

        for (item, cell) in items.iter().zip(cells) {
            let rect = to_rect(cell).shrink(GAP / 2.0);
            if rect.width() < 1.0 || rect.height() < 1.0 {
                continue;
            }
            let fill = match item.hue {
                Some(i) => folder_color(i, dark),
                None if item.path.is_some() => t.surface,
                None => t.sunken,
            };
            ui.painter().rect_filled(rect, 3.0, fill);
            let id = egui::Id::unique((
                "ferret-map",
                item.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            ));
            let response = ui.interact(rect, id, Sense::click_and_drag());
            let share = format::percent(item.bytes, whole);
            let ink = ink(fill);

            // A folder big enough shows its name in a band and its content below.
            let band = item.is_dir && rect.width() >= 56.0 && rect.height() >= line * 2.2;
            if band {
                let title = format!("{}  {} · {}", item.label, format::size(item.bytes), share);
                let galley = crate::fonts::one_line(ui, &title, font.clone(), ink, rect.width() - 10.0);
                ui.painter()
                    .galley(pos2(rect.left() + 5.0, rect.top() + 3.0), galley, ink);
                let inner = Rect::from_min_max(pos2(rect.left() + 3.0, rect.top() + line), rect.max - vec2(3.0, 3.0));
                if let Some(path) = &item.path
                    && let Some(found) =
                        self.inner_cells(ui, path, item.bytes, inner, fill, dark, small.clone(), commands)
                {
                    hovered = Some(found);
                }
            } else if rect.width() >= 40.0 && rect.height() >= line {
                let galley = crate::fonts::one_line(ui, &item.label, font.clone(), ink, rect.width() - 8.0);
                let mut y = rect.center().y - galley.size().y / 2.0;
                if rect.height() >= line * 2.0 {
                    y -= line / 2.5;
                    let sub = crate::fonts::one_line(
                        ui,
                        &format!("{} · {}", format::size(item.bytes), share),
                        small.clone(),
                        ink.gamma_multiply(0.8),
                        rect.width() - 8.0,
                    );
                    ui.painter().galley(
                        pos2(rect.center().x - sub.size().x / 2.0, y + galley.size().y + 2.0),
                        sub,
                        ink,
                    );
                }
                ui.painter()
                    .galley(pos2(rect.center().x - galley.size().x / 2.0, y), galley, ink);
            }

            let is_selected = item.path.as_ref().is_some_and(|p| selected.contains(p));
            let lit = response.hovered() || (previous.is_some() && previous == item.path);
            if is_selected || lit {
                let stroke = egui::Stroke::new(
                    if is_selected { 2.5 } else { 1.5 },
                    if is_selected { t.focus } else { ink },
                );
                ui.painter().rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Inside);
            }
            if response.hovered() && hovered.is_none() {
                hovered = item.path.clone();
            }
            let tip = format!(
                "{}\n{} · {} of this folder{}",
                item.label,
                format::size(item.bytes),
                share,
                if item.is_dir {
                    "\nDouble-click to open the map of this folder"
                } else {
                    ""
                }
            );
            let label = format!("{} {}", item.label, share);
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, is_selected, &label));
            let response = response.on_hover_text(tip);
            if let (Some(row), Some(path)) = (item.row, &item.path)
                && let Some(entry) = self.tab().shown().iter().find(|e| &e.path == path).cloned()
            {
                self.row_interaction(ui, row, &entry, &response, commands);
            }
        }
        ui.ctx().data_mut(|d| match &hovered {
            Some(p) => {
                d.insert_temp(hovered_id, p.clone());
            }
            None => d.remove::<PathBuf>(hovered_id),
        });

        if legend_width > 0.0 {
            let legend = Rect::from_min_max(pos2(map_rect.right() + 10.0, body.top()), body.max);
            self.legend(ui, legend, &items, whole, waiting, previous.as_ref(), commands);
        }
    }

    /// Draws a folder's sub-folders (and its own files, as one block) inside `area`.
    /// Returns the sub-folder under the pointer.
    #[allow(clippy::too_many_arguments)]
    fn inner_cells(
        &mut self,
        ui: &mut egui::Ui,
        path: &std::path::Path,
        bytes: u64,
        area: Rect,
        base: Color32,
        dark: bool,
        font: egui::FontId,
        commands: &mut Vec<Command>,
    ) -> Option<PathBuf> {
        if area.width() < 6.0 || area.height() < 6.0 {
            return None;
        }
        let mut subs = self.sizes.subfolders(path);
        if subs.is_empty() {
            return None;
        }
        subs.sort_by_key(|s| std::cmp::Reverse(s.1.bytes));
        subs.truncate(MAX_INNER);
        let in_subs: u64 = subs.iter().map(|s| s.1.bytes).sum();
        let mut values: Vec<f64> = subs.iter().map(|s| s.1.bytes as f64).collect();
        // The folder's own files and the sub-folders left out: one plain block.
        values.push(bytes.saturating_sub(in_subs) as f64);
        let cells = squarify(&values, to_cell(area));
        let mut hovered = None;
        for (k, cell) in cells.iter().enumerate() {
            let rect = to_rect(*cell).shrink(GAP / 2.0);
            if rect.width() < 2.0 || rect.height() < 2.0 {
                continue;
            }
            let Some((sub, totals)) = subs.get(k) else {
                // The files block: a lighter wash of the folder color.
                ui.painter().rect_filled(rect, 2.0, base.gamma_multiply(0.55));
                continue;
            };
            let fill = shade(base, k, dark);
            ui.painter().rect_filled(rect, 2.0, fill);
            let name = sub
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if rect.width() >= 44.0 && rect.height() >= 16.0 {
                let ink = ink(fill);
                let galley = crate::fonts::one_line(ui, &name, font.clone(), ink, rect.width() - 6.0);
                ui.painter()
                    .galley(pos2(rect.left() + 3.0, rect.top() + 2.0), galley, ink);
            }
            let response = ui.interact(rect, egui::Id::unique(("ferret-map-inner", sub)), Sense::click());
            if response.hovered() {
                hovered = Some(sub.clone());
                ui.painter()
                    .rect_stroke(rect, 2.0, egui::Stroke::new(1.5, ink(fill)), egui::StrokeKind::Inside);
            }
            let response = response.on_hover_text(format!(
                "{name}\n{} · {} of {}\nDouble-click to open its map",
                format::size(totals.bytes),
                format::percent(totals.bytes, bytes),
                path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
            ));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            if response.double_clicked() {
                commands.push(Command::Go(Location::Dir(sub.clone())));
            }
        }
        hovered
    }

    /// Everything in the map, biggest first, with its share.
    #[allow(clippy::too_many_arguments)]
    fn legend(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        items: &[Item],
        whole: u64,
        waiting: usize,
        lit: Option<&PathBuf>,
        commands: &mut Vec<Command>,
    ) {
        let t = theme::current(ui.ctx());
        let dark = self.is_dark();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let row_h = (crate::fonts::size(child.ctx(), 12.5) * 2.6).round().max(32.0);
        egui::ScrollArea::vertical()
            .id_salt("ferret-map-legend")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                if waiting > 0 {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("{waiting} folders being measured")).color(t.text_muted));
                        let (r, _) =
                            ui.allocate_exact_size(vec2(crate::views::LOADING_DOTS_WIDTH, 12.0), Sense::hover());
                        crate::views::loading_dots(ui, r.center(), t.text_muted);
                    });
                }
                for item in items {
                    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let selected = item.path.as_ref().is_some_and(|p| self.tab().selected.contains(p));
                    if selected {
                        ui.painter().rect_filled(row, 4.0, t.selection);
                    } else if response.hovered() || lit.is_some() && lit == item.path.as_ref() {
                        ui.painter().rect_filled(row, 4.0, t.hover);
                    }
                    let swatch = match item.hue {
                        Some(i) => folder_color(i, dark),
                        None if item.path.is_some() => t.surface,
                        None => t.sunken,
                    };
                    let top = row.top() + 4.0;
                    ui.painter().rect_filled(
                        Rect::from_min_size(pos2(row.left() + 6.0, top + 3.0), vec2(10.0, 10.0)),
                        2.0,
                        swatch,
                    );
                    ui.painter().rect_stroke(
                        Rect::from_min_size(pos2(row.left() + 6.0, top + 3.0), vec2(10.0, 10.0)),
                        2.0,
                        egui::Stroke::new(1.0, t.border),
                        egui::StrokeKind::Inside,
                    );
                    let right = format!("{}  {}", format::size(item.bytes), format::percent(item.bytes, whole));
                    let mono = crate::fonts::monospace(ui.ctx(), 11.5);
                    let right_g = crate::fonts::one_line(ui, &right, mono, t.text_muted, row.width() / 2.0);
                    let right_w = right_g.size().x;
                    ui.painter()
                        .galley(pos2(row.right() - 6.0 - right_w, top), right_g, t.text_muted);
                    let name = crate::fonts::one_line(
                        ui,
                        &item.label,
                        crate::fonts::proportional(ui.ctx(), 12.5),
                        t.text,
                        row.width() - right_w - 36.0,
                    );
                    ui.painter().galley(pos2(row.left() + 22.0, top), name, t.text);
                    // The share as a bar.
                    let bar = Rect::from_min_size(
                        pos2(row.left() + 22.0, row.bottom() - 9.0),
                        vec2(row.width() - 28.0, 4.0),
                    );
                    ui.painter().rect_filled(bar, 2.0, t.sunken);
                    let frac = if whole == 0 {
                        0.0
                    } else {
                        item.bytes as f32 / whole as f32
                    };
                    ui.painter().rect_filled(
                        Rect::from_min_size(bar.min, vec2(bar.width() * frac, bar.height())),
                        2.0,
                        if item.hue.is_some() { swatch } else { t.text_muted },
                    );
                    if let (Some(row_index), Some(path)) = (item.row, &item.path)
                        && let Some(entry) = self.tab().shown().iter().find(|e| &e.path == path).cloned()
                    {
                        self.row_interaction(ui, row_index, &entry, &response, commands);
                    }
                }
            });
    }
}
