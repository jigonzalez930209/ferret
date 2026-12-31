//! Detailed list view, sortable/resizable column header and virtualized rows.
use std::path::Path;
use std::time::SystemTime;

use crisol::egui::{self, Rect, Sense, Vec2, pos2, vec2};
use crisol::theme;
use ferret_core::entry::{Entry, SortDir, SortKey};
use ferret_core::format;
use ferret_core::i18n::tr;
use ferret_core::trf;

use crate::app::App;
use crate::commands::Command;
use crate::dnd::{PRIORITY_BACKGROUND, PRIORITY_ITEM};
use crate::menu::Menu;
use crate::plugin_v5::Offered;

use super::marquee::Layout;
use super::{
    CELL_PAD, LOADING_DOTS_WIDTH, ListColumns, file_area, file_icon, list_row, loading_dots, size_text, touch_scroll,
};

/// What the arrow of a folder takes, also where there is none.
const ARROW: f32 = 16.0;

impl App {
    /// Column titles laid out with the same geometry as `list_row`: click a title to
    /// sort (the arrow icon right of it shows the direction), drag the line between
    /// two titles to resize, double-click it to restore the default widths.
    fn header(&mut self, ui: &mut egui::Ui, cols: ListColumns, extra: &[(Offered, f32)], commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        let ferret_core::entry::Sort { key, dir, .. } = self.sort();
        let height = 22f32.max((crate::fonts::size(ui.ctx(), 12.0) * 1.9).round());
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let font = crate::fonts::proportional(ui.ctx(), 12.0);
        let icon = crate::fonts::size(ui.ctx(), 12.0);
        let mut titles = vec![
            (SortKey::Name, tr("Name"), cols.name(rect), false),
            (SortKey::Size, tr("Size"), cols.size(rect), true),
            (SortKey::Modified, tr("Modified"), cols.modified(rect), true),
        ];
        for (i, (offered, _)) in extra.iter().enumerate().take(cols.extras) {
            let mut cell = cols.extra(i, rect);
            cell.min.x += if offered.right { 0.0 } else { CELL_PAD };
            titles.push((SortKey::Column(offered.id), &offered.title, cell, offered.right));
        }
        for (k, label, r, right) in titles {
            let response = ui.interact(r, ui.scope_id().with(("ferret-sort", k)), Sense::click());
            let active = k == key;
            let color = if active || response.hovered() {
                t.text
            } else {
                t.text_muted
            };
            let arrow = if active {
                Some(if dir == SortDir::Asc { "arrow-up" } else { "arrow-down" })
            } else if response.hovered() {
                Some("arrow-up-down")
            } else {
                None
            };
            // Room for the label, the icon after it and the cell padding.
            let room = r.width() - icon - 3.0 * CELL_PAD;
            let galley = crate::fonts::one_line(ui, label, font.clone(), color, room);
            let text_left = if right {
                r.right() - CELL_PAD - icon - CELL_PAD / 2.0 - galley.size().x
            } else {
                r.left()
            };
            let text_pos = pos2(text_left, r.center().y - galley.size().y / 2.0);
            let icon_center = pos2(text_left + galley.size().x + CELL_PAD / 2.0 + icon / 2.0, r.center().y);
            ui.painter().with_clip_rect(r).galley(text_pos, galley, color);
            if let Some(name) = arrow {
                let tint = if active { t.accent } else { t.text_muted };
                self.icons.paint(ui, name, icon_center, icon, tint);
            }
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ColumnHeader, true, label));
            if response.clicked() {
                commands.push(Command::SortBy(k));
            }
        }
        ui.interact(rect, ui.scope_id().with("ferret-header-menu"), Sense::hover());
        if ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.secondary_clicked()) {
            egui::Popup::open_id(ui.ctx(), ui.scope_id().with("ferret-header-popup"));
        }
        let menu = Menu::new()
            .toggle(
                "arrow-up-down",
                tr("Keep Own Order and Columns Here"),
                "",
                self.has_own_order(),
                Command::ToggleFolderSort,
            )
            .toggle(
                "folder",
                tr("Folders First"),
                "",
                self.settings.folders_first,
                Command::ToggleFoldersFirst,
            )
            .separator()
            .item("rotate-ccw", tr("Reset Column Widths"), "", Command::ResetColumns)
            .separator();
        let offered = self.offered_columns();
        let shown = |id| self.settings.extra_columns.iter().any(|c| c.id == id);
        let columns = offered.iter().fold(menu, |menu, c| {
            let label = trf!("Column: {title} ({plugin})", title = c.title, plugin = c.plugin);
            menu.toggle("columns-3", label, "", shown(c.id), Command::ToggleColumn(c.id))
        });
        let menu = self.group_items(columns.separator());
        egui::Popup::new(
            ui.scope_id().with("ferret-header-popup"),
            ui.ctx().clone(),
            egui::PopupAnchor::PointerFixed,
            ui.layer_id(),
        )
        .kind(egui::PopupKind::Menu)
        .open_memory(None)
        .show(|ui| commands.extend(menu.show(ui, &mut self.icons)));
        // The column dividers: a line each, draggable.
        let defaults = ferret_core::settings::DEFAULT_LIST_COLUMNS;
        for (i, x) in [cols.size_start(), cols.size_end].into_iter().enumerate() {
            let hit = Rect::from_center_size(pos2(x, rect.center().y), vec2(9.0, rect.height()));
            let response = ui
                .interact(
                    hit,
                    ui.scope_id().with(("ferret-col-divider", i)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            let strong = response.hovered() || response.dragged();
            let stroke = if strong {
                egui::Stroke::new(2.0, t.accent)
            } else {
                egui::Stroke::new(1.0, t.border)
            };
            ui.painter().vline(x, rect.y_range().shrink(3.0), stroke);
            let mut widths = self.list_widths();
            let called = [
                tr("Width of the name and the size"),
                tr("Width of the size and the date"),
            ][i];
            let (dx, ended) = crate::states::divider(ui, &response, called);
            if dx != 0.0 {
                if i == 0 {
                    // Name | Size: the name takes what the size gives up.
                    widths[0] -= dx;
                } else {
                    widths[0] += dx;
                    widths[1] -= dx;
                }
                self.set_list_widths(widths.map(|w| {
                    w.clamp(ferret_core::settings::MIN_COLUMN, ferret_core::settings::MAX_COLUMN)
                        .round() as u16
                }));
            }
            if ended {
                self.save_settings();
            }
            if response.double_clicked() {
                self.set_list_widths(defaults);
                self.save_settings();
            }
        }
        self.extra_dividers(ui, rect, cols, extra);
        ui.separator();
    }

    /// The lines on the left of the columns of the plugins, which change their widths.
    fn extra_dividers(&mut self, ui: &mut egui::Ui, rect: Rect, cols: ListColumns, extra: &[(Offered, f32)]) {
        use ferret_core::settings::{ExtraColumn, MAX_COLUMN, MIN_COLUMN};
        let t = theme::current(ui.ctx());
        for (i, (offered, width)) in extra.iter().enumerate().take(cols.extras) {
            let x = cols.extra(i, rect).left();
            let hit = Rect::from_center_size(pos2(x, rect.center().y), vec2(9.0, rect.height()));
            let id = ui.scope_id().with(("ferret-extra-divider", offered.id));
            let response = ui
                .interact(hit, id, Sense::click_and_drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            let stroke = if response.hovered() || response.dragged() {
                egui::Stroke::new(2.0, t.accent)
            } else {
                egui::Stroke::new(1.0, t.border)
            };
            ui.painter().vline(x, rect.y_range().shrink(3.0), stroke);
            let called = trf!("Width of the column {title}", title = offered.title);
            let (dx, ended) = crate::states::divider(ui, &response, &called);
            let new = if response.double_clicked() {
                f32::from(ExtraColumn::WIDTH)
            } else {
                (width - dx).clamp(MIN_COLUMN, MAX_COLUMN).round()
            };
            if new != *width
                && let Some(c) = self.settings.extra_columns.iter_mut().find(|c| c.id == offered.id)
            {
                c.width = new as u16;
            }
            if ended || response.double_clicked() {
                self.save_settings();
            }
        }
    }

    /// Widths of the Size and Modified columns: the folder's own, or the general ones.
    fn list_widths(&self) -> [f32; 2] {
        let own = self
            .tab()
            .location
            .dir()
            .and_then(|d| self.settings.folder_columns.get(&*d.to_string_lossy()));
        match own {
            Some(own) => {
                own.map(|w| f32::from(w).clamp(ferret_core::settings::MIN_COLUMN, ferret_core::settings::MAX_COLUMN))
            }
            None => self.settings.list_widths(),
        }
    }

    fn set_list_widths(&mut self, widths: [u16; 2]) {
        let dir = self.current_dir();
        let own = dir.and_then(|d| self.settings.folder_columns.get_mut(&*d.to_string_lossy()));
        match own {
            Some(own) => *own = widths,
            None => self.settings.list_columns = widths,
        }
    }

    pub(super) fn list_view(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let left = ui.available_rect_before_wrap().left();
        let extra = self.shown_columns();
        let widths: Vec<f32> = extra.iter().map(|(_, w)| *w).collect();
        let cols = ListColumns::fit(left, ui.available_width(), self.list_widths(), &widths);
        self.header(ui, cols, &extra, commands);
        let lines_top = ui.cursor().top();
        let rows = self.tab().lines();
        let now = SystemTime::now();
        let light = !self.is_dark();
        // Background first, so rows painted later win the hit test; it covers the empty
        // space below the last row. show_rows adds item_spacing to the row height, so it
        // must be zero here or the content gets taller than the rows (blank tail).
        let bg = self.background_area(ui, "ferret-list-bg", tr("File list"));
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
            let viewport = ui.available_height();
            let current: f32 = ui
                .ctx()
                .memory(|m| m.data.get_temp(ui.scope_id().with("ferret-list-offset")))
                .unwrap_or(0.0);
            let top = self.tab().line_of(c) as f32 * list_row(ui.ctx());
            let offset = if top < current {
                top
            } else if top + list_row(ui.ctx()) > current + viewport {
                top + list_row(ui.ctx()) - viewport
            } else {
                current
            };
            scroll = scroll.vertical_scroll_offset(offset.max(0.0));
            self.tab_mut().moved_lines = 0;
        }
        let moved = std::mem::take(&mut self.tab_mut().moved_lines);
        if moved != 0 {
            // Files came or went above: what is being looked at stays.
            let current: f32 = ui
                .ctx()
                .memory(|m| m.data.get_temp(ui.scope_id().with("ferret-list-offset")))
                .unwrap_or(0.0);
            scroll = scroll.vertical_scroll_offset((current + moved as f32 * list_row(ui.ctx())).max(0.0));
        }
        if self.settings.sync_panes && self.other.is_some() && self.drawing_other {
            scroll = scroll.vertical_scroll_offset(self.sync_scroll);
        }
        let side = ui.scope_id();
        let scroll = self.marquee_scrolled(side, scroll);
        let output = scroll.show_rows(ui, list_row(ui.ctx()), rows, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for line in range {
                let row = match self.tab().line(line) {
                    Ok(row) => row,
                    Err(group) => {
                        let group = group.clone();
                        self.group_heading(ui, &group, list_row(ui.ctx()));
                        continue;
                    }
                };
                let Some(entry) = self.tab().visible_entry(row).cloned() else {
                    continue;
                };
                self.list_row(ui, row, &entry, cols, &extra, now, light, commands);
            }
        });
        let mut rows = Layout::rows(output.inner_rect.width(), list_row(ui.ctx()));
        if self.marquee.is_some() {
            rows.lines = self
                .tab()
                .groups
                .iter()
                .enumerate()
                .flat_map(|(i, group)| {
                    (group.start..group.start + group.count)
                        .map(move |row| ((row + i + 1) as f32 * rows.step.y, row, 1))
                })
                .collect();
        }
        self.follow_marquee(ui, side, rows, &output);
        self.tab_mut().top_line = (output.state.clamped_offset().y / list_row(ui.ctx())).ceil() as usize;
        ui.ctx().memory_mut(|m| {
            m.data.insert_temp(
                ui.scope_id().with("ferret-list-offset"),
                output.state.clamped_offset().y,
            )
        });
        if !self.drawing_other {
            self.sync_scroll = output.state.clamped_offset().y;
        }
        // Faint column lines down the list, where the titles' dividers are.
        let t = theme::current(ui.ctx());
        let bottom = output.inner_rect.bottom();
        let faint = egui::Stroke::new(1.0, t.border.gamma_multiply(0.45));
        let starts = (0..cols.extras).map(|i| cols.extra(i, output.inner_rect).left());
        for x in starts.chain([cols.size_start(), cols.size_end]) {
            ui.painter().vline(x, lines_top..=bottom, faint);
        }
        self.background_menu(&bg, commands);
    }

    /// The heading of a group: a click on it selects its files.
    pub(super) fn group_heading(&mut self, ui: &mut egui::Ui, group: &ferret_core::group::Group, height: f32) {
        let t = theme::current(ui.ctx());
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
        let id = ui.scope_id().with(("ferret-group", &group.label));
        let response = ui.interact(rect, id, Sense::click());
        let text = format!("{}  ·  {}", group.label, format::items(group.count as u64));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
        if response.has_focus() {
            crate::states::paint_focus_ring(ui, rect, 4);
        }
        let color = if response.hovered() { t.accent } else { t.text };
        let font = crate::fonts::proportional(ui.ctx(), 12.5);
        let galley = crate::fonts::one_line(ui, &group.label, font.clone(), color, rect.width() * 0.6);
        let y = rect.bottom() - 6.0 - galley.size().y;
        let end = rect.left() + 10.0 + galley.size().x;
        ui.painter().galley(pos2(rect.left() + 10.0, y), galley, color);
        let count = ui.painter().layout_no_wrap(group.count.to_string(), font, t.text_muted);
        let line = end + 16.0 + count.size().x;
        ui.painter().galley(pos2(end + 8.0, y), count, t.text_muted);
        ui.painter().hline(
            line..=(rect.right() - 12.0).max(line),
            rect.bottom() - 13.0,
            egui::Stroke::new(1.0, t.border.gamma_multiply(0.6)),
        );
        let add = ui.input(|i| i.modifiers.command);
        if response.on_hover_text(tr("Select these files")).clicked() {
            self.tab_mut().select_group(group.start, add);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn list_row(
        &mut self,
        ui: &mut egui::Ui,
        row: usize,
        entry: &Entry,
        cols: ListColumns,
        extra: &[(Offered, f32)],
        now: SystemTime,
        light: bool,
        commands: &mut Vec<Command>,
    ) {
        let t = theme::current(ui.ctx());
        let (rect, response) = file_area(ui, vec2(ui.available_width(), list_row(ui.ctx())), &entry.path);
        let selected = self.tab().selected.contains(&entry.path);
        let cut = self
            .clipboard
            .as_ref()
            .is_some_and(|c| c.cut && c.paths.contains(&entry.path));
        let radius = crisol::style::get(ui.ctx()).control();
        // Zebra and divider options sit under the selection / hover fills.
        if self.settings.list_zebra && row % 2 == 1 && !selected {
            ui.painter().rect_filled(rect, 0.0, t.hover.gamma_multiply(0.35));
        }
        if self.settings.list_dividers {
            ui.painter().hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                egui::Stroke::new(1.0, t.border.gamma_multiply(0.4)),
            );
        }
        self.paint_row_state(ui, rect, &entry.path, selected, response.hovered());
        // Outlines go on the edge of the fill, not around it.
        let pill = rect.shrink2(vec2(3.0, 1.0));
        let ui_now = ui.input(|i| i.time);
        if let Some(alpha) = self.anim.pulse_alpha(&entry.path, ui_now, self.theme.reduced_motion()) {
            ui.painter()
                .rect_filled(pill, radius, t.accent.gamma_multiply(0.22 * alpha));
            ui.painter().rect_stroke(
                pill,
                radius,
                egui::Stroke::new(1.5, t.accent.gamma_multiply(0.85 * alpha)),
                egui::StrokeKind::Inside,
            );
            ui.ctx().request_repaint();
        }
        if self.tab().cursor == Some(row) && ui.memory(|m| m.focused().is_none()) {
            crate::states::say(ui, &response);
            crate::states::paint_focus_ring(ui, pill, radius);
        }
        self.paint_label_dot(ui, &entry.path, pos2(rect.left() + 6.0, rect.center().y), 3.5);
        let shift = self.unfold_arrow(ui, row, entry, rect, commands);
        if let Some((tex, tint)) = file_icon(&mut self.icons, ui.ctx(), entry, light, 18.0) {
            let r = Rect::from_center_size(pos2(rect.left() + 16.0 + shift, rect.center().y), Vec2::splat(18.0));
            let tint = if cut || entry.hidden {
                tint.gamma_multiply(0.55)
            } else {
                tint
            };
            ui.painter().image(tex.id(), r, crisol::FULL_UV, tint);
        }
        let text_color = if entry.hidden || cut { t.text_muted } else { t.text };
        let mut name_rect = cols.name(rect);
        name_rect.min.x = (name_rect.min.x + shift).min(name_rect.max.x - 40.0);
        let mut name_end = name_rect.right();
        let renaming = self.tab().rename.as_ref().is_some_and(|r| r.path == entry.path);
        if renaming {
            self.inline_rename(ui, name_rect.shrink2(vec2(0.0, 3.0)));
        } else {
            let name = entry.name.clone();
            // On the right of the name: how it compares with the other pane, or the
            // folder a search result is in.
            let note = match self
                .compared
                .as_ref()
                .filter(|_| self.other.is_some())
                .and_then(|c| c.marks.get(&entry.path))
            {
                Some(diff) => crate::panes::mark_look(*diff, &t).map(|(text, color)| (text.to_owned(), color)),
                None => self.result_note(&entry.path).map(|f| (f, t.text_muted)),
            };
            let mut room = name_rect.width() - CELL_PAD;
            // What a plugin says about the file (its state in Git).
            if let Some((text, color, tip)) = self.file_mark(&entry.path, &t) {
                let font = crate::fonts::monospace(ui.ctx(), 12.0);
                let galley = crate::fonts::one_line(ui, &text, font, color, 30.0);
                let at = pos2(
                    name_rect.right() - CELL_PAD - galley.size().x,
                    rect.center().y - galley.size().y / 2.0,
                );
                if let Some(tip) = tip {
                    let id = ui.scope_id().with(("plugin-mark", &entry.path));
                    ui.interact(Rect::from_min_size(at, galley.size()), id, Sense::hover())
                        .on_hover_text(tip);
                }
                room -= galley.size().x + CELL_PAD;
                ui.painter().galley(at, galley, color);
            }
            let note_right = name_rect.left() + room;
            if let Some((text, color)) = note {
                let font = crate::fonts::proportional(ui.ctx(), 11.5);
                // The line of a text says more than the name.
                let share = if self.result_line(&entry.path).is_some() {
                    0.7
                } else {
                    0.45
                };
                let galley = crate::fonts::one_line(ui, &text, font, color, room * share);
                room -= galley.size().x + CELL_PAD;
                ui.painter().galley(
                    pos2(note_right - galley.size().x, rect.center().y - galley.size().y / 2.0),
                    galley,
                    color,
                );
            }
            // Cut with "…" where the column ends.
            let galley =
                crate::fonts::one_line(ui, &name, crate::fonts::proportional(ui.ctx(), 13.0), text_color, room);
            let text_width = galley.size().x;
            ui.painter().galley(
                pos2(name_rect.left(), rect.center().y - galley.size().y / 2.0),
                galley,
                text_color,
            );
            name_end = name_rect.left() + text_width + 6.0;
            let mut after = text_width;
            if let Some(cloud) = entry.cloud {
                let center = pos2(name_rect.left() + after + 12.0, rect.center().y);
                if center.x + 8.0 < name_rect.right() {
                    self.cloud_badge(ui, entry, cloud, center);
                    after += 18.0;
                }
            }
            if entry.is_symlink {
                // A shortcut arrow after the name, with a plain-language tooltip.
                let center = pos2(name_rect.left() + after + 12.0, rect.center().y);
                if center.x + 8.0 < name_rect.right() {
                    self.link_badge(ui, entry, center);
                }
            }
        }
        for (i, (offered, _)) in extra.iter().enumerate().take(cols.extras) {
            let Some(cell) = ferret_core::columns::cell(&entry.path, offered.id) else {
                continue;
            };
            let room = cols.extra(i, rect).shrink2(vec2(CELL_PAD, 0.0));
            let font = crate::fonts::proportional(ui.ctx(), 12.5);
            let galley = crate::fonts::one_line(ui, &cell.text, font, t.text_muted, room.width());
            let x = if offered.right {
                room.right() - galley.size().x
            } else {
                room.left()
            };
            let at = pos2(x, rect.center().y - galley.size().y / 2.0);
            ui.painter().galley(at, galley, t.text_muted);
        }
        // Size: bytes for files; "items / size" for folders, with moving dots while
        // the folder is being measured.
        let size_cell = cols.size(rect).shrink2(vec2(CELL_PAD, 0.0));
        let measuring = entry.is_dir() && entry.total.is_none() && self.sizes.is_measuring(&entry.path);
        let dots = if measuring { LOADING_DOTS_WIDTH } else { 0.0 };
        let text = if entry.is_dir() {
            let items = format::folder(entry.items, entry.total);
            if measuring && !items.is_empty() {
                format!("{items} /")
            } else {
                items
            }
        } else {
            size_text(entry)
        };
        let font = crate::fonts::monospace(ui.ctx(), 12.0);
        let galley = crate::fonts::one_line(ui, &text, font, t.text_muted, size_cell.width() - dots);
        let text_right = size_cell.right() - dots;
        ui.painter().galley(
            pos2(text_right - galley.size().x, rect.center().y - galley.size().y / 2.0),
            galley,
            t.text_muted,
        );
        if measuring {
            loading_dots(ui, pos2(size_cell.right() - dots / 2.0, rect.center().y), t.text_muted);
        }
        let date = entry.modified.map(|m| format::relative(m, now)).unwrap_or_default();
        let date_cell = cols.modified(rect).shrink2(vec2(CELL_PAD, 0.0));
        let galley = crate::fonts::one_line(
            ui,
            &date,
            crate::fonts::proportional(ui.ctx(), 12.5),
            t.text_muted,
            date_cell.width(),
        );
        ui.painter().galley(
            pos2(
                date_cell.right() - galley.size().x,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            t.text_muted,
        );
        // Star toggle at the end of the row.
        let star_rect = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), Vec2::splat(20.0));
        let starred = self.settings.is_favorite(&entry.path);
        let star_resp = ui.interact(star_rect, ui.scope_id().with(("star", &entry.path)), Sense::click());
        let star_color = if starred {
            t.warning
        } else if star_resp.hovered() {
            t.text
        } else {
            t.text_muted
        };
        star_resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                starred,
                trf!("Star {name}", name = entry.name),
            )
        });
        if star_resp.has_focus() {
            crate::states::paint_focus_ring(ui, star_rect, 5);
        }
        if starred || response.hovered() || star_resp.hovered() || star_resp.has_focus() {
            self.icons.paint(ui, "star", star_rect.center(), 14.0, star_color);
        }
        let star_resp = star_resp.on_hover_text(if starred {
            tr("Remove from Starred")
        } else {
            tr("Add to Starred")
        });
        if star_resp.clicked() {
            commands.push(Command::ToggleFavorite(entry.path.clone()));
            return;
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
        let solid = Rect::from_x_y_ranges(rect.left() + 4.0..=name_end, rect.y_range());
        self.marquee_from_item(ui, &response, selected, solid);
        self.row_interaction(ui, row, entry, &response, commands);
    }

    /// The arrow that opens a folder inside the list. How much the rest goes to the right.
    fn unfold_arrow(
        &mut self,
        ui: &mut egui::Ui,
        row: usize,
        entry: &Entry,
        rect: Rect,
        commands: &mut Vec<Command>,
    ) -> f32 {
        if !self.settings.unfold_folders || !self.tab().unfolds() {
            return 0.0;
        }
        let shift = self.tab().depth(row) as f32 * crate::unfold::STEP;
        if !entry.is_dir() {
            return shift + ARROW;
        }
        let t = theme::current(ui.ctx());
        let open = self.tab().unfolded.is_open(&entry.path);
        let area = Rect::from_center_size(
            pos2(rect.left() + 12.0 + shift, rect.center().y),
            vec2(18.0, rect.height()),
        );
        let id = ui.scope_id().with(("unfold", &entry.path));
        let arrow = ui.interact(area, id, Sense::click());
        arrow.widget_info(|| {
            let text = if open {
                trf!("Close {name}", name = entry.name)
            } else {
                trf!("Open {name} here", name = entry.name)
            };
            egui::WidgetInfo::labeled(egui::Role::Button, true, text)
        });
        if arrow.has_focus() {
            crate::states::paint_focus_ring(ui, area, 4);
        }
        // An empty one has nothing to show.
        if entry.items != Some(0) || open {
            let color = if arrow.hovered() { t.text } else { t.text_muted };
            let icon = if open { "chevron-down" } else { "chevron-right" };
            self.icons.paint(ui, icon, area.center(), 13.0, color);
        }
        if arrow.clicked() {
            commands.push(Command::Unfold(entry.path.clone()));
        }
        shift + ARROW
    }

    /// The line of a search result with the text that was looked for.
    fn result_line(&self, path: &Path) -> Option<&ferret_core::query::Line> {
        self.tab().search.as_ref()?.lines.get(path)
    }

    /// Where a search result is: its folder, and the line with the text.
    fn result_note(&self, path: &Path) -> Option<String> {
        let line = self
            .result_line(path)
            .map(|l| trf!("line {n}: {text}", n = l.number, text = l.text));
        let parts: Vec<String> = self.result_folder(path).into_iter().chain(line).collect();
        (!parts.is_empty()).then(|| parts.join("  ·  "))
    }

    /// Folder of a search result, below the one searched.
    fn result_folder(&self, path: &Path) -> Option<String> {
        let tab = self.tab();
        tab.search.as_ref()?;
        let rel = path.parent()?.strip_prefix(tab.location.dir()?).ok()?;
        (!rel.as_os_str().is_empty()).then(|| rel.display().to_string())
    }
}
