//! Ferret's own tab strip: a clearly marked active tab, a hand cursor and drag to reorder.
use crate::commands::Command;
use crate::menu::Menu;
use crisol::egui::{self, Color32, CornerRadius, FontId, Rect, Sense, Ui, Vec2};
use ferret_core::i18n::tr;
use ferret_core::trf;

const TAB_HEIGHT: f32 = 34.0;
const FONT: f32 = 12.5;

#[derive(Clone, Debug, PartialEq)]
pub enum TabBarEvent {
    Select(usize),
    Close(usize),
    Move {
        from: usize,
        to: usize,
    },
    Command(Command),
    /// Dragged out of the window, or "Move to New Window".
    TearOff(usize),
    /// Dragged to another folder of a split window, by its place.
    ToPane(usize, usize),
    /// Dragged to the edge of the files, to be one more folder there.
    NewPane(usize),
}

pub struct TabBarItem<'a> {
    pub label: &'a str,
    pub icon: &'a str,
    pub pinned: bool,
    /// Color label id.
    pub color: Option<&'a str>,
}

/// Labels that stay unique: a repeated folder name gets its parent folder after it.
pub fn disambiguate(labels: &[String], paths: &[Option<std::path::PathBuf>]) -> Vec<String> {
    labels
        .iter()
        .enumerate()
        .map(|(i, label)| {
            let twins = labels.iter().filter(|l| *l == label).count() > 1;
            let parent = paths
                .get(i)
                .and_then(|p| p.as_ref())
                .and_then(|p| p.parent())
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned());
            match (twins, parent) {
                (true, Some(parent)) => format!("{label} — {parent}"),
                _ => label.clone(),
            }
        })
        .collect()
}

/// Where a tab can be let go besides the strip.
pub struct Around<'a> {
    /// The other folders of a split, by their place.
    pub panes: &'a [(usize, Rect)],
    /// The files, when one more folder fits.
    pub room: Option<Rect>,
}

impl Around<'_> {
    /// What is under the pointer: what to light up, and what letting go there does.
    fn at(&self, p: egui::Pos2, tab: usize) -> Option<(Rect, TabBarEvent)> {
        if let Some(room) = self.room.filter(|room| room.contains(p)) {
            let edge = (room.width() * 0.12).clamp(40.0, 110.0);
            if p.x > room.right() - edge {
                let half = Rect::from_min_max(egui::pos2(room.center().x, room.top()), room.max);
                let half = if self.panes.is_empty() {
                    half
                } else {
                    Rect::from_min_max(egui::pos2(room.right() - edge, room.top()), room.max)
                };
                return Some((half, TabBarEvent::NewPane(tab)));
            }
        }
        let (slot, rect) = self.panes.iter().find(|(_, rect)| rect.contains(p))?;
        Some((*rect, TabBarEvent::ToPane(tab, *slot)))
    }
}

/// Draws the strip over `ui.max_rect()`; `controls` runs right-to-left in the last
/// `controls_width` points.
pub fn show(
    ui: &mut Ui,
    icons: &mut crisol::Icons,
    tabs: &[TabBarItem<'_>],
    active: usize,
    around: &Around<'_>,
    controls_width: f32,
    controls: impl FnOnce(&mut Ui, &mut crisol::Icons),
) -> Option<TabBarEvent> {
    let t = crisol::theme::current(ui.ctx());
    let bar = ui.max_rect();
    ui.painter().rect_filled(bar, 0.0, ui.visuals().window_fill);
    let area = Rect::from_min_max(
        egui::pos2(bar.left() + 6.0, bar.top()),
        egui::pos2((bar.right() - controls_width).max(bar.left() + 80.0), bar.bottom()),
    );
    let mut event = None;
    let drag_id = ui.scope_id().with("tab-drag");
    let mut rects: Vec<Rect> = Vec::with_capacity(tabs.len());
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            egui::ScrollArea::horizontal()
                .auto_shrink([false, true])
                .scroll_source(
                    egui::scroll_area::ScrollSource::SCROLL_BAR | egui::scroll_area::ScrollSource::MOUSE_WHEEL,
                )
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (index, tab) in tabs.iter().enumerate() {
                            let (rect, hit) = tab_button(ui, icons, &t, tab, index, index == active, drag_id);
                            rects.push(rect);
                            if event.is_none() {
                                event = hit;
                            }
                        }
                    });
                });
        },
    );
    // Drag to reorder: an insertion line follows the pointer, the move happens on release.
    // Letting go outside the window tears the tab off into a new window.
    let dragging: Option<usize> = ui.ctx().data(|d| d.get_temp(drag_id));
    if let Some(from) = dragging {
        let pos = ui.input(|i| i.pointer.latest_pos());
        let window = ui.ctx().content_rect();
        let outside = pos.is_none_or(|p| !window.contains(p)) && tabs.len() > 1;
        if outside {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Copy);
            ui.painter().text(
                bar.center(),
                egui::Align2::CENTER_CENTER,
                tr("Release to open in a new window"),
                FontId::proportional(12.5),
                t.accent,
            );
        } else if tabs.len() > 1
            && let Some((half, does)) = pos.and_then(|p| around.at(p, from))
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            let painter = ui
                .ctx()
                .layer_painter(egui::LayerId::new(egui::Order::Foreground, drag_id));
            painter.rect_filled(half, 4.0, t.accent.gamma_multiply(0.12));
            painter.rect_stroke(half, 4.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
            if !ui.input(|i| i.pointer.any_down()) {
                event = Some(does);
            }
        } else if let Some(pos) = pos {
            let to = rects
                .iter()
                .position(|r| pos.x < r.center().x)
                .unwrap_or(tabs.len())
                .min(tabs.len());
            let x = rects
                .get(to)
                .map(|r| r.left() - 1.0)
                .or_else(|| rects.last().map(|r| r.right() + 1.0));
            if let Some(x) = x {
                ui.painter().line_segment(
                    [egui::pos2(x, bar.top() + 6.0), egui::pos2(x, bar.bottom() - 4.0)],
                    egui::Stroke::new(2.0, t.accent),
                );
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if !ui.input(|i| i.pointer.any_down()) {
                let target = if to > from { to - 1 } else { to };
                if target != from {
                    event = Some(TabBarEvent::Move { from, to: target });
                }
            }
        }
        if !ui.input(|i| i.pointer.any_down()) {
            ui.ctx().data_mut(|d| d.remove::<usize>(drag_id));
            if outside {
                event = Some(TabBarEvent::TearOff(from));
            }
        } else {
            ui.ctx().request_repaint();
        }
    }
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(bar)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_space(2.0);
            controls(ui, icons);
        },
    );
    event
}

fn tab_button(
    ui: &mut Ui,
    icons: &mut crisol::Icons,
    t: &crisol::theme::Theme,
    tab: &TabBarItem<'_>,
    index: usize,
    active: bool,
    drag_id: egui::Id,
) -> (Rect, Option<TabBarEvent>) {
    let font = FontId::proportional(FONT);
    let text_width = ui
        .painter()
        .layout_no_wrap(tab.label.to_owned(), font.clone(), Color32::WHITE)
        .rect
        .width();
    let width = (text_width + 58.0).clamp(96.0, 240.0);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(
            width,
            (TAB_HEIGHT * (0.7 + 0.3 * crate::chrome::density_factor(ui.ctx()))).min(ui.max_rect().height().max(24.0)),
        ),
        Sense::click_and_drag(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Tab, true, active, trf!("Tab: {what}", what = tab.label))
    });
    let hovered = response.hovered();
    let radius = CornerRadius {
        nw: 6,
        ne: 6,
        sw: 0,
        se: 0,
    };
    if active {
        // Raised, tinted and underlined with the accent: unmistakable.
        ui.painter().rect_filled(rect, radius, ui.visuals().panel_fill);
        ui.painter().rect_filled(rect, radius, t.accent.gamma_multiply(0.10));
        let line = Rect::from_min_max(
            egui::pos2(rect.left(), rect.top()),
            egui::pos2(rect.right(), rect.top() + 2.5),
        );
        ui.painter().rect_filled(line, radius, t.accent);
    } else if hovered {
        ui.painter()
            .rect_filled(rect, radius, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    if let Some([r, g, b]) = tab.color.and_then(ferret_core::labels::color_of) {
        let line = Rect::from_min_max(
            egui::pos2(rect.left() + 4.0, rect.bottom() - 2.5),
            egui::pos2(rect.right() - 4.0, rect.bottom()),
        );
        ui.painter().rect_filled(line, 1.0, Color32::from_rgb(r, g, b));
    }
    let icon_color = if active {
        t.accent
    } else {
        ui.visuals().weak_text_color()
    };
    icons.paint(
        ui,
        tab.icon,
        egui::pos2(rect.left() + 15.0, rect.center().y),
        16.0,
        icon_color,
    );
    let color = if active {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let mut job = egui::text::LayoutJob::single_section(tab.label.to_owned(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 28.0 - 26.0).max(16.0));
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        egui::pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    let close_rect = Rect::from_center_size(egui::pos2(rect.right() - 13.0, rect.center().y), Vec2::splat(16.0));
    let close = ui.interact(close_rect, ui.scope_id().with(("tab-close", index)), Sense::click());
    let close = close.on_hover_text(tr("Close tab"));
    close.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, trf!("Close tab: {what}", what = tab.label))
    });
    if !tab.pinned && (active || hovered || close.hovered()) {
        if close.hovered() {
            ui.painter()
                .rect_filled(close_rect, 3.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        icons.paint(ui, "close", close_rect.center(), 12.0, ui.visuals().text_color());
    }
    if hovered || close.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.drag_started() && !close.hovered() {
        ui.ctx().data_mut(|d| d.insert_temp(drag_id, index));
    }
    let mut menu_event = None;
    if response.secondary_clicked() && !active {
        menu_event = Some(TabBarEvent::Select(index));
    }
    if let Some(event) = tab_menu(&response, icons, index, tab) {
        menu_event = Some(event);
    }
    let event = if menu_event.is_some() {
        menu_event
    } else if close.clicked() || response.middle_clicked() {
        Some(TabBarEvent::Close(index))
    } else if response.clicked() {
        Some(TabBarEvent::Select(index))
    } else {
        None
    };
    (rect, event)
}

/// The menu of a tab, wherever the tabs are.
pub(crate) fn tab_menu(
    response: &egui::Response,
    icons: &mut crisol::Icons,
    index: usize,
    tab: &TabBarItem<'_>,
) -> Option<TabBarEvent> {
    let t = crisol::theme::current(&response.ctx);
    let mut menu_event = None;
    response.context_menu(|ui| {
        let menu = Menu::new()
            .item(
                if tab.pinned { "pin-off" } else { "pin" },
                if tab.pinned { tr("Unpin Tab") } else { tr("Pin Tab") },
                "Ctrl+P",
                Command::TogglePinTabAt(index),
            )
            .item(
                "external-link",
                tr("Move to New Window"),
                "",
                Command::TearOffTab(index),
            )
            .item(
                "columns-2",
                tr("Move to the Other Side"),
                "",
                Command::MoveTabToOtherPane(index),
            )
            .item("copy", tr("Duplicate Tab"), "Ctrl+Shift+D", Command::DuplicateTab)
            .separator()
            .item("x", tr("Close Tab"), "Ctrl+W", Command::CloseTab(index))
            .enabled(!tab.pinned)
            .item("panel-left-close", tr("Close Other Tabs"), "", Command::CloseOtherTabs)
            .item(
                "panel-right-close",
                tr("Close Tabs to the Right"),
                "",
                Command::CloseTabsToRight,
            );
        if let Some(command) = menu.show(ui, icons) {
            menu_event = Some(TabBarEvent::Command(command));
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let colors = ferret_core::labels::LABELS
                .iter()
                .map(|(id, name, rgb)| (Some(*id), tr(name), *rgb));
            for (id, name, [r, g, b]) in std::iter::once((None, tr("No color"), [128; 3])).chain(colors) {
                let (dot, hit) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                if id.is_some() {
                    ui.painter()
                        .circle_filled(dot.center(), 6.0, Color32::from_rgb(r, g, b));
                } else {
                    icons.paint(ui, "circle-off", dot.center(), 13.0, t.text_muted);
                }
                if tab.color == id {
                    ui.painter()
                        .circle_stroke(dot.center(), 7.5, egui::Stroke::new(1.5, t.text));
                }
                hit.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, trf!("Tab color: {name}", name = name))
                });
                if hit.on_hover_text(name).clicked() {
                    menu_event = Some(TabBarEvent::Command(Command::SetTabColor(index, id.map(str::to_owned))));
                    ui.close();
                }
            }
        });
    });
    menu_event
}
