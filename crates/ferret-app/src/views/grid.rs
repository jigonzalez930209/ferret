//! Grid / Gallery thumbnail tiles and Miller-columns views.
use crisol::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, Vec2, pos2, vec2};
use crisol::theme;
use ferret_core::entry::Entry;
use ferret_core::i18n::tr;

use crate::app::App;
use crate::commands::Command;
use crate::dnd::{DropAction, PRIORITY_BACKGROUND, PRIORITY_ITEM};
use crate::tab::Location;

use super::marquee;
use super::{COLUMN_WIDTH, file_area, file_icon, gallery, gallery_id, list_row, size_text, tile, touch_scroll};

impl App {
    pub(super) fn grid_view(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let big = self.settings.gallery;
        ui.ctx().data_mut(|d| d.insert_temp(gallery_id(), big));
        self.thumbs.set_size(if big {
            crate::thumbs::GALLERY_SIZE
        } else {
            crate::thumbs::SIZE
        });
        let width = ui.available_width();
        let per_row = ((width / (tile(ui.ctx()).x + 8.0)).floor() as usize).max(1);
        ui.ctx()
            .memory_mut(|m| m.data.insert_temp(egui::Id::unique("ferret-grid-columns"), per_row));
        let count = self.tab().visible.len();
        let rows = count.div_ceil(per_row);
        let light = !self.is_dark();
        let bg = self.background_area(ui, "ferret-grid-bg", tr("File grid"));
        if let Some(action) = self.drop_here() {
            let label = self.tab().location.label();
            self.dnd.register_rect(
                ui,
                bg.rect,
                action,
                PRIORITY_BACKGROUND,
                egui::CornerRadius::ZERO,
                label,
            );
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut scroll = touch_scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false]));
        if std::mem::take(&mut self.tab_mut().scroll_to_cursor)
            && let Some(c) = self.tab().cursor
        {
            let step = tile(ui.ctx()).y + 8.0;
            let top = if self.tab().groups.is_empty() {
                (c / per_row) as f32 * step
            } else {
                let (lines, _) = self.grouped_lines(per_row, step, list_row(ui.ctx()) + 4.0);
                let line = lines
                    .iter()
                    .find(|(_, first, n)| *n > 0 && (*first..first + n).contains(&c));
                line.map_or(0.0, |(top, ..)| *top)
            };
            scroll = scroll.vertical_scroll_offset((top - 40.0).max(0.0));
        }
        let side = ui.scope_id();
        let scroll = self.marquee_scrolled(side, scroll);
        if !self.tab().groups.is_empty() {
            self.grouped_tiles(ui, scroll, side, per_row, light, commands);
            self.background_menu(&bg, commands);
            return;
        }
        let output = scroll.show_rows(ui, tile(ui.ctx()).y + 8.0, rows, |ui, range| {
            for r in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for c in 0..per_row {
                        let index = r * per_row + c;
                        let Some(entry) = self.tab().visible_entry(index).cloned() else {
                            break;
                        };
                        self.tile(ui, index, &entry, light, commands);
                    }
                });
                ui.add_space(8.0);
            }
        });
        let item = tile(ui.ctx());
        let tiles = marquee::Layout {
            item,
            step: item + Vec2::splat(8.0),
            per_row,
            lines: Vec::new(),
            places: Vec::new(),
        };
        self.follow_marquee(ui, side, tiles, &output);
        self.background_menu(&bg, commands);
    }

    /// The lines of a grid with headings: where each begins, its first file and how many
    /// it has. A heading has none, and the row of its group. And how tall it all is.
    fn grouped_lines(&self, per_row: usize, step: f32, heading: f32) -> (Vec<(f32, usize, usize)>, f32) {
        let mut lines = Vec::new();
        let mut top = 0.0;
        for group in &self.tab().groups {
            lines.push((top, group.start, 0));
            top += heading;
            for at in (0..group.count).step_by(per_row) {
                lines.push((top, group.start + at, (group.count - at).min(per_row)));
                top += step;
            }
        }
        (lines, top)
    }

    fn grouped_tiles(
        &mut self,
        ui: &mut egui::Ui,
        scroll: egui::ScrollArea,
        side: egui::Id,
        per_row: usize,
        light: bool,
        commands: &mut Vec<Command>,
    ) {
        let item = tile(ui.ctx());
        let heading = list_row(ui.ctx()) + 4.0;
        let (lines, height) = self.grouped_lines(per_row, item.y + 8.0, heading);
        let groups = self.tab().groups.clone();
        let output = scroll.show_viewport(ui, |ui, view| {
            ui.set_height(height);
            ui.set_width(ui.available_width());
            let origin = ui.max_rect().min;
            let first = lines.partition_point(|(top, ..)| top + item.y + 8.0 < view.top());
            for (top, first, n) in lines.iter().skip(first).take_while(|(top, ..)| *top < view.bottom()) {
                let size = vec2(ui.available_width(), if *n == 0 { heading } else { item.y });
                let rect = Rect::from_min_size(origin + vec2(0.0, *top), size);
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(rect).scope_id(side.with("tiles")),
                    |ui| {
                        if *n == 0 {
                            if let Some(group) = groups.iter().find(|g| g.start == *first) {
                                self.group_heading(ui, group, heading);
                            }
                            return;
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for index in *first..first + n {
                                if let Some(entry) = self.tab().visible_entry(index).cloned() {
                                    self.tile(ui, index, &entry, light, commands);
                                }
                            }
                        });
                    },
                );
            }
        });
        let tiles = marquee::Layout {
            item,
            step: item + Vec2::splat(8.0),
            per_row,
            lines: lines.into_iter().filter(|(.., n)| *n > 0).collect(),
            places: Vec::new(),
        };
        self.follow_marquee(ui, side, tiles, &output);
    }

    fn tile(&mut self, ui: &mut egui::Ui, row: usize, entry: &Entry, light: bool, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        let (rect, response) = file_area(ui, tile(ui.ctx()), &entry.path);
        let selected = self.tab().selected.contains(&entry.path);
        let radius = crisol::style::get(ui.ctx()).container();
        if selected {
            ui.painter().rect_filled(rect, radius, t.selection);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, radius, t.hover);
        }
        let ui_now = ui.input(|i| i.time);
        if let Some(alpha) = self.anim.pulse_alpha(&entry.path, ui_now, self.theme.reduced_motion()) {
            ui.painter()
                .rect_filled(rect, radius, t.accent.gamma_multiply(0.22 * alpha));
            ui.painter().rect_stroke(
                rect,
                radius,
                egui::Stroke::new(1.5, t.accent.gamma_multiply(0.85 * alpha)),
                egui::StrokeKind::Inside,
            );
            ui.ctx().request_repaint();
        }
        if self.tab().cursor == Some(row) {
            crate::states::paint_focus_ring(ui, rect, radius);
        }
        self.paint_label_dot(ui, &entry.path, rect.min + vec2(9.0, 9.0), 4.5);
        let big = gallery(ui.ctx());
        let icon_rect = if big {
            Rect::from_min_size(rect.min + vec2(8.0, 8.0), Vec2::splat(rect.width() - 16.0))
        } else {
            Rect::from_center_size(pos2(rect.center().x, rect.top() + 42.0), Vec2::splat(64.0))
        };
        let icon_side = if big { 96.0 } else { 48.0 };
        let thumb = if self.thumbs.has(entry) {
            self.thumbs.get(&entry.path)
        } else {
            None
        };
        if let Some(tex) = thumb {
            // Framed thumbnail: a soft shadow, a letterbox backdrop the image fits
            // into without distortion, and a crisp border.
            let size = tex.resolution_vec2();
            let frame = icon_rect.shrink(1.0);
            let dark = !light;
            crate::mypc::paint_card_shadow(ui.painter(), frame, 4, dark);
            ui.painter().rect_filled(frame, 4, t.surface);
            let scale = ((frame.width() - 4.0) / size.x).min((frame.height() - 4.0) / size.y);
            let r = Rect::from_center_size(frame.center(), size * scale);
            ui.painter().image(tex.id(), r, crisol::FULL_UV, Color32::WHITE);
            ui.painter()
                .rect_stroke(frame, 4, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            if ferret_core::media::is_video(&entry.path) {
                paint_video_marks(ui, r, self.thumbs.duration(&entry.path));
            }
        } else if let Some((tex, tint)) = file_icon(&mut self.icons, ui.ctx(), entry, light, icon_side) {
            ui.painter().image(
                tex.id(),
                Rect::from_center_size(icon_rect.center(), Vec2::splat(icon_side)),
                crisol::FULL_UV,
                tint,
            );
        }
        // File-extension badge on the icon's bottom-right corner.
        if !entry.is_dir()
            && let Some(ext) = entry.path.extension().map(|e| e.to_string_lossy().to_uppercase())
            && !ext.is_empty()
            && ext.chars().count() <= 5
        {
            let galley = ui
                .painter()
                .layout_no_wrap(ext, crate::fonts::proportional(ui.ctx(), 9.5), t.text_muted);
            let pill = Rect::from_min_size(
                pos2(
                    icon_rect.right() - galley.size().x - 8.0,
                    icon_rect.bottom() - galley.size().y - 3.0,
                ),
                galley.size() + vec2(8.0, 3.0),
            );
            ui.painter().rect_filled(pill, 4, t.surface_raised);
            ui.painter()
                .rect_stroke(pill, 4, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            ui.painter().galley(pill.min + vec2(4.0, 1.5), galley, t.text_muted);
        }
        if let Some((text, color, _)) = self.file_mark(&entry.path, &t) {
            let font = crate::fonts::monospace(ui.ctx(), 12.0);
            ui.painter().text(
                pos2(rect.right() - 8.0, rect.top() + 6.0),
                egui::Align2::RIGHT_TOP,
                text,
                font,
                color,
            );
        }
        if let Some(cloud) = entry.cloud {
            self.cloud_badge(ui, entry, cloud, icon_rect.left_bottom() + vec2(8.0, -8.0));
        }
        let name_top = if big {
            icon_rect.bottom() + 6.0
        } else {
            rect.top() + 80.0
        };
        let name_rect = Rect::from_min_max(
            pos2(rect.left() + 4.0, name_top),
            pos2(rect.right() - 4.0, rect.bottom() - 2.0),
        );
        let mut solid = icon_rect;
        if self.tab().rename.as_ref().is_some_and(|r| r.path == entry.path) {
            self.inline_rename(ui, Rect::from_min_size(name_rect.min, vec2(name_rect.width(), 22.0)));
        } else {
            let mut job = egui::text::LayoutJob::simple(
                entry.name.clone(),
                crate::fonts::proportional(ui.ctx(), 12.5),
                t.text,
                name_rect.width(),
            );
            job.halign = Align::Center;
            job.wrap.max_rows = 2;
            job.wrap.break_anywhere = true;
            let galley = ui.painter().layout_job(job);
            let top = pos2(name_rect.center().x - galley.size().x / 2.0, name_rect.top());
            solid = solid.union(Rect::from_min_size(top, galley.size()));
            ui.painter()
                .galley(pos2(name_rect.center().x, name_rect.top()), galley, t.text);
        }
        if let Some(action) = self.drop_on(entry) {
            self.dnd
                .register_rect(ui, rect, action, PRIORITY_ITEM, radius, &entry.name);
        }
        let response = if self.dnd.is_active() {
            response
        } else {
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("{}\n{}", entry.name, size_text(entry)))
        };
        super::tell_item(&response, selected, &entry.name);
        self.marquee_from_item(ui, &response, selected, solid);
        self.row_interaction(ui, row, entry, &response, commands);
    }

    /// Miller columns: the current folder, then one column per selected subfolder.
    pub(super) fn columns_view(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        self.sync_columns();
        let light = !self.is_dark();
        let t = theme::current(ui.ctx());
        egui::ScrollArea::horizontal()
            .auto_shrink([false, false])
            .stick_to_right(true)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.set_min_height(ui.available_height());
                    // First column: the folder itself, with full selection behaviour.
                    let col0_resp = ui.allocate_ui_with_layout(
                        vec2(COLUMN_WIDTH, ui.available_height()),
                        Layout::top_down(Align::Min),
                        |ui| {
                            // Before the rows are counted: how many fit goes by it.
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let bg = self.background_area(ui, "ferret-column-bg", tr("File list"));
                            let side = ui.scope_id();
                            let scroll = touch_scroll(ui, egui::ScrollArea::vertical());
                            let output = self
                                .marquee_scrolled(side, scroll)
                                .id_salt("col-0")
                                .auto_shrink([false, false])
                                .show_rows(ui, list_row(ui.ctx()), self.tab().visible.len(), |ui, range| {
                                    for row in range {
                                        let Some(entry) = self.tab().visible_entry(row).cloned() else {
                                            continue;
                                        };
                                        self.column_row(ui, Some(row), &entry, light, commands);
                                    }
                                });
                            let rows = marquee::Layout::rows(COLUMN_WIDTH - 8.0, list_row(ui.ctx()));
                            self.follow_marquee(ui, side, rows, &output);
                            self.background_menu(&bg, commands);
                        },
                    );
                    if let Some(dir) = self.current_dir() {
                        let label = self.tab().location.label();
                        self.dnd.register_rect(
                            ui,
                            col0_resp.response.rect,
                            DropAction::MoveInto(dir),
                            PRIORITY_BACKGROUND,
                            egui::CornerRadius::ZERO,
                            label,
                        );
                    }
                    let columns = self.tab().columns.clone();
                    for (i, (dir, entries)) in columns.iter().enumerate() {
                        let (sep, _) = ui.allocate_exact_size(vec2(1.0, ui.available_height()), Sense::hover());
                        ui.painter().rect_filled(sep, 0.0, t.border);
                        let col_resp = ui.allocate_ui_with_layout(
                            vec2(COLUMN_WIDTH, ui.available_height()),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                touch_scroll(ui, egui::ScrollArea::vertical())
                                    .id_salt(("col", i + 1))
                                    .auto_shrink([false, false])
                                    .show_rows(ui, list_row(ui.ctx()), entries.len(), |ui, range| {
                                        for e in range.filter_map(|r| entries.get(r)) {
                                            self.column_row(ui, None, e, light, commands);
                                        }
                                    });
                                if entries.is_empty() {
                                    ui.label(RichText::new(tr("Empty")).color(t.text_muted));
                                }
                            },
                        );
                        let dir_label = dir
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| dir.display().to_string());
                        self.dnd.register_rect(
                            ui,
                            col_resp.response.rect,
                            DropAction::MoveInto(dir.clone()),
                            PRIORITY_BACKGROUND,
                            egui::CornerRadius::ZERO,
                            dir_label,
                        );
                    }
                });
            });
    }

    fn column_row(
        &mut self,
        ui: &mut egui::Ui,
        row: Option<usize>,
        entry: &Entry,
        light: bool,
        commands: &mut Vec<Command>,
    ) {
        let t = theme::current(ui.ctx());
        let (rect, response) = file_area(ui, vec2(COLUMN_WIDTH - 8.0, list_row(ui.ctx())), &entry.path);
        let in_chain = self.tab().columns.iter().any(|(d, _)| d == &entry.path);
        let selected = self.tab().selected.contains(&entry.path) || in_chain;
        let radius = crisol::style::get(ui.ctx()).control();
        self.paint_row_state(ui, rect, &entry.path, selected, response.hovered());
        self.paint_label_dot(ui, &entry.path, pos2(rect.left() + 4.0, rect.center().y), 3.0);
        if row.is_some() && self.tab().cursor == row && ui.memory(|m| m.focused().is_none()) {
            crate::states::say(ui, &response);
            crate::states::paint_focus_ring(ui, rect, radius);
        }
        let ui_now = ui.input(|i| i.time);
        if let Some(alpha) = self.anim.pulse_alpha(&entry.path, ui_now, self.theme.reduced_motion()) {
            ui.painter()
                .rect_filled(rect, radius, t.accent.gamma_multiply(0.22 * alpha));
            ui.painter().rect_stroke(
                rect,
                radius,
                egui::Stroke::new(1.5, t.accent.gamma_multiply(0.85 * alpha)),
                egui::StrokeKind::Inside,
            );
            ui.ctx().request_repaint();
        }
        if let Some((tex, tint)) = file_icon(&mut self.icons, ui.ctx(), entry, light, 16.0) {
            let r = Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), Vec2::splat(16.0));
            ui.painter().image(tex.id(), r, crisol::FULL_UV, tint);
        }
        let name_rect = Rect::from_min_max(
            pos2(rect.left() + 28.0, rect.top()),
            pos2(rect.right() - 18.0, rect.bottom()),
        );
        let galley = ui.painter().layout(
            entry.name.clone(),
            crate::fonts::proportional(ui.ctx(), 13.0),
            t.text,
            f32::INFINITY,
        );
        let name_end = (name_rect.left() + galley.size().x + 6.0).min(name_rect.right());
        ui.painter().with_clip_rect(name_rect).galley(
            pos2(name_rect.left(), rect.center().y - galley.size().y / 2.0),
            galley,
            t.text,
        );
        if entry.is_dir() {
            self.icons.paint(
                ui,
                "chevron-right",
                pos2(rect.right() - 10.0, rect.center().y),
                12.0,
                t.text_muted,
            );
        }
        if let Some(action) = self.drop_on(entry) {
            self.dnd
                .register_rect(ui, rect, action, PRIORITY_ITEM, radius, &entry.name);
        }
        let response = if !self.dnd.is_active() {
            response.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            response
        };
        super::tell_item(&response, selected, &entry.name);
        match row {
            Some(row) => {
                if self.tab().rename.as_ref().is_some_and(|r| r.path == entry.path) {
                    self.inline_rename(ui, name_rect.shrink2(vec2(0.0, 3.0)));
                }
                let solid = Rect::from_x_y_ranges(rect.left() + 4.0..=name_end, rect.y_range());
                self.marquee_from_item(ui, &response, selected, solid);
                self.row_interaction(ui, row, entry, &response, commands);
            }
            None => {
                // Deeper columns: a click extends the chain; double click navigates.
                if response.clicked() {
                    self.extend_columns(entry);
                }
                if response.double_clicked() {
                    commands.push(if entry.is_dir() {
                        Command::Go(Location::Dir(entry.path.clone()))
                    } else {
                        Command::Open(entry.path.clone())
                    });
                }
                if response.drag_started_by(egui::PointerButton::Primary) {
                    self.dnd.start_local(ui.ctx(), vec![entry.path.clone()]);
                }
            }
        }
    }
}

pub(super) fn paint_video_marks(ui: &egui::Ui, r: Rect, duration: Option<f64>) {
    let p = ui.painter();
    let c = r.center();
    let radius = (r.width().min(r.height()) * 0.2).clamp(9.0, 26.0);
    p.circle_filled(c, radius, Color32::from_black_alpha(140));
    let s = radius * 0.5;
    p.add(egui::Shape::convex_polygon(
        vec![
            pos2(c.x - s * 0.7, c.y - s),
            pos2(c.x + s, c.y),
            pos2(c.x - s * 0.7, c.y + s),
        ],
        Color32::WHITE,
        egui::Stroke::NONE,
    ));
    if let Some(d) = duration {
        let galley = p.layout_no_wrap(
            ferret_core::media::format_duration(d),
            crate::fonts::proportional(ui.ctx(), 9.5),
            Color32::WHITE,
        );
        let badge = Rect::from_min_size(
            pos2(r.right() - galley.size().x - 8.0, r.bottom() - galley.size().y - 6.0),
            galley.size() + vec2(6.0, 3.0),
        );
        p.rect_filled(badge, 3, Color32::from_black_alpha(170));
        p.galley(badge.min + vec2(3.0, 1.5), galley, Color32::WHITE);
    }
}
