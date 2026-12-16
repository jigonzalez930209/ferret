//! Menus measured before painting: every row gets the width of the widest row, one font
//! size for labels and one for shortcuts, an icon on every row, and the popup is exactly
//! as wide as its rows.
use crisol::egui::{self, Align2, Sense, Stroke, pos2, vec2};
use crisol::{Icons, theme};

use crate::commands::Command;

pub const LABEL_SIZE: f32 = 12.5;
pub const KEY_SIZE: f32 = 11.0;
const ICON: f32 = 14.0;
const PAD_LEFT: f32 = 30.0;
const PAD_RIGHT: f32 = 10.0;
const KEY_GAP: f32 = 28.0;
const CHECK: f32 = 20.0;
const MIN_WIDTH: f32 = 170.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Item {
        icon: &'static str,
        label: String,
        key: &'static str,
        enabled: bool,
        danger: bool,
        checked: Option<bool>,
        command: Command,
    },
    Separator,
}

#[derive(Default)]
pub struct Menu {
    pub entries: Vec<Entry>,
}

impl Menu {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn item(mut self, icon: &'static str, label: impl Into<String>, key: &'static str, command: Command) -> Self {
        self.entries.push(Entry::Item {
            icon,
            label: label.into(),
            key,
            enabled: true,
            danger: false,
            checked: None,
            command,
        });
        self
    }

    pub fn toggle(
        self,
        icon: &'static str,
        label: impl Into<String>,
        key: &'static str,
        on: bool,
        command: Command,
    ) -> Self {
        let mut m = self.item(icon, label, key, command);
        if let Some(Entry::Item { checked, .. }) = m.entries.last_mut() {
            *checked = Some(on);
        }
        m
    }

    /// Enables or disables the last item.
    pub fn enabled(mut self, value: bool) -> Self {
        if let Some(Entry::Item { enabled, .. }) = self.entries.last_mut() {
            *enabled = value;
        }
        self
    }

    /// Paints the last item in the danger color.
    pub fn danger(mut self) -> Self {
        if let Some(Entry::Item { danger, .. }) = self.entries.last_mut() {
            *danger = true;
        }
        self
    }

    /// Like [`Self::item`], added only when `show` is true.
    pub fn item_if(
        self,
        show: bool,
        icon: &'static str,
        label: impl Into<String>,
        key: &'static str,
        command: Command,
    ) -> Self {
        if show {
            self.item(icon, label, key, command)
        } else {
            self
        }
    }

    pub fn separator(mut self) -> Self {
        if !self.entries.is_empty() && self.entries.last() != Some(&Entry::Separator) {
            self.entries.push(Entry::Separator);
        }
        self
    }

    /// Width every row gets: the widest content, never less than `MIN_WIDTH`.
    pub fn width(&self, ctx: &egui::Context) -> f32 {
        let style = crisol::style::get(ctx);
        let measure = |text: &str, size: f32| {
            ctx.fonts_mut(|f| {
                f.layout_no_wrap(text.to_owned(), style.font(size), egui::Color32::PLACEHOLDER)
                    .size()
                    .x
            })
        };
        self.entries
            .iter()
            .filter_map(|e| match e {
                Entry::Item {
                    label, key, checked, ..
                } => Some(
                    PAD_LEFT
                        + measure(label, LABEL_SIZE)
                        + if key.is_empty() {
                            0.0
                        } else {
                            KEY_GAP + measure(key, KEY_SIZE)
                        }
                        + if checked.is_some() { CHECK } else { 0.0 }
                        + PAD_RIGHT,
                ),
                Entry::Separator => None,
            })
            .fold(MIN_WIDTH, f32::max)
            .ceil()
    }

    pub fn row_height(ctx: &egui::Context) -> f32 {
        // Taller than the density's row when the text is larger.
        let style = crisol::style::get(ctx);
        style
            .menu_row_height()
            .max(24.0)
            .max((style.font_size(LABEL_SIZE) * 1.9).round())
    }

    /// Paints the menu inside a popup `ui`; returns the clicked command and closes it.
    pub fn show(self, ui: &mut egui::Ui, icons: &mut Icons) -> Option<Command> {
        crisol::compact_menu(ui);
        ui.spacing_mut().item_spacing.y = 0.0;
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        let style = crisol::style::get(&ctx);
        let width = self.width(&ctx);
        ui.set_min_width(width);
        ui.set_max_width(width);
        let height = Self::row_height(&ctx);
        let mut clicked = None;
        for entry in self.entries {
            match entry {
                Entry::Separator => {
                    let (rect, _) = ui.allocate_exact_size(vec2(width, 9.0), Sense::hover());
                    ui.painter()
                        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, t.border));
                }
                Entry::Item {
                    icon,
                    label,
                    key,
                    enabled,
                    danger,
                    checked,
                    command,
                } => {
                    let sense = if enabled { Sense::click() } else { Sense::hover() };
                    let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
                    if enabled && response.hovered() {
                        ui.painter().rect_filled(rect, style.item(), t.hover);
                    }
                    let color = if !enabled {
                        t.text_muted.gamma_multiply(0.6)
                    } else if danger {
                        t.danger
                    } else {
                        t.text
                    };
                    let icon_color = if danger && enabled { t.danger } else { t.text_muted };
                    icons.paint(ui, icon, pos2(rect.left() + 15.0, rect.center().y), ICON, icon_color);
                    ui.painter().text(
                        pos2(rect.left() + PAD_LEFT, rect.center().y),
                        Align2::LEFT_CENTER,
                        &label,
                        style.font(LABEL_SIZE),
                        color,
                    );
                    let mut right = rect.right() - PAD_RIGHT;
                    if let Some(on) = checked {
                        if on {
                            icons.paint(ui, "check", pos2(right - 7.0, rect.center().y), ICON, t.accent);
                        }
                        right -= CHECK;
                    }
                    if !key.is_empty() {
                        ui.painter().text(
                            pos2(right, rect.center().y),
                            Align2::RIGHT_CENTER,
                            key,
                            style.font(KEY_SIZE),
                            t.text_muted,
                        );
                    }
                    response.widget_info(|| {
                        let mut info = egui::WidgetInfo::labeled(egui::Role::MenuItem, enabled, &label);
                        info.selected = checked;
                        info
                    });
                    if response.clicked() {
                        clicked = Some(command);
                        ui.close();
                    }
                }
            }
        }
        clicked
    }
}

/// The rectangle a menu of `entries` rows would take (for tests and placement).
pub fn expected_size(menu: &Menu, ctx: &egui::Context) -> egui::Vec2 {
    let rows = menu.entries.iter().filter(|e| matches!(e, Entry::Item { .. })).count() as f32;
    let seps = menu.entries.iter().filter(|e| matches!(e, Entry::Separator)).count() as f32;
    vec2(menu.width(ctx), rows * Menu::row_height(ctx) + seps * 9.0)
}
