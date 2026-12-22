//! What the list shows when it has no files to show (empty, searching, no permission,
//! loading), the focus ring, and the chip with what is selected.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::BTreeMap;

use crisol::components::prelude::*;
use crisol::egui::{self, Rect, RichText, Sense, pos2, vec2};
use crisol::theme;
use ferret_core::format;

use crate::app::App;
use crate::button::Button;
use crate::commands::Command;

/// The outline of the item the keyboard is on, the same everywhere.
pub fn paint_focus_ring(ui: &egui::Ui, rect: Rect, radius: impl Into<egui::CornerRadius>) {
    let t = theme::current(ui.ctx());
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        radius,
        egui::Stroke::new(1.0, t.focus),
        egui::StrokeKind::Inside,
    );
}

/// An icon, a title and a hint in the middle of `rect`.
pub fn empty_state(ui: &mut egui::Ui, icons: &mut crisol::Icons, rect: Rect, icon: &str, title: &str, hint: &str) {
    let t = theme::current(ui.ctx());
    let c = rect.center();
    icons.paint(ui, icon, pos2(c.x, c.y - 34.0), 40.0, t.text_muted.gamma_multiply(0.6));
    let paint = |text: &str, y: f32, size: f32, color| {
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            crate::fonts::proportional(ui.ctx(), size),
            color,
            (rect.width() - 32.0).clamp(80.0, 420.0),
        );
        job.halign = egui::Align::Center;
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(pos2(c.x, y), galley, color);
    };
    paint(title, c.y, 15.0, t.text);
    paint(hint, c.y + 24.0, 12.5, t.text_muted);
}

/// Grey bars where the rows will be, when a folder takes a moment to load.
pub fn skeleton_rows(ui: &mut egui::Ui, row: f32) {
    let id = ui.scope_id().with("ferret-skeleton");
    let now = ui.input(|i| i.time);
    let start = ui.data_mut(|d| {
        let (start, seen) = d.get_temp::<(f64, f64)>(id).unwrap_or((now, now));
        // A gap means this is another load.
        let start = if now - seen > 0.3 { now } else { start };
        d.insert_temp(id, (start, now));
        start
    });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
    // Quick folders show their files without a flash of bars.
    if now - start < 0.18 {
        return;
    }
    let t = theme::current(ui.ctx());
    let area = ui.available_rect_before_wrap();
    let glow = 0.5 + 0.2 * ((now * 3.0).sin() as f32);
    let rows = (area.height() / row).floor().min(14.0) as usize;
    for i in 0..rows {
        let y = area.top() + (i as f32 + 0.5) * row;
        let width = area.width() * [0.32, 0.24, 0.4, 0.28][i % 4];
        let color = t.border.gamma_multiply(glow * (1.0 - i as f32 / 16.0));
        let bar = |x: f32, w: f32| Rect::from_center_size(pos2(x + w / 2.0, y), vec2(w, 9.0));
        ui.painter().rect_filled(bar(area.left() + 8.0, 16.0), 3.0, color);
        ui.painter().rect_filled(bar(area.left() + 34.0, width), 3.0, color);
    }
}

impl App {
    /// The error of a folder that cannot be listed.
    pub(crate) fn folder_error(&mut self, ui: &mut egui::Ui, error: &str, commands: &mut Vec<Command>) {
        let denied = {
            let e = error.to_lowercase();
            e.contains("permission denied") || e.contains("access is denied")
        };
        let missing = self.current_dir().is_some_and(|d| !d.exists());
        let server = self
            .current_dir()
            .filter(|d| missing && ferret_core::remote::is_remote(d));
        let profile = server
            .as_ref()
            .and_then(|d| ferret_core::remote::profile_of(d, &self.settings.remote_profiles).cloned());
        let lost = self
            .tab()
            .location
            .server()
            .is_some_and(|(base, _)| !ferret_core::net_client::connected().iter().any(|b| b == base));
        let (icon, title, hint) = if server.is_some() || lost {
            (
                "wifi-off",
                tr("The connection to the server was lost"),
                tr("Connect again to go on where you were."),
            )
        } else if denied {
            (
                "lock",
                tr("You cannot open this folder"),
                tr("It belongs to another user or to the system. Its owner or an administrator can give you access."),
            )
        } else if missing {
            (
                "folder-x",
                tr("This folder is not here any more"),
                tr("It was moved, renamed or deleted, or its drive was removed."),
            )
        } else {
            ("triangle-alert", tr("This folder cannot be shown"), error)
        };
        let rect = ui.available_rect_before_wrap();
        let top = Rect::from_min_size(rect.min, vec2(rect.width(), (rect.height() * 0.6).max(140.0)));
        empty_state(ui, &mut self.icons, top, icon, title, hint);
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.left(), top.center().y + 70.0), rect.max)),
            |ui| {
                ui.vertical_centered(|ui| {
                    if let (Some(dir), Some(profile)) = (&server, &profile) {
                        let busy = self.remote.job.is_some();
                        let label = if busy { tr("Connecting…") } else { tr("Connect Again") };
                        let button = Button::new(label).variant(ButtonVariant::Primary).enabled(!busy);
                        if button.show(ui).clicked() {
                            self.reconnect(profile.clone(), dir.clone());
                        }
                        ui.add_space(6.0);
                    }
                    if lost {
                        let busy = self.remote.job.is_some();
                        let label = if busy { tr("Connecting…") } else { tr("Connect Again") };
                        let button = Button::new(label).variant(ButtonVariant::Primary).enabled(!busy);
                        if button.show(ui).clicked() {
                            self.reconnect_server();
                        }
                        ui.add_space(6.0);
                    }
                    if self.tab().location.has_parent() && Button::new(tr("Go to the Folder Above")).show(ui).clicked()
                    {
                        commands.push(Command::Up);
                    }
                    if denied
                        && Button::new(tr("Open a Terminal Here"))
                            .variant(ButtonVariant::Ghost)
                            .show(ui)
                            .clicked()
                    {
                        commands.push(Command::OpenInTerminal(
                            self.current_dir().and_then(|d| d.parent().map(Into::into)),
                        ));
                    }
                });
            },
        );
    }

    /// "3 selected · 12 MB" floating over the files; a click tells what they are.
    pub(crate) fn selection_chip_ui(&mut self, ui: &mut egui::Ui, area: Rect) {
        let compact = self.settings.density == "compact" && self.settings.status_bar.selection;
        let n = self.tab().selected.len();
        let show = self.settings.selection_chip && !compact && n > 1 && !self.dnd.is_active();
        let time = if self.theme.reduced_motion() { 0.0 } else { 0.15 };
        let id = ui.scope_id().with("ferret-selection-chip");
        let shown = ui.ctx().animate_bool_with_time(id, show, time);
        if shown <= 0.0 || n < 2 {
            return;
        }
        let entries = self.tab().selected_entries();
        let size = |e: &ferret_core::Entry| if e.is_dir() { e.total.unwrap_or(0) } else { e.size };
        let bytes: u64 = entries.iter().map(|e| size(e)).sum();
        let folders = entries.iter().filter(|e| e.is_dir()).count();
        let mut kinds: BTreeMap<String, (usize, u64)> = BTreeMap::new();
        for e in entries.iter().filter(|e| !e.is_dir()) {
            let ext = e.extension();
            let kind = kinds
                .entry(if ext.is_empty() {
                    tr("no extension").into()
                } else {
                    format!(".{ext}")
                })
                .or_default();
            kind.0 += 1;
            kind.1 += e.size;
        }
        let mut kinds: Vec<_> = kinds.into_iter().collect();
        kinds.sort_by_key(|(_, (_, bytes))| std::cmp::Reverse(*bytes));
        let t = theme::current(ui.ctx());
        let text = trf!("{n} selected · {size}", n = n, size = format::size(bytes));
        let galley = ui
            .painter()
            .layout_no_wrap(text.clone(), crate::fonts::proportional(ui.ctx(), 12.5), t.text);
        let size = galley.size() + vec2(28.0, 14.0);
        let center = pos2(area.center().x, area.bottom() - 26.0 + (1.0 - shown) * 12.0);
        let mut clear = false;
        egui::Area::new(id.with("area"))
            .order(egui::Order::Middle)
            .fixed_pos(center - size / 2.0)
            .constrain_to(area)
            .show(ui.ctx(), |ui| {
                ui.set_opacity(shown);
                let (rect, chip) = ui.allocate_exact_size(size, Sense::click());
                let fill = if chip.hovered() { t.hover } else { t.surface_raised };
                crate::mypc::paint_card_shadow(ui.painter(), rect, 16, true);
                ui.painter().rect(
                    rect,
                    rect.height() / 2.0,
                    fill,
                    egui::Stroke::new(1.0, t.accent),
                    egui::StrokeKind::Inside,
                );
                ui.painter().galley(rect.center() - galley.size() / 2.0, galley, t.text);
                chip.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
                egui::Popup::menu(&chip).show(|ui| {
                    ui.set_min_width(200.0);
                    if folders > 0 {
                        ui.label(format::folder(Some(folders as u64), None).replace("item", "folder"));
                    }
                    for (kind, (count, bytes)) in kinds.iter().take(10) {
                        ui.horizontal(|ui| {
                            ui.label(format!("{count} × {kind}"));
                            ui.label(RichText::new(format::size(*bytes)).color(t.text_muted));
                        });
                    }
                    if kinds.len() > 10 {
                        ui.label(RichText::new(trf!("… and {x} more kinds", x = kinds.len() - 10)).color(t.text_muted));
                    }
                    ui.separator();
                    clear = ui.button(tr("Clear Selection")).clicked();
                });
            });
        if clear {
            self.tab_mut().selected.clear();
        }
    }

    /// The filters in use, each with a way to remove it.
    pub(crate) fn filter_chips(&mut self, ui: &mut egui::Ui) {
        let filters = ferret_core::query::filters(&self.tab().filter);
        if filters.is_empty() {
            return;
        }
        let t = theme::current(ui.ctx());
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for filter in &filters {
                let chip = ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("{filter}  ×")).size(crate::fonts::size(ui.ctx(), 12.0)),
                        )
                        .corner_radius(10.0)
                        .fill(t.selection),
                    )
                    .on_hover_text(tr("Remove this filter"));
                if chip.clicked() {
                    remove = Some(filter.clone());
                }
            }
        });
        if let Some(filter) = remove {
            let (hidden, gitignore) = (self.settings.show_hidden, self.settings.search_gitignore);
            let waker = self.waker.clone();
            let index = self.index_for(self.tab().location.dir());
            let tab = self.tab_mut();
            tab.filter = ferret_core::query::without(&tab.filter, &filter);
            if tab.search.take().is_some() {
                tab.start_search(tab.filter.clone(), hidden, gitignore, index, &waker);
            }
            tab.refilter();
        }
    }
}
