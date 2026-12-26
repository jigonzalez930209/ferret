//! The disk usage visualizer: Treemap, Concentric Rings (Baobab-style sunburst),
//! Icicle / Flame cascade, and Packed Proportional Bubbles, paired with a synced legend.
//!
//! The sizes come from [`crate::sizes`]; folders appear as soon as they are measured.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::{Path, PathBuf};

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, Rect, Sense, pos2, vec2};
use crisol::theme;
use ferret_core::format;
use ferret_core::treemap::{Cell, squarify};
use ferret_core::usage_chart::{
    TreeNode, arc_polygon_points, hit_test_arc, icicle_layout, pack_bubbles, sunburst_layout,
};

use crate::app::App;
use crate::commands::Command;
use crate::dnd::{DropAction, DropTarget, PRIORITY_CELL, PRIORITY_INNER};
use crate::tab::Location;

/// Items smaller than this share of the folder are grouped into one "smaller items" cell.
const MIN_SHARE: f64 = 0.002;
/// Always keep at least this many top items individual so large flat folders never
/// collapse 100% into a single "smaller items" block.
const MIN_KEEP: usize = 24;
/// At most this many cells; the rest go into the "smaller items" cell.
const MAX_CELLS: usize = 160;
/// Sub-folders drawn inside a folder's cell.
const MAX_INNER: usize = 40;
/// Maximum ring / icicle hierarchy depth.
const MAX_HIER_DEPTH: usize = 4;
const GAP: f32 = 1.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MapMode {
    #[default]
    Treemap,
    Rings,
    Icicle,
    Bubbles,
}

impl MapMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Treemap => "treemap",
            Self::Rings => "rings",
            Self::Icicle => "icicle",
            Self::Bubbles => "bubbles",
        }
    }

    pub fn from_name(s: &str) -> Self {
        match s {
            "rings" => Self::Rings,
            "icicle" => Self::Icicle,
            "bubbles" => Self::Bubbles,
            _ => Self::Treemap,
        }
    }
}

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

/// Flattened metadata for every node in a multi-level hierarchy (`Rings` / `Icicle`).
#[derive(Clone, Debug)]
struct HierNode {
    label: String,
    path: Option<PathBuf>,
    row: Option<usize>,
    bytes: u64,
    is_dir: bool,
    color: Color32,
}

/// A distinct, theme-friendly color for the `i`th folder (golden-angle hues, so
/// neighbours never look alike).
pub fn folder_color(i: usize, dark: bool) -> Color32 {
    let hue = (0.58 + i as f32 * 0.618_034) % 1.0;
    // Gamma space: even steps of value look even.
    let (s, v) = if dark { (0.58, 0.58) } else { (0.50, 0.86) };
    egui::ecolor::HsvaGamma { h: hue, s, v, a: 1.0 }.into()
}

/// A distinct, theme-friendly color for the `i`th file.
pub fn file_color(i: usize, dark: bool) -> Color32 {
    let hue = (0.58 + i as f32 * 0.618_034) % 1.0;
    let (s, v) = if dark { (0.48, 0.54) } else { (0.44, 0.82) };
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

fn item_fill(item: &Item, dark: bool, t: &crisol::Theme) -> Color32 {
    match item.hue {
        Some(i) if item.is_dir => folder_color(i, dark),
        Some(i) => file_color(i, dark),
        None => t.sunken,
    }
}

impl App {
    pub fn map_view(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        let Some(dir) = self.tab().location.dir().map(Path::to_path_buf) else {
            ui.label(tr("The disk usage map shows folders."));
            return;
        };
        let measuring = self.sizes.is_measuring(&dir);

        // What the folder holds, biggest first.
        let mut items = Vec::new();
        let mut waiting = 0usize;
        let mut left_out = 0usize;
        let rules = self.sizes.rules_inside(&dir);
        let tab = self.tab();
        for (row, entry) in (0..tab.visible.len()).filter_map(|r| tab.visible_entry(r).map(|e| (r, e))) {
            if rules.skips(&entry.path, &entry.name) {
                left_out += 1;
                continue;
            }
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
            .count()
            .max(MIN_KEEP.min(items.len()));
        let rest: Vec<Item> = items.split_off(keep);
        if !rest.is_empty() {
            items.push(Item {
                label: trf!("{n} smaller items", n = rest.len()),
                path: None,
                row: None,
                bytes: rest.iter().map(|i| i.bytes).sum(),
                is_dir: false,
                hue: None,
            });
        }
        for (idx, item) in items.iter_mut().filter(|i| i.path.is_some()).enumerate() {
            item.hue = Some(idx);
        }

        // Title: responsive bar — right-hand icon group first so left text never overlaps it.
        let totals = self.sizes.totals(&dir);
        let bar_width = ui.available_width();
        let compact = bar_width < 600.0;
        let folder_label = self.tab().location.label();
        let stats_text = totals.map(|tot| {
            let mut stats = trf!(
                "{size} · {files} files · {dirs} folders",
                size = format::size(tot.bytes),
                files = tot.files,
                dirs = tot.dirs
            );
            if left_out > 0 {
                stats += " · ";
                stats += &trf!("{n} left out", n = left_out);
            }
            stats
        });
        let stats_hint = |r: egui::Response| {
            if left_out > 0 {
                r.on_hover_text(tr("Settings › General › Disk usage says what is left out."));
            }
        };
        let unreadable = totals.map_or(0, |tot| tot.errors);
        let persistent = self.sizes.is_persistent();

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let rescan = IconButton::new("refresh-cw", tr("Rescan folder sizes")).show(ui, &mut self.icons);
                if rescan.clicked() {
                    self.anim.ripple(rescan.rect.center(), t.accent, ui.input(|i| i.time));
                    commands.push(Command::Rescan);
                }
                let report = IconButton::new(
                    "clipboard-list",
                    tr("Usage report: kinds, largest and old files, changes"),
                )
                .active(self.usage.open)
                .show(ui, &mut self.icons);
                if report.clicked() {
                    self.usage.open = !self.usage.open;
                }
                ui.add_space(4.0);
                let (div, _) = ui.allocate_exact_size(vec2(1.0, 16.0), Sense::hover());
                ui.painter()
                    .vline(div.center().x, div.y_range(), egui::Stroke::new(1.0, t.border));
                ui.add_space(4.0);
                for (mode, icon, tip) in [
                    (MapMode::Bubbles, "bubbles", tr("Packed bubbles")),
                    (MapMode::Icicle, "bar-chart-horizontal", tr("Icicle cascade")),
                    (MapMode::Rings, "disc", tr("Rings chart (sunburst)")),
                    (MapMode::Treemap, "layout-dashboard", tr("Treemap")),
                ] {
                    let mode_btn = IconButton::new(icon, tip)
                        .active(self.map_mode == mode)
                        .show(ui, &mut self.icons);
                    if mode_btn.clicked() {
                        let now = ui.input(|i| i.time);
                        self.map_mode = mode;
                        self.sync_session_state();
                        self.save_settings();
                        self.anim.ripple(mode_btn.rect.center(), t.accent, now);
                        self.anim.trigger_map_enter(now);
                    }
                }
                if !compact && !persistent {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(tr("Not remembered"))
                            .size(crate::fonts::size(ui.ctx(), 11.5))
                            .color(t.text_muted),
                    )
                    .on_hover_text(tr(
                        "Another Ferret window holds the size index: this one measures without it.",
                    ));
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if dir.parent().is_some()
                        && IconButton::new("arrow-up", tr("Parent folder"))
                            .show(ui, &mut self.icons)
                            .clicked()
                    {
                        commands.push(Command::Up);
                    }
                    let avail = ui.available_width();
                    let title_max = if compact {
                        avail
                    } else {
                        (avail * 0.45).max(80.0).min(avail)
                    };
                    let title_font = crate::fonts::proportional(ui.ctx(), 15.0);
                    let title_g = crate::fonts::one_line(ui, &folder_label, title_font, t.text, title_max);
                    let (trect, _) = ui.allocate_exact_size(title_g.size(), Sense::hover());
                    ui.painter().galley(trect.min, title_g, t.text);

                    if !compact {
                        if let Some(stats) = &stats_text {
                            let dots_w = if measuring {
                                crate::views::LOADING_DOTS_WIDTH + 6.0
                            } else {
                                0.0
                            };
                            let stats_max = (ui.available_width() - dots_w - 4.0).max(0.0);
                            if stats_max > 40.0 {
                                let sg = crate::fonts::one_line(
                                    ui,
                                    stats,
                                    crate::fonts::proportional(ui.ctx(), 12.5),
                                    t.text_muted,
                                    stats_max,
                                );
                                let (srect, r) = ui.allocate_exact_size(sg.size(), Sense::hover());
                                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, stats));
                                stats_hint(r);
                                ui.painter().galley(srect.min, sg, t.text_muted);
                            }
                        }
                        if measuring && ui.available_width() >= crate::views::LOADING_DOTS_WIDTH {
                            let (r, _) =
                                ui.allocate_exact_size(vec2(crate::views::LOADING_DOTS_WIDTH, 12.0), Sense::hover());
                            crate::views::loading_dots(ui, r.center(), t.text_muted);
                        }
                    }
                });
            });
        });
        if compact && (stats_text.is_some() || measuring || unreadable > 0 || !persistent) {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(stats) = &stats_text {
                    stats_hint(
                        ui.label(
                            egui::RichText::new(stats)
                                .size(crate::fonts::size(ui.ctx(), 12.0))
                                .color(t.text_muted),
                        ),
                    );
                }
                if unreadable > 0 {
                    ui.label(
                        egui::RichText::new(trf!("{unreadable} unreadable", unreadable = unreadable))
                            .size(crate::fonts::size(ui.ctx(), 12.0))
                            .color(t.warning),
                    )
                    .on_hover_text(tr("Entries Ferret could not read are not counted."));
                }
                if measuring {
                    ui.label(
                        egui::RichText::new(tr("Measuring"))
                            .size(crate::fonts::size(ui.ctx(), 12.0))
                            .color(t.text_muted),
                    );
                    let (r, _) = ui.allocate_exact_size(vec2(crate::views::LOADING_DOTS_WIDTH, 12.0), Sense::hover());
                    crate::views::loading_dots(ui, r.center(), t.text_muted);
                }
                if !persistent {
                    ui.label(
                        egui::RichText::new(tr("Sizes not remembered"))
                            .size(crate::fonts::size(ui.ctx(), 11.5))
                            .color(t.text_muted),
                    )
                    .on_hover_text(tr(
                        "Another Ferret window holds the size index: this one measures without it.",
                    ));
                }
            });
        }
        ui.add_space(6.0);
        if self.usage.open {
            self.ui_usage_report(ui, &dir, commands);
            return;
        }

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
                tr("Measuring the folders…")
            } else {
                tr("Nothing here takes up space")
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
        let (scale, animating) = self.anim.map_scale(ui.input(|i| i.time), self.theme.reduced_motion());
        if animating {
            ui.ctx().request_repaint();
        }
        let anim_rect = if (scale - 1.0).abs() > 0.001 {
            Rect::from_center_size(map_rect.center(), map_rect.size() * scale)
        } else {
            map_rect
        };
        let mut hovered = match self.map_mode {
            MapMode::Treemap => self.draw_treemap(ui, anim_rect, &items, whole, previous.as_ref(), commands),
            MapMode::Rings => self.draw_rings(ui, anim_rect, &dir, &items, whole, previous.as_ref(), commands),
            MapMode::Icicle => self.draw_icicle(ui, anim_rect, &dir, &items, whole, previous.as_ref(), commands),
            MapMode::Bubbles => self.draw_bubbles(ui, anim_rect, &items, whole, previous.as_ref(), commands),
        };

        if legend_width > 0.0 {
            let divider_x = map_rect.right() + 5.0;
            ui.painter().line_segment(
                [pos2(divider_x, body.top()), pos2(divider_x, body.bottom())],
                egui::Stroke::new(1.0, t.border),
            );
            let legend = Rect::from_min_max(pos2(map_rect.right() + 10.0, body.top()), body.max);
            if let Some(leg_hovered) = self.legend(ui, legend, &items, whole, waiting, previous.as_ref(), commands)
                && hovered.is_none()
            {
                hovered = Some(leg_hovered);
            }
        }

        ui.ctx().data_mut(|d| match &hovered {
            Some(p) => {
                d.insert_temp(hovered_id, p.clone());
            }
            None => d.remove::<PathBuf>(hovered_id),
        });
    }

    fn draw_treemap(
        &mut self,
        ui: &mut egui::Ui,
        map_rect: Rect,
        items: &[Item],
        whole: u64,
        previous: Option<&PathBuf>,
        commands: &mut Vec<Command>,
    ) -> Option<PathBuf> {
        let t = theme::current(ui.ctx());
        let dark = self.is_dark();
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
            let fill = item_fill(item, dark, &t);
            ui.painter().rect_filled(rect, 3.0, fill);
            let id = egui::Id::unique((
                "ferret-map",
                item.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            ));
            let response = ui.interact(rect, id, Sense::click_and_drag());
            let share = format::percent(item.bytes, whole);
            let ink = ink(fill);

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
            let lit = response.hovered() || (previous.is_some() && previous == item.path.as_ref());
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
            let tip = trf!(
                "{what}\n{size} · {share} of this folder{x}",
                what = item.label,
                size = format::size(item.bytes),
                share = share,
                x = if item.is_dir {
                    tr("\nDouble-click to open the map of this folder")
                } else {
                    ""
                }
            );
            let label = format!("{} {}", item.label, share);
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, is_selected, &label));
            let response = response.on_hover_text(tip);
            if item.is_dir
                && let Some(path) = &item.path
            {
                self.dnd.register_target(DropTarget::rect(
                    rect,
                    DropAction::MoveInto(path.clone()),
                    PRIORITY_CELL,
                    egui::CornerRadius::same(3),
                    &item.label,
                ));
            }
            if let (Some(row), Some(path)) = (item.row, &item.path)
                && let Some(entry) = self.tab().shown().iter().find(|e| &e.path == path).cloned()
            {
                self.row_interaction(ui, row, &entry, &response, commands);
            }
        }
        hovered
    }

    fn build_sub_nodes(
        &self,
        path: &Path,
        parent_bytes: u64,
        base: Color32,
        dark: bool,
        depth: usize,
        meta: &mut Vec<HierNode>,
    ) -> Vec<TreeNode> {
        if depth >= MAX_HIER_DEPTH {
            return Vec::new();
        }
        let mut subs = self.sizes.subfolders(path);
        if subs.is_empty() {
            return Vec::new();
        }
        subs.sort_by_key(|s| std::cmp::Reverse(s.1.bytes));
        subs.truncate(MAX_INNER);
        let mut nodes = Vec::new();
        let mut in_subs = 0u64;
        for (k, (sub_path, totals)) in subs.into_iter().enumerate() {
            if totals.bytes == 0 {
                continue;
            }
            in_subs = in_subs.saturating_add(totals.bytes);
            let fill = shade(base, k, dark);
            let name = sub_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let id = meta.len();
            meta.push(HierNode {
                label: name,
                path: Some(sub_path.clone()),
                row: None,
                bytes: totals.bytes,
                is_dir: true,
                color: fill,
            });
            let children = self.build_sub_nodes(&sub_path, totals.bytes, fill, dark, depth + 1, meta);
            nodes.push(TreeNode {
                id,
                value: totals.bytes,
                children,
            });
        }
        let own_files = parent_bytes.saturating_sub(in_subs);
        if own_files > 0 && !nodes.is_empty() {
            let id = meta.len();
            meta.push(HierNode {
                label: tr("Files in folder").into(),
                path: None,
                row: None,
                bytes: own_files,
                is_dir: false,
                color: base.gamma_multiply(0.55),
            });
            nodes.push(TreeNode {
                id,
                value: own_files,
                children: Vec::new(),
            });
        }
        nodes
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_rings(
        &mut self,
        ui: &mut egui::Ui,
        map_rect: Rect,
        dir: &Path,
        items: &[Item],
        whole: u64,
        previous: Option<&PathBuf>,
        commands: &mut Vec<Command>,
    ) -> Option<PathBuf> {
        let t = theme::current(ui.ctx());
        let dark = self.is_dark();
        let mut meta = Vec::new();
        let roots = items
            .iter()
            .filter(|i| i.bytes > 0)
            .map(|item| {
                let color = item_fill(item, dark, &t);
                let id = meta.len();
                meta.push(HierNode {
                    label: item.label.clone(),
                    path: item.path.clone(),
                    row: item.row,
                    bytes: item.bytes,
                    is_dir: item.is_dir,
                    color,
                });
                let children = item
                    .path
                    .as_ref()
                    .filter(|_| item.is_dir)
                    .map(|p| self.build_sub_nodes(p, item.bytes, color, dark, 1, &mut meta))
                    .unwrap_or_default();
                TreeNode {
                    id,
                    value: item.bytes,
                    children,
                }
            })
            .collect::<Vec<_>>();

        let depth_levels = max_tree_depth(&roots).clamp(1, 4);
        let radius = (map_rect.width().min(map_rect.height()) * 0.46).max(40.0);
        let inner_r = (radius * 0.25).clamp(32.0, 74.0);
        let ring_w = ((radius - inner_r) / depth_levels as f32).max(14.0);
        let center = map_rect.center();
        let sectors = sunburst_layout(&roots, whole, inner_r, ring_w, depth_levels, 0.025);

        let response = ui.interact(map_rect, egui::Id::unique("ferret-rings-canvas"), Sense::click());
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let hit_idx = pointer.and_then(|pos| {
            sectors
                .iter()
                .position(|s| hit_test_arc(pos.x, pos.y, center.x, center.y, s))
        });

        let selected = self.tab().selected.clone();
        let bg_stroke = egui::Stroke::new(1.5, t.background);
        let mut hovered_path: Option<PathBuf> = None;
        let mut hovered_node: Option<&HierNode> = None;
        let mut pending_labels: Vec<(egui::Pos2, std::sync::Arc<egui::Galley>, Color32)> = Vec::new();

        for (idx, sector) in sectors.iter().enumerate() {
            let Some(node) = meta.get(sector.id) else {
                continue;
            };
            let is_hit = hit_idx == Some(idx);
            let is_synced = previous.is_some() && previous == node.path.as_ref();
            let is_selected = node.path.as_ref().is_some_and(|p| selected.contains(p));
            if is_hit {
                hovered_path = node.path.clone();
                hovered_node = Some(node);
            }
            let fill = if is_hit || is_synced {
                node.color.gamma_multiply(1.12)
            } else {
                node.color
            };
            let pts: Vec<egui::Pos2> = arc_polygon_points(center.x, center.y, sector, 0.08)
                .into_iter()
                .map(|[x, y]| pos2(x, y))
                .collect();
            let stroke = if is_selected {
                egui::Stroke::new(2.2, t.focus)
            } else if is_hit || is_synced {
                egui::Stroke::new(1.8, ink(fill))
            } else {
                bg_stroke
            };
            // An annular arc sector is concave for spans > 180 deg, so tessellate it as
            // a quad strip mesh instead of `Shape::convex_polygon`.
            ui.painter().add(arc_sector_mesh(&pts, fill));
            ui.painter().add(egui::Shape::closed_line(pts, stroke));
            if node.is_dir
                && let Some(path) = &node.path
            {
                self.dnd.register_target(DropTarget::arc(
                    center,
                    *sector,
                    DropAction::MoveInto(path.clone()),
                    PRIORITY_CELL,
                    &node.label,
                ));
            }

            // Defer labels until after the center hub so the hub never clips text, and
            // size horizontal labels to fit cleanly inside the visible ring thickness.
            let mid_r = (sector.inner_r + sector.outer_r) * 0.5;
            let span = sector.end_angle - sector.start_angle;
            let arc_len = span * mid_r;
            if arc_len >= 40.0 && ring_w >= 24.0 {
                let mid_a = (sector.start_angle + sector.end_angle) * 0.5;
                let (sin, cos) = mid_a.sin_cos();
                let pos = pos2(center.x + mid_r * cos, center.y + mid_r * sin);
                // On left/right sides (`|cos|` near 1) horizontal text crosses the ring
                // radially; on top/bottom (`|sin|` near 1) it runs along the arc chord.
                let chord = (2.0 * mid_r * (span.min(std::f32::consts::PI) * 0.5).sin()).max(0.0);
                let horiz_budget = ring_w * cos.abs() + chord * sin.abs();
                let max_w = (horiz_budget - 10.0).min(arc_len - 10.0);
                if max_w >= 26.0 {
                    let text_ink = ink(fill);
                    let galley = crate::fonts::one_line(
                        ui,
                        &node.label,
                        crate::fonts::proportional(ui.ctx(), 11.0),
                        text_ink,
                        max_w,
                    );
                    let text_pos = pos - galley.size() * 0.5;
                    let text_rect = Rect::from_min_size(text_pos, galley.size());
                    // Only draw if the label center box clears the inner hub circle.
                    let nearest = pos2(
                        center.x.clamp(text_rect.min.x, text_rect.max.x),
                        center.y.clamp(text_rect.min.y, text_rect.max.y),
                    );
                    if (nearest - center).length() >= sector.inner_r + 1.0 {
                        pending_labels.push((text_pos, galley, text_ink));
                    }
                }
            }
        }

        // Center hub: displays current folder or hovered slice; clicking goes Up.
        let hub_rect = Rect::from_center_size(center, vec2(inner_r * 1.9, inner_r * 1.9));
        let hub_hovered = pointer.is_some_and(|p| (p - center).length() <= inner_r);
        ui.painter().circle_filled(
            center,
            inner_r - 2.0,
            if hub_hovered { t.hover } else { t.surface_raised },
        );
        ui.painter()
            .circle_stroke(center, inner_r - 2.0, egui::Stroke::new(1.2, t.border));

        for (text_pos, galley, text_ink) in pending_labels {
            ui.painter().galley(text_pos, galley, text_ink);
        }

        let (hub_title, hub_sub) = if let Some(node) = hovered_node {
            (
                node.label.clone(),
                format!("{} · {}", format::size(node.bytes), format::percent(node.bytes, whole)),
            )
        } else {
            (
                dir.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "/".into()),
                format::size(whole),
            )
        };
        let t_galley = crate::fonts::one_line(
            ui,
            &hub_title,
            crate::fonts::proportional(ui.ctx(), 12.0),
            t.text,
            inner_r * 1.6,
        );
        let s_galley = crate::fonts::one_line(
            ui,
            &hub_sub,
            crate::fonts::monospace(ui.ctx(), 10.5),
            t.text_muted,
            inner_r * 1.6,
        );
        ui.painter().galley(
            pos2(center.x - t_galley.size().x * 0.5, center.y - t_galley.size().y - 1.0),
            t_galley,
            t.text,
        );
        ui.painter().galley(
            pos2(center.x - s_galley.size().x * 0.5, center.y + 2.0),
            s_galley,
            t.text_muted,
        );

        if hub_hovered && response.clicked() && dir.parent().is_some() {
            commands.push(Command::Up);
        } else if let Some(idx) = hit_idx
            && let Some(sector) = sectors.get(idx)
            && let Some(node) = meta.get(sector.id)
        {
            self.handle_hier_interaction(ui, node, whole, &response, commands);
        } else {
            let _ = hub_rect;
        }
        hovered_path
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_icicle(
        &mut self,
        ui: &mut egui::Ui,
        map_rect: Rect,
        dir: &Path,
        items: &[Item],
        whole: u64,
        previous: Option<&PathBuf>,
        commands: &mut Vec<Command>,
    ) -> Option<PathBuf> {
        let t = theme::current(ui.ctx());
        let dark = self.is_dark();
        let mut meta = Vec::new();
        let roots = items
            .iter()
            .filter(|i| i.bytes > 0)
            .map(|item| {
                let color = item_fill(item, dark, &t);
                let id = meta.len();
                meta.push(HierNode {
                    label: item.label.clone(),
                    path: item.path.clone(),
                    row: item.row,
                    bytes: item.bytes,
                    is_dir: item.is_dir,
                    color,
                });
                let children = item
                    .path
                    .as_ref()
                    .filter(|_| item.is_dir)
                    .map(|p| self.build_sub_nodes(p, item.bytes, color, dark, 1, &mut meta))
                    .unwrap_or_default();
                TreeNode {
                    id,
                    value: item.bytes,
                    children,
                }
            })
            .collect::<Vec<_>>();

        let inner = map_rect.shrink(2.0);
        let row_h = ((inner.height() / 5.0).clamp(28.0, 68.0)).floor();
        // Root summary bar at row 0.
        let root_rect = Rect::from_min_size(inner.min, vec2(inner.width(), row_h - 2.0));
        ui.painter().rect_filled(root_rect, 3.0, t.surface_raised);
        ui.painter().rect_stroke(
            root_rect,
            3.0,
            egui::Stroke::new(1.0, t.border),
            egui::StrokeKind::Inside,
        );
        let root_name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "/".into());
        let root_label = format!("{root_name}  ·  {} (100%)", format::size(whole));
        let root_galley = crate::fonts::one_line(
            ui,
            &root_label,
            crate::fonts::proportional(ui.ctx(), 12.5),
            t.text,
            root_rect.width() - 16.0,
        );
        ui.painter().galley(
            pos2(
                root_rect.left() + 8.0,
                root_rect.center().y - root_galley.size().y * 0.5,
            ),
            root_galley,
            t.text,
        );
        if dir.parent().is_some()
            && ui
                .interact(root_rect, egui::Id::unique("ferret-icicle-root"), Sense::click())
                .on_hover_text(tr("Click to go to parent folder"))
                .clicked()
        {
            commands.push(Command::Up);
        }

        let child_area = Rect::from_min_max(pos2(inner.left(), inner.top() + row_h), inner.max);
        let bars = icicle_layout(&roots, whole, to_cell(child_area), row_h, 4, 2.0);
        let selected = self.tab().selected.clone();
        let font = crate::fonts::proportional(ui.ctx(), 11.5);
        let mut hovered: Option<PathBuf> = None;

        for bar in &bars {
            let Some(node) = meta.get(bar.id) else {
                continue;
            };
            let rect = to_rect(bar.cell).shrink(1.0);
            if rect.width() < 1.5 || rect.height() < 4.0 {
                continue;
            }
            ui.painter().rect_filled(rect, 3.0, node.color);
            let resp = ui.interact(
                rect,
                egui::Id::unique(("ferret-icicle", bar.id, bar.depth)),
                Sense::click(),
            );
            let is_selected = node.path.as_ref().is_some_and(|p| selected.contains(p));
            let is_lit = resp.hovered() || (previous.is_some() && previous == node.path.as_ref());
            let text_ink = ink(node.color);
            if is_selected || is_lit {
                ui.painter().rect_stroke(
                    rect,
                    3.0,
                    egui::Stroke::new(
                        if is_selected { 2.2 } else { 1.5 },
                        if is_selected { t.focus } else { text_ink },
                    ),
                    egui::StrokeKind::Inside,
                );
            }
            if rect.width() >= 48.0 {
                let text = format!(
                    "{} · {} ({})",
                    node.label,
                    format::size(node.bytes),
                    format::percent(node.bytes, whole)
                );
                let galley = crate::fonts::one_line(ui, &text, font.clone(), text_ink, rect.width() - 10.0);
                ui.painter().galley(
                    pos2(rect.left() + 5.0, rect.center().y - galley.size().y * 0.5),
                    galley,
                    text_ink,
                );
            }
            if resp.hovered() && hovered.is_none() {
                hovered = node.path.clone();
            }
            let acc_label = format!("{} {}", node.label, format::percent(node.bytes, whole));
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, is_selected, &acc_label));
            if node.is_dir
                && let Some(path) = &node.path
            {
                self.dnd.register_target(DropTarget::rect(
                    rect,
                    DropAction::MoveInto(path.clone()),
                    PRIORITY_CELL,
                    egui::CornerRadius::same(3),
                    &node.label,
                ));
            }
            self.handle_hier_interaction(ui, node, whole, &resp, commands);
        }
        hovered
    }

    fn draw_bubbles(
        &mut self,
        ui: &mut egui::Ui,
        map_rect: Rect,
        items: &[Item],
        whole: u64,
        previous: Option<&PathBuf>,
        commands: &mut Vec<Command>,
    ) -> Option<PathBuf> {
        let t = theme::current(ui.ctx());
        let dark = self.is_dark();
        let values: Vec<f64> = items.iter().map(|i| i.bytes as f64).collect();
        let bubbles = pack_bubbles(&values, to_cell(map_rect), 12.0);
        let selected = self.tab().selected.clone();
        let font = crate::fonts::proportional(ui.ctx(), 12.0);
        let small = crate::fonts::monospace(ui.ctx(), 10.5);
        let mut hovered: Option<PathBuf> = None;

        for (item, b) in items.iter().zip(bubbles) {
            if b.r < 2.0 {
                continue;
            }
            let center = pos2(b.x, b.y);
            let fill = item_fill(item, dark, &t);
            let rect = Rect::from_center_size(center, vec2(b.r * 2.0, b.r * 2.0));
            let resp = ui.interact(
                rect,
                egui::Id::unique(("ferret-bubble", b.id, item.label.as_str())),
                Sense::click(),
            );
            let pointer_inside = resp.hovered()
                && ui
                    .input(|i| i.pointer.hover_pos())
                    .is_some_and(|p| (p - center).length() <= b.r);

            ui.painter().circle_filled(center, b.r, fill);
            let text_ink = ink(fill);
            let is_selected = item.path.as_ref().is_some_and(|p| selected.contains(p));
            let is_lit = pointer_inside || (previous.is_some() && previous == item.path.as_ref());
            let stroke = if is_selected {
                egui::Stroke::new(2.5, t.focus)
            } else if is_lit {
                egui::Stroke::new(2.0, text_ink)
            } else {
                egui::Stroke::new(1.0, t.background.gamma_multiply(0.45))
            };
            ui.painter().circle_stroke(center, b.r, stroke);

            if b.r >= 24.0 {
                let max_w = (b.r * 1.65).max(16.0);
                let g = crate::fonts::one_line(ui, &item.label, font.clone(), text_ink, max_w);
                if b.r >= 38.0 {
                    let sub = crate::fonts::one_line(
                        ui,
                        &format!("{} · {}", format::size(item.bytes), format::percent(item.bytes, whole)),
                        small.clone(),
                        text_ink.gamma_multiply(0.85),
                        max_w,
                    );
                    ui.painter()
                        .galley(pos2(center.x - g.size().x * 0.5, center.y - g.size().y), g, text_ink);
                    ui.painter()
                        .galley(pos2(center.x - sub.size().x * 0.5, center.y + 2.0), sub, text_ink);
                } else {
                    ui.painter().galley(
                        pos2(center.x - g.size().x * 0.5, center.y - g.size().y * 0.5),
                        g,
                        text_ink,
                    );
                }
            }

            if pointer_inside && hovered.is_none() {
                hovered = item.path.clone();
            }
            if item.is_dir
                && let Some(path) = &item.path
            {
                self.dnd.register_target(DropTarget::circle(
                    center,
                    b.r,
                    DropAction::MoveInto(path.clone()),
                    PRIORITY_CELL,
                    &item.label,
                ));
            }
            let share = format::percent(item.bytes, whole);
            let tip = trf!(
                "{what}\n{size} · {share} of this folder{x}",
                what = item.label,
                size = format::size(item.bytes),
                share = share,
                x = if item.is_dir {
                    tr("\nDouble-click to open the map of this folder")
                } else {
                    ""
                }
            );
            let label = format!("{} {}", item.label, share);
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, is_selected, &label));
            let resp = resp.on_hover_text(tip);
            if let (Some(row), Some(path)) = (item.row, &item.path)
                && let Some(entry) = self.tab().shown().iter().find(|e| &e.path == path).cloned()
            {
                self.row_interaction(ui, row, &entry, &resp, commands);
            }
        }
        hovered
    }

    fn handle_hier_interaction(
        &mut self,
        ui: &mut egui::Ui,
        node: &HierNode,
        whole: u64,
        response: &egui::Response,
        commands: &mut Vec<Command>,
    ) {
        let share = format::percent(node.bytes, whole);
        let tip = trf!(
            "{what}\n{size} · {share} of folder{x}",
            what = node.label,
            size = format::size(node.bytes),
            share = share,
            x = if node.is_dir {
                tr("\nDouble-click to open its map")
            } else {
                ""
            }
        );
        let response = response.clone().on_hover_text(tip);
        if let (Some(row), Some(path)) = (node.row, &node.path)
            && let Some(entry) = self.tab().shown().iter().find(|e| &e.path == path).cloned()
        {
            self.row_interaction(ui, row, &entry, &response, commands);
            return;
        }
        if response.double_clicked()
            && node.is_dir
            && let Some(path) = &node.path
        {
            commands.push(Command::Go(Location::Dir(path.clone())));
        }
    }

    /// Draws a folder's sub-folders (and its own files, as one block) inside `area`.
    /// Returns the sub-folder under the pointer.
    #[allow(clippy::too_many_arguments)]
    fn inner_cells(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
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
            self.dnd.register_target(DropTarget::rect(
                rect,
                DropAction::MoveInto(sub.clone()),
                PRIORITY_INNER,
                egui::CornerRadius::same(2),
                &name,
            ));
            if response.hovered() {
                hovered = Some(sub.clone());
                ui.painter()
                    .rect_stroke(rect, 2.0, egui::Stroke::new(1.5, ink(fill)), egui::StrokeKind::Inside);
            }
            let response = response.on_hover_text(trf!(
                "{name}\n{size} · {percent} of {x}\nDouble-click to open its map",
                name = name,
                size = format::size(totals.bytes),
                percent = format::percent(totals.bytes, bytes),
                x = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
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
    ) -> Option<PathBuf> {
        let t = theme::current(ui.ctx());
        let dark = self.is_dark();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let row_h = (crate::fonts::size(child.ctx(), 12.5) * 2.6).round().max(32.0);
        let mut hovered = None;
        egui::ScrollArea::vertical()
            .id_salt("ferret-map-legend")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                if waiting > 0 {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(trf!("{waiting} folders being measured", waiting = waiting))
                                .color(t.text_muted),
                        );
                        let (r, _) =
                            ui.allocate_exact_size(vec2(crate::views::LOADING_DOTS_WIDTH, 12.0), Sense::hover());
                        crate::views::loading_dots(ui, r.center(), t.text_muted);
                    });
                }
                for item in items {
                    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let selected = item.path.as_ref().is_some_and(|p| self.tab().selected.contains(p));
                    if response.hovered() && hovered.is_none() {
                        hovered = item.path.clone();
                    }
                    if selected {
                        ui.painter().rect_filled(row, 4.0, t.selection);
                    } else if response.hovered() || lit.is_some() && lit == item.path.as_ref() {
                        ui.painter().rect_filled(row, 4.0, t.hover);
                    }
                    let swatch = item_fill(item, dark, &t);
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
                    let acc_label = trf!(
                        "{what} {percent} (legend)",
                        what = item.label,
                        percent = format::percent(item.bytes, whole)
                    );
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &acc_label));
                }
            });
        hovered
    }
}

/// Maximum nesting depth of a slice of `TreeNode`s (1 for leaves only).
fn max_tree_depth(nodes: &[TreeNode]) -> usize {
    nodes.iter().map(|n| 1 + max_tree_depth(&n.children)).max().unwrap_or(0)
}

/// Tessellates an annular arc polygon returned by `arc_polygon_points` as a triangle
/// strip mesh. Unlike `Shape::convex_polygon`, this is exact for concave arcs (> 180 deg).
fn arc_sector_mesh(pts: &[egui::Pos2], fill: Color32) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let total = pts.len();
    if total < 4 || !total.is_multiple_of(2) {
        return mesh;
    }
    let n = total / 2;
    mesh.vertices.reserve(total);
    for &p in pts {
        mesh.colored_vertex(p, fill);
    }
    mesh.indices.reserve((n - 1) * 6);
    for i in 0..(n - 1) {
        let o0 = i as u32;
        let o1 = (i + 1) as u32;
        let i1 = (total - 1 - (i + 1)) as u32;
        let i0 = (total - 1 - i) as u32;
        mesh.add_triangle(o0, o1, i1);
        mesh.add_triangle(o0, i1, i0);
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_tree_depth_counts_levels() {
        assert_eq!(max_tree_depth(&[]), 0);
        let leaf = TreeNode {
            id: 0,
            value: 10,
            children: vec![],
        };
        assert_eq!(max_tree_depth(std::slice::from_ref(&leaf)), 1);
        let nested = TreeNode {
            id: 1,
            value: 10,
            children: vec![leaf],
        };
        assert_eq!(max_tree_depth(&[nested]), 2);
    }

    #[test]
    fn arc_sector_mesh_handles_wide_concave_arcs() {
        let sector = ferret_core::usage_chart::ArcSector {
            id: 0,
            depth: 0,
            inner_r: 40.0,
            outer_r: 120.0,
            start_angle: 0.0,
            end_angle: std::f32::consts::PI * 1.6,
        };
        let pts: Vec<egui::Pos2> = arc_polygon_points(200.0, 200.0, &sector, 0.08)
            .into_iter()
            .map(|[x, y]| pos2(x, y))
            .collect();
        let mesh = arc_sector_mesh(&pts, Color32::RED);
        let n = pts.len() / 2;
        assert_eq!(mesh.vertices.len(), pts.len());
        assert_eq!(mesh.indices.len(), (n - 1) * 6);
        assert!(mesh.indices.iter().all(|&i| (i as usize) < mesh.vertices.len()));
    }

    #[test]
    fn file_colors_are_chromatic_and_distinct() {
        for dark in [false, true] {
            let c0 = file_color(0, dark);
            let c1 = file_color(1, dark);
            let c2 = file_color(2, dark);
            for c in [c0, c1, c2] {
                let spread = c.r().max(c.g()).max(c.b()) - c.r().min(c.g()).min(c.b());
                assert!(spread > 20, "expected chromatic color, got {c:?}");
            }
            assert_ne!(c0, c1);
            assert_ne!(c1, c2);
        }
    }

    #[test]
    fn large_flat_folder_keeps_top_items_instead_of_collapsing_all() {
        // 1000 equal-sized files: each is 0.1% (< MIN_SHARE = 0.2%), yet MIN_KEEP must preserve top items.
        let total = 1000u64;
        let bytes = 1000u64;
        let mut items: Vec<u64> = vec![bytes; total as usize];
        let whole: u64 = items.iter().sum();
        let keep = items
            .iter()
            .take(MAX_CELLS)
            .take_while(|&&b| whole == 0 || b as f64 / whole as f64 >= MIN_SHARE)
            .count()
            .max(MIN_KEEP.min(items.len()));
        let rest = items.split_off(keep);
        assert_eq!(items.len(), MIN_KEEP);
        assert_eq!(rest.len(), total as usize - MIN_KEEP);
    }
}
