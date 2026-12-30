//! The tabs one above the other, in the sidebar: with many of them their names can be read.
use std::path::{Path, PathBuf};

use crisol::egui::{self, Rect, Sense, Vec2, pos2};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::settings::ViewMode;
use ferret_core::trf;

use crate::app::App;
use crate::commands::Command;
use crate::dnd::{DropAction, PRIORITY_ITEM};
use crate::tab::Location;
use crate::tabbar::{TabBarEvent, TabBarItem};

/// What is shown of a tab.
pub(crate) struct Shown {
    label: String,
    icon: &'static str,
    pinned: bool,
    color: Option<String>,
    pub(crate) dir: Option<PathBuf>,
}

impl Shown {
    pub(crate) fn item(&self) -> TabBarItem<'_> {
        TabBarItem {
            label: &self.label,
            icon: self.icon,
            pinned: self.pinned,
            color: self.color.as_deref(),
        }
    }
}

pub(crate) fn command_of(event: TabBarEvent) -> Command {
    match event {
        TabBarEvent::Select(i) => Command::SelectTab(i),
        TabBarEvent::Close(i) => Command::CloseTab(i),
        TabBarEvent::Command(command) => command,
        TabBarEvent::TearOff(i) => Command::OfferTab(i),
        TabBarEvent::ToPane(i, slot) => Command::MoveTabToPane(i, slot),
        TabBarEvent::NewPane(i) => Command::TabToNewPane(i),
        TabBarEvent::Move { from, to } => Command::MoveTab(from, to),
    }
}

impl App {
    /// The tabs go in the sidebar, when it is in sight.
    pub(crate) fn tabs_are_vertical(&self) -> bool {
        self.settings.vertical_tabs && self.sidebar
    }

    pub(crate) fn shown_tabs(&self) -> Vec<Shown> {
        let raw: Vec<String> = self.tabs.iter().map(|t| t.location.label()).collect();
        let dirs: Vec<Option<PathBuf>> = self
            .tabs
            .iter()
            .map(|t| t.location.dir().map(Path::to_path_buf))
            .collect();
        let labels = crate::tabbar::disambiguate(&raw, &dirs);
        let of = |((tab, label), dir): ((&crate::tab::Tab, String), Option<PathBuf>)| Shown {
            label,
            icon: match () {
                () if tab.pinned => "pin",
                () if tab.view == ViewMode::Map => "chart-pie",
                () if tab.location == Location::MyPc => "monitor",
                () => "folder",
            },
            pinned: tab.pinned,
            color: tab.color.clone(),
            dir,
        };
        self.tabs.iter().zip(labels).zip(dirs).map(of).collect()
    }

    pub(crate) fn section_tabs(&mut self, ui: &mut egui::Ui, radius: egui::CornerRadius, commands: &mut Vec<Command>) {
        if !self.settings.vertical_tabs {
            return;
        }
        let (title, open) = self.section_title(ui, "tabs", tr("TABS"), commands);
        let add = Rect::from_center_size(
            pos2(title.rect.right() - 34.0, title.rect.center().y),
            Vec2::splat(20.0),
        );
        let plus = ui.interact(add, title.id.with("new"), Sense::click());
        plus.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("New tab (Ctrl+T)")));
        let t = theme::current(ui.ctx());
        let color = if plus.hovered() { t.text } else { t.text_muted };
        self.icons.paint(ui, "plus", add.center(), 14.0, color);
        if plus.has_focus() {
            crate::states::paint_focus_ring(ui, add, 4);
        }
        if plus.on_hover_text(tr("New tab (Ctrl+T)")).clicked() {
            commands.push(Command::NewTab);
        }
        if !open {
            return;
        }
        let tabs = self.shown_tabs();
        let mut rects = Vec::with_capacity(tabs.len());
        let mut dragged = None;
        for (i, tab) in tabs.iter().enumerate() {
            let (rect, row) = self.vertical_tab(ui, i, tab, radius, commands);
            rects.push(rect);
            if row.dragged_by(egui::PointerButton::Primary) || row.drag_stopped_by(egui::PointerButton::Primary) {
                dragged = Some((i, row));
            }
        }
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);
        let Some((from, row)) = dragged else { return };
        let Some(pointer) = ui.input(|i| i.pointer.latest_pos()) else {
            return;
        };
        // The place among the others where it would go, with a line there.
        let to = rects.iter().filter(|r| r.center().y < pointer.y).count();
        let line = match rects.get(to) {
            Some(rect) => rect.top(),
            None => rects.last().map_or(0.0, |r| r.bottom()),
        };
        ui.painter()
            .hline(row.rect.x_range(), line, egui::Stroke::new(2.0, t.accent));
        let to = if to > from { to - 1 } else { to };
        if row.drag_stopped() && to != from {
            commands.push(Command::MoveTab(from, to));
        }
    }

    fn vertical_tab(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        tab: &Shown,
        radius: egui::CornerRadius,
        commands: &mut Vec<Command>,
    ) -> (Rect, egui::Response) {
        let t = theme::current(ui.ctx());
        let active = i == self.active;
        let size = Vec2::new(ui.available_width(), crate::chrome::row_height(ui.ctx()));
        let (rect, row) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let row = row.on_hover_cursor(egui::CursorIcon::Default);
        row.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Tab, true, active, trf!("Tab: {what}", what = tab.label))
        });
        if active {
            ui.painter().rect_filled(rect, radius, t.selection);
        } else if row.hovered() {
            ui.painter().rect_filled(rect, radius, t.hover);
        }
        if row.has_focus() {
            crate::states::paint_focus_ring(ui, rect, radius);
        }
        let label = tab.color.as_deref();
        let label = ferret_core::labels::LABELS.iter().find(|(id, ..)| Some(*id) == label);
        let [r, g, b] = label.map_or([0; 3], |(.., rgb)| *rgb);
        let color = match label {
            Some(_) => egui::Color32::from_rgb(r, g, b),
            None if active => t.text,
            None => t.text_muted,
        };
        let y = rect.center().y;
        self.icons.paint(ui, tab.icon, pos2(rect.left() + 18.0, y), 15.0, color);
        let font = crate::fonts::proportional(ui.ctx(), 13.0);
        let name = crate::fonts::one_line(ui, &tab.label, font, t.text, rect.width() - 66.0);
        let at = pos2(rect.left() + 36.0, y - name.size().y / 2.0);
        ui.painter().galley(at, name, t.text);
        self.sidebar_hot |= row.hovered();

        let close = Rect::from_center_size(pos2(rect.right() - 16.0, y), Vec2::splat(20.0));
        if !tab.pinned {
            let cross = ui.interact(close, row.id.with("close"), Sense::click());
            cross.widget_info(|| {
                let name = trf!("Close tab: {what}", what = tab.label);
                egui::WidgetInfo::labeled(egui::Role::Button, true, name)
            });
            if active || row.hovered() || cross.hovered() || cross.has_focus() {
                let color = if cross.hovered() { t.text } else { t.text_muted };
                self.icons.paint(ui, "x", close.center(), 13.0, color);
            }
            if cross.has_focus() {
                crate::states::paint_focus_ring(ui, close, 4);
            }
            if cross.clicked() {
                commands.push(Command::CloseTab(i));
            }
        }
        if row.clicked() || row.drag_started() && !active || row.secondary_clicked() && !active {
            commands.push(Command::SelectTab(i));
        } else if row.middle_clicked() && !tab.pinned {
            commands.push(Command::CloseTab(i));
        }
        if let Some(event) = crate::tabbar::tab_menu(&row, &mut self.icons, i, &tab.item()) {
            commands.push(command_of(event));
        }
        if self.dnd.is_active()
            && !active
            && let Some(dir) = &tab.dir
        {
            let action = DropAction::MoveInto(dir.clone());
            self.dnd
                .register_rect(ui, rect, action, PRIORITY_ITEM, radius, &tab.label);
            let now = ui.input(|i| i.time);
            if self.dnd.check_tab_spring_load(i, rect, now) {
                commands.push(Command::SelectTab(i));
            }
        }
        (rect, row)
    }
}
