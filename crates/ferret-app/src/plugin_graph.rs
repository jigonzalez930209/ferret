//! The `graph` block of a plugin: a history with its branches as colored lanes, in the
//! way of Git Herder. Clicking a row unfolds its details under it; rows and badges have
//! a menu with the actions of the plugin.
use std::collections::BTreeMap;

use crisol::components::prelude::*;
use crisol::egui::epaint::CubicBezierShape;
use crisol::egui::{self, Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use crisol::{Icons, Theme};
use ferret_core::i18n::tr;
use ferret_core::trf;
use ferret_core::worker::Job;
use ferret_plugins::{BadgeKind, Choice, GraphBadge, GraphRow, PreviewBlock};

use crate::button::Button;
use crate::data_grid::{self, Export, Grid, GridSource, GridState};

const LANE: f32 = 14.0;
const LEFT: f32 = 12.0;
const ROW: f32 = 26.0;
/// Lanes further right are not drawn, so the text keeps some room.
const MAX_LANES: u16 = 24;
const COLUMN_WIDTHS: [f32; 6] = [70.0, 120.0, 100.0, 100.0, 100.0, 100.0];
/// The columns are hidden, last one kept longest, when the text would get less than this.
const MIN_TEXT: f32 = 260.0;

/// An action offered on the graph: icon and title, `{name}` being what it is run on.
pub struct GraphAction {
    pub id: String,
    pub title: String,
    pub icon: &'static str,
    pub danger: bool,
    /// `None` for a row; for a badge, the kinds it is for (empty = all).
    pub badges: Option<Vec<BadgeKind>>,
    /// Only a button above the result.
    pub button: bool,
}

pub enum GraphEvent {
    /// Run this action, on this row or badge: its id and its name.
    Run(String, Option<(String, String)>),
    /// Get the details of this row.
    Open(String),
    /// Save a table to a file.
    Export(Box<Export>),
}

#[derive(Default)]
pub struct GraphState {
    pub open: Option<String>,
    pub detail: Option<Result<Vec<PreviewBlock>, String>>,
    pub job: Option<Job<Result<Vec<PreviewBlock>, String>>>,
    pub query: String,
    /// What was chosen in the previewer: plugin, folder and event, done at the next frame.
    pub chosen: Option<(String, std::path::PathBuf, GraphEvent)>,
    /// The tables of rows that are asked for, by their id.
    pub grids: BTreeMap<String, GridState>,
}

impl GraphState {
    /// The data may be different now.
    pub fn renew_grids(&mut self) {
        self.grids.values_mut().for_each(GridState::renew);
    }

    pub fn poll(&mut self) {
        if let Some(job) = &self.job
            && let Some(done) = job.drain().pop()
        {
            self.detail = Some(done);
            self.job = None;
        }
    }
}

pub struct GraphUi<'a> {
    pub icons: &'a mut Icons,
    pub state: &'a mut GraphState,
    pub menu: &'a [GraphAction],
    pub event: Option<GraphEvent>,
    /// Who has the rows of the tables.
    pub source: Option<GridSource<'a>>,
    /// The block to go to.
    pub go: Option<usize>,
    /// The pictures among the blocks.
    pub pictures: Option<&'a BTreeMap<u32, egui::TextureHandle>>,
}

/// Readable on light and on dark backgrounds; the palettes of Git Herder.
fn lane_color(index: u16, dark: bool) -> Color32 {
    const DARK: [u32; 10] = [
        0x4fa3f7, 0x3fb950, 0xf0883e, 0xd26ae0, 0xe5c04b, 0x2cc4c4, 0xf76e8a, 0x9e8cf7, 0xa3c94f, 0xc49a6c,
    ];
    const LIGHT: [u32; 10] = [
        0x0969da, 0x1a7f37, 0xbc4c00, 0x8250df, 0x9a6700, 0x0e7c86, 0xcf222e, 0x574ab8, 0x4d7c0f, 0x8a5a2b,
    ];
    let c = if dark { DARK } else { LIGHT }[usize::from(index) % 10];
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn badge_look(kind: BadgeKind) -> (&'static str, Color32) {
    match kind {
        BadgeKind::Current => ("git-branch", Color32::from_rgb(46, 160, 67)),
        BadgeKind::Branch => ("git-branch", Color32::from_rgb(9, 105, 218)),
        BadgeKind::Remote => ("cloud", Color32::from_rgb(110, 119, 129)),
        BadgeKind::Tag => ("tag", Color32::from_rgb(191, 135, 0)),
        BadgeKind::Stash => ("archive", Color32::from_rgb(110, 119, 129)),
        BadgeKind::Other => ("crosshair", Color32::from_rgb(207, 34, 46)),
    }
}

/// How many of the columns fit, counted from the last one.
fn columns_shown(width: f32, lanes: f32, count: usize) -> usize {
    let count = count.min(COLUMN_WIDTHS.len());
    (0..=count)
        .rev()
        .find(|n| width - lanes - COLUMN_WIDTHS[count - n..count].iter().sum::<f32>() >= MIN_TEXT)
        .unwrap_or(0)
}

fn lanes_of(row: &GraphRow) -> u16 {
    let ends = row.top.iter().chain(&row.bottom).flat_map(|[a, b, _]| [*a, *b]);
    ends.chain([row.lane]).max().unwrap_or(0).min(MAX_LANES)
}

impl GraphUi<'_> {
    /// The buttons above a result, for the actions it names.
    pub fn buttons(&mut self, ui: &mut Ui, ids: &[String]) -> Option<GraphEvent> {
        let mut event = None;
        let shown: Vec<&GraphAction> = ids
            .iter()
            .filter_map(|id| self.menu.iter().find(|a| a.id == *id))
            .collect();
        if shown.is_empty() {
            return None;
        }
        ui.horizontal_wrapped(|ui| {
            for a in shown {
                let variant = if a.danger {
                    ButtonVariant::Destructive
                } else {
                    ButtonVariant::Secondary
                };
                if Button::new(&a.title).variant(variant).show(ui).clicked() {
                    event = Some(GraphEvent::Run(a.id.clone(), None));
                }
            }
        });
        ui.add_space(6.0);
        event
    }

    /// Things to choose from, each with the button of what it does.
    pub fn choices(&mut self, ui: &mut Ui, items: &[Choice], t: &Theme) {
        for item in items {
            let action = self.menu.iter().find(|a| a.id == item.action);
            egui::Frame::new()
                .fill(t.surface)
                .stroke(egui::Stroke::new(1.0, t.border))
                .corner_radius(8.0)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        // The button first, at the right: the text takes the rest.
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(action) = action
                                && Button::new(&action.title).show(ui).clicked()
                            {
                                let target = (item.id.clone(), item.title.clone());
                                self.event = Some(GraphEvent::Run(action.id.clone(), Some(target)));
                            }
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.label(RichText::new(&item.title).strong());
                                if !item.detail.is_empty() {
                                    let small = crate::fonts::size(ui.ctx(), 11.5);
                                    ui.label(RichText::new(&item.detail).size(small).color(t.text_muted));
                                }
                            });
                        });
                    });
                });
        }
    }

    pub fn grid(&mut self, ui: &mut Ui, grid: &Grid<'_>, t: &Theme) {
        let Some(source) = &self.source else { return };
        let state = self.state.grids.entry(grid.id.to_owned()).or_default();
        if let Some(export) = data_grid::show(ui, self.icons, grid, state, source, t) {
            self.event = Some(GraphEvent::Export(Box::new(export)));
        }
    }

    pub fn show(&mut self, ui: &mut Ui, headers: &[String], rows: &[GraphRow], t: &Theme) {
        // Inside an area that scrolls sideways there is no end of the room.
        let width = ui.available_width().min(ui.clip_rect().width() - 8.0).max(200.0);
        ui.horizontal(|ui| {
            let hint = tr("Search commits");
            ui.add(
                crate::fonts::field(&mut self.state.query)
                    .hint_text(hint)
                    .desired_width(220.0),
            )
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, hint));
            if !self.state.query.is_empty() {
                let found = rows.iter().filter(|r| matches(r, &self.state.query)).count();
                ui.label(RichText::new(trf!("{n} found", n = found)).color(t.text_muted));
            }
        });
        ui.add_space(4.0);
        let widest = rows.iter().map(lanes_of).max().unwrap_or(0);
        let lanes = LEFT + f32::from(widest + 1) * LANE;
        let total = headers.len().min(COLUMN_WIDTHS.len());
        let shown = columns_shown(width, lanes, total);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if shown > 0 {
                let (rect, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
                for (i, x) in column_positions(rect, total, shown) {
                    let galley = crate::fonts::one_line(
                        ui,
                        &headers[i],
                        crate::fonts::proportional(ui.ctx(), 11.0),
                        t.text_muted,
                        COLUMN_WIDTHS[i] - 8.0,
                    );
                    ui.painter().galley(pos2(x, rect.top() + 3.0), galley, t.text_muted);
                }
            }
            let mut group = "";
            for row in rows {
                if !row.group.is_empty() && row.group != group {
                    group = &row.group;
                    heading(ui, row, width, t);
                }
                self.row(ui, row, width, total, shown, t);
            }
        });
    }

    fn row(&mut self, ui: &mut Ui, row: &GraphRow, width: f32, total: usize, shown: usize, t: &Theme) {
        let height = ROW.max(crate::fonts::size(ui.ctx(), 13.0) * 1.7).round();
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        let open = !row.id.is_empty() && self.state.open.as_deref() == Some(&row.id);
        if ui.is_rect_visible(rect) {
            let dim = !self.state.query.is_empty() && !matches(row, &self.state.query);
            if open {
                ui.painter().rect_filled(rect, 4.0, t.selection);
            } else if response.hovered() {
                ui.painter().rect_filled(rect, 4.0, t.hover);
            }
            self.paint_lanes(ui, row, rect, t);
            let text_left = rect.left() + LEFT + f32::from(lanes_of(row) + 1) * LANE;
            let mut right = rect.right();
            // Without room for columns, when is still said.
            if shown == 0 && !row.time.is_empty() {
                let font = crate::fonts::proportional(ui.ctx(), 11.0);
                let galley = crate::fonts::one_line(ui, &row.time, font, t.text_muted, 80.0);
                right -= galley.size().x + 6.0;
                let at = pos2(right + 2.0, rect.center().y - galley.size().y / 2.0);
                ui.painter().galley(at, galley, t.text_muted);
            }
            for (i, x) in column_positions(rect, total, shown) {
                right = right.min(x);
                let timed = !row.group.is_empty() && !row.time.is_empty() && i + 1 == total;
                let cell = if timed { Some(&row.time) } else { row.columns.get(i) };
                let Some(cell) = cell else { continue };
                let font = crate::fonts::proportional(ui.ctx(), 12.0);
                let galley = crate::fonts::one_line(ui, cell, font, t.text_muted, COLUMN_WIDTHS[i] - 8.0);
                let y = rect.center().y - galley.size().y / 2.0;
                ui.painter().galley(pos2(x, y), galley, t.text_muted);
            }
            let mut x = text_left;
            for badge in &row.badges {
                // At least some of the message stays in sight.
                if x + 60.0 > right - 60.0 {
                    let more = pos2(x + 4.0, rect.center().y);
                    ui.painter().text(
                        more,
                        egui::Align2::LEFT_CENTER,
                        "…",
                        crate::fonts::proportional(ui.ctx(), 12.0),
                        t.text_muted,
                    );
                    x += 16.0;
                    break;
                }
                x = self.badge(ui, row, badge, pos2(x, rect.center().y), (right - x) * 0.5) + 4.0;
            }
            let color = if dim || row.pending { t.text_muted } else { t.text };
            let color = if dim { color.gamma_multiply(0.5) } else { color };
            let font = crate::fonts::proportional(ui.ctx(), 13.0);
            let galley = crate::fonts::one_line(ui, &row.text, font, color, (right - x - 10.0).max(10.0));
            let y = rect.center().y - galley.size().y / 2.0;
            ui.painter().galley(pos2(x + 2.0, y), galley, color);
        }
        response.widget_info(|| {
            let names: Vec<&str> = row.badges.iter().map(|b| b.text.as_str()).collect();
            let label = if names.is_empty() {
                row.text.clone()
            } else {
                format!("{} [{}]", row.text, names.join(", "))
            };
            egui::WidgetInfo::selected(egui::Role::Button, true, open, label)
        });
        if response.has_focus() {
            crate::states::paint_focus_ring(ui, rect, 4);
        }
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        if row.id.is_empty() {
            return;
        }
        if response.clicked() {
            self.state.detail = None;
            self.state.job = None;
            if open {
                self.state.open = None;
            } else {
                self.state.open = Some(row.id.clone());
                self.event = Some(GraphEvent::Open(row.id.clone()));
            }
        }
        if !row.pending {
            crate::states::context_menu(ui, &response, |ui| self.menu_of(ui, row, None));
        }
        if open && self.state.open.is_some() {
            self.detail(ui, row, width, t);
        }
    }

    /// The details of the open row, with the lanes going on at their left.
    fn detail(&mut self, ui: &mut Ui, row: &GraphRow, width: f32, t: &Theme) {
        let left = LEFT + f32::from(lanes_of(row) + 1) * LANE;
        let detail = self.state.detail.take();
        let inner = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
            ui.add_space(left);
            ui.vertical(|ui| {
                ui.set_width((width - left - 8.0).max(120.0));
                ui.add_space(6.0);
                match &detail {
                    None => {
                        ui.spinner();
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).color(t.danger));
                    }
                    Some(Ok(blocks)) => {
                        ui.push_id(&row.id, |ui| {
                            crate::preview::show_plugin_blocks(ui, blocks, t, None, None);
                        });
                    }
                }
                ui.add_space(6.0);
            });
        });
        self.state.detail = detail;
        let area = inner.response.rect;
        let dark = ui.visuals().dark_mode;
        let mut lanes: Vec<(u16, u16)> = row.bottom.iter().map(|[_, to, color]| (*to, *color)).collect();
        lanes.dedup();
        for (lane, color) in lanes {
            if lane <= MAX_LANES {
                let x = lane_x(area, lane);
                ui.painter()
                    .vline(x, area.y_range(), Stroke::new(2.0, lane_color(color, dark)));
            }
        }
    }

    fn paint_lanes(&self, ui: &Ui, row: &GraphRow, rect: Rect, t: &Theme) {
        let dark = ui.visuals().dark_mode;
        let painter = ui.painter();
        let middle = rect.center().y;
        // Half a pixel over the edges, so that rows join.
        for (half, y0, y1) in [
            (&row.top, rect.top() - 0.5, middle),
            (&row.bottom, middle, rect.bottom() + 0.5),
        ] {
            for [from, to, color] in half {
                if *from > MAX_LANES || *to > MAX_LANES {
                    continue;
                }
                let stroke = Stroke::new(2.0, lane_color(*color, dark));
                let (a, b) = (pos2(lane_x(rect, *from), y0), pos2(lane_x(rect, *to), y1));
                if from == to {
                    painter.line_segment([a, b], stroke);
                } else {
                    let bend = (y0 + y1) / 2.0;
                    painter.add(CubicBezierShape::from_points_stroke(
                        [a, pos2(a.x, bend), pos2(b.x, bend), b],
                        false,
                        Color32::TRANSPARENT,
                        stroke,
                    ));
                }
            }
        }
        if row.lane > MAX_LANES {
            return;
        }
        let center = pos2(lane_x(rect, row.lane), middle);
        let color = lane_color(row.color, dark);
        if row.hollow || row.pending {
            painter.circle(center, 5.0, t.surface, Stroke::new(2.0, color));
        } else {
            painter.circle_filled(center, 4.5, color);
        }
    }

    /// Draws a badge from `at` (its left, in the middle) and returns where it ends.
    fn badge(&mut self, ui: &mut Ui, row: &GraphRow, badge: &GraphBadge, at: egui::Pos2, room: f32) -> f32 {
        let (icon, base) = badge_look(badge.kind);
        let solid = matches!(badge.kind, BadgeKind::Current | BadgeKind::Other);
        let dark = ui.visuals().dark_mode;
        let ink = if solid {
            Color32::WHITE
        } else if dark {
            base.lerp_to_gamma(Color32::WHITE, 0.45)
        } else {
            base.lerp_to_gamma(Color32::BLACK, 0.15)
        };
        let font = crate::fonts::proportional(ui.ctx(), 11.0);
        let galley = crate::fonts::one_line(ui, &badge.text, font, ink, (room - 26.0).clamp(20.0, 180.0));
        let size = vec2(galley.size().x + 24.0, 18.0);
        let rect = Rect::from_min_size(pos2(at.x, at.y - size.y / 2.0), size);
        let fill = if solid { base } else { base.gamma_multiply(0.18) };
        ui.painter().rect(
            rect,
            4.0,
            fill,
            Stroke::new(1.0, base.gamma_multiply(0.7)),
            StrokeKind::Inside,
        );
        self.icons
            .paint(ui, icon, pos2(rect.left() + 11.0, rect.center().y), 11.0, ink);
        let text_at = pos2(rect.left() + 19.0, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(text_at, galley, ink);
        if !badge.id.is_empty() {
            let id = ui.scope_id().with(("graph-badge", &row.id, &badge.id));
            let response = ui.interact(rect, id, Sense::click()).on_hover_text(&badge.text);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &badge.text));
            if response.double_clicked()
                && let Some(action) = self.menu.iter().find(|a| is_for(a, badge))
            {
                self.event = Some(GraphEvent::Run(
                    action.id.clone(),
                    Some((badge.id.clone(), badge.text.clone())),
                ));
            }
            if response.has_focus() {
                crate::states::paint_focus_ring(ui, rect, 4);
            }
            crate::states::context_menu(ui, &response, |ui| self.menu_of(ui, row, Some(badge)));
        }
        rect.right()
    }

    /// The actions for a badge, or for a row and its badges.
    fn menu_of(&mut self, ui: &mut Ui, row: &GraphRow, only: Option<&GraphBadge>) {
        use crate::commands::Command;
        let mut menu = crate::menu::Menu::new();
        // The caller adds the plugin and the folder.
        let run = |action: &str, id: &str, name: &str| {
            Command::RunPluginOn(Box::new(crate::plugin_v3::Pending {
                action: action.to_owned(),
                target: Some((id.to_owned(), name.to_owned())),
                ..Default::default()
            }))
        };
        let add = |menu: crate::menu::Menu, a: &GraphAction, id: &str, name: &str| {
            let menu = menu.item(a.icon, a.title.replace("{name}", name), "", run(&a.id, id, name));
            if a.danger { menu.danger() } else { menu }
        };
        for badge in row.badges.iter().filter(|b| only.is_none_or(|o| o == *b)) {
            for a in self.menu.iter().filter(|a| is_for(a, badge)) {
                menu = add(menu, a, &badge.id, &badge.text);
            }
            menu = menu.separator();
        }
        if only.is_none() {
            let short: String = row.columns.first().unwrap_or(&row.id).clone();
            for a in self.menu.iter().filter(|a| a.badges.is_none() && !a.button) {
                menu = add(menu, a, &row.id, &short);
            }
            menu = menu.separator();
        }
        let text = only.map_or(&row.id, |b| &b.text);
        menu = menu.item("copy", tr("Copy"), "", run("", text, ""));
        if let Some(Command::RunPluginOn(chosen)) = menu.show(ui, self.icons) {
            if chosen.action.is_empty() {
                ui.ctx().copy_text(text.clone());
            } else {
                self.event = Some(GraphEvent::Run(chosen.action, chosen.target));
            }
        }
    }
}

/// The day the rows below it are of, with the lanes going through.
fn heading(ui: &mut Ui, below: &GraphRow, width: f32, t: &Theme) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &below.group));
    let dark = ui.visuals().dark_mode;
    let mut lanes: Vec<(u16, u16)> = below.top.iter().map(|[from, _, color]| (*from, *color)).collect();
    lanes.sort_unstable();
    lanes.dedup_by_key(|l| l.0);
    for (lane, color) in lanes {
        if lane <= MAX_LANES {
            let stroke = Stroke::new(2.0, lane_color(color, dark));
            ui.painter().vline(lane_x(rect, lane), rect.y_range(), stroke);
        }
    }
    let left = rect.left() + LEFT + f32::from(lanes_of(below) + 1) * LANE;
    let font = crate::fonts::proportional(ui.ctx(), 11.5);
    let galley = crate::fonts::one_line(ui, &below.group, font, t.text_muted, (rect.right() - left).max(40.0));
    let y = rect.bottom() - galley.size().y - 3.0;
    let end = left + 2.0 + galley.size().x;
    ui.painter().galley(pos2(left + 2.0, y), galley, t.text_muted);
    let line = y + 8.0;
    ui.painter()
        .hline(end + 8.0..=rect.right(), line, Stroke::new(1.0, t.border));
}

fn is_for(action: &GraphAction, badge: &GraphBadge) -> bool {
    !badge.id.is_empty()
        && action
            .badges
            .as_ref()
            .is_some_and(|kinds| kinds.is_empty() || kinds.contains(&badge.kind))
}

fn lane_x(rect: Rect, lane: u16) -> f32 {
    rect.left() + LEFT + f32::from(lane) * LANE
}

/// The columns shown and where each one starts.
fn column_positions(rect: Rect, total: usize, shown: usize) -> Vec<(usize, f32)> {
    let mut x = rect.right();
    let mut out: Vec<(usize, f32)> = (total - shown..total)
        .rev()
        .map(|i| {
            x -= COLUMN_WIDTHS[i];
            (i, x)
        })
        .collect();
    out.reverse();
    out
}

fn matches(row: &GraphRow, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    let has = |s: &str| s.to_lowercase().contains(&query);
    has(&row.text)
        || row.id.starts_with(&query)
        || row.columns.iter().any(|c| has(c))
        || row.badges.iter().any(|b| has(&b.text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_panels_give_up_columns_first() {
        assert_eq!(columns_shown(1000.0, 60.0, 3), 3);
        assert_eq!(columns_shown(430.0, 60.0, 3), 1);
        assert_eq!(columns_shown(300.0, 60.0, 3), 0);
    }

    #[test]
    fn search_looks_at_every_part() {
        let row = GraphRow {
            id: "abc123".into(),
            text: "Fix Login".into(),
            columns: vec!["abc1".into(), "Ana".into()],
            badges: vec![GraphBadge {
                text: "feature/ui".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        for q in ["login", "ana", "abc12", "feature"] {
            assert!(matches(&row, q), "{q}");
        }
        assert!(!matches(&row, "other"));
    }
}
