//! Settings dialog: appearance and themes, plugins, shortcuts, copy engine, general.
mod appearance;
mod general;
mod plugin_catalogs;
mod plugin_permissions;
mod plugins_page;
mod shortcuts;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText, Sense, vec2};
use crisol::{Theme, theme};
use ferret_core::i18n::{later, tr};
use ferret_core::trf;

use crate::app::{App, SettingsPage};
use crate::preferences::spotlight;

const PAGES: [(SettingsPage, &str, &str); 6] = [
    (SettingsPage::Appearance, "palette", later("Themes & Mode")),
    (SettingsPage::Behavior, "mouse-pointer-click", later("Behavior")),
    (SettingsPage::Plugins, "puzzle", later("Plugins")),
    (SettingsPage::Shortcuts, "keyboard", later("Shortcuts")),
    (SettingsPage::Copy, "zap", later("Copy Engine")),
    (SettingsPage::General, "settings", later("General")),
];

/// A theme card: a swatch strip of the theme's own colors, name and family.
pub(crate) fn theme_card(ui: &mut egui::Ui, tokens: &Theme, name: &str, family: &str, active: bool) -> egui::Response {
    let t = theme::current(ui.ctx());
    let scale = crisol::style::get(ui.ctx()).text_scale().max(1.0);
    let (rect, response) = ui.allocate_exact_size(vec2(160.0 * scale, 92.0 * scale), Sense::click());
    let radius = crisol::style::get(ui.ctx()).container();
    ui.painter().rect_filled(rect, radius, tokens.background);
    let stroke = if active {
        egui::Stroke::new(2.0, t.focus)
    } else {
        egui::Stroke::new(1.0, t.border)
    };
    ui.painter().rect_stroke(rect, radius, stroke, egui::StrokeKind::Inside);
    let side = egui::Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(36.0, 40.0));
    ui.painter().rect_filled(side, 3.0, tokens.surface);
    for (i, c) in [tokens.accent, tokens.text, tokens.text_muted, tokens.success]
        .into_iter()
        .enumerate()
    {
        let bar = egui::Rect::from_min_size(
            rect.min + vec2(52.0, 10.0 + i as f32 * 9.0),
            vec2(80.0 - i as f32 * 14.0, 5.0),
        );
        ui.painter().rect_filled(bar, 2.0, c);
    }
    let text_width = rect.width() - 16.0;
    let title = crate::fonts::one_line(
        ui,
        name,
        crate::fonts::proportional(ui.ctx(), 13.0),
        tokens.text,
        text_width,
    );
    let title_pos = rect.left_bottom() + vec2(8.0, -28.0 * scale - title.size().y / 2.0);
    ui.painter().galley(title_pos, title, tokens.text);
    let sub = if active {
        trf!("{family} · Active", family = family)
    } else {
        family.to_owned()
    };
    let sub = crate::fonts::one_line(
        ui,
        &sub,
        crate::fonts::proportional(ui.ctx(), 11.0),
        tokens.text_muted,
        text_width,
    );
    let sub_pos = rect.left_bottom() + vec2(8.0, -12.0 * scale - sub.size().y / 2.0);
    ui.painter().galley(sub_pos, sub, tokens.text_muted);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, active, name));
    response
}

fn summarize_extensions(exts: &[String]) -> String {
    const MAX_SHOWN: usize = 10;
    if exts.len() <= MAX_SHOWN {
        exts.join(", ")
    } else {
        trf!(
            "{join}, +{max_shown} more",
            join = exts[..MAX_SHOWN].join(", "),
            max_shown = exts.len() - MAX_SHOWN
        )
    }
}

/// Something that keeps its place when it is not seen.
fn with_place<R>(ui: &mut egui::Ui, seen: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    ui.scope(|ui| {
        if !seen {
            ui.set_invisible();
        }
        add(ui)
    })
}

fn paint_truncated_title(ui: &mut egui::Ui, text: &str, max_width: f32, color: Color32) {
    let font = crate::fonts::proportional(ui.ctx(), 13.5);
    let galley = crate::fonts::one_line(ui, text, font, color, max_width.max(40.0));
    let size = galley.size();
    let (rect, _) = ui.allocate_exact_size(vec2(max_width.max(40.0).min(size.x), size.y.max(20.0)), Sense::hover());
    ui.painter()
        .galley(egui::pos2(rect.left(), rect.center().y - size.y / 2.0), galley, color);
}

/// Labelled switches in as many columns as fit. A narrow pane uses one column
/// and the label wraps, so nothing runs off the side of the dialog.
pub(crate) fn switch_grid(ui: &mut egui::Ui, items: &mut [(&mut bool, &str)]) -> bool {
    if items.is_empty() {
        return false;
    }
    let gap = 12.0;
    let min_cell = 200.0;
    let width = ui.available_width();
    let width = if width.is_finite() && width > 1.0 {
        width
    } else {
        min_cell
    };
    let cols = ((width + gap) / (min_cell + gap)).floor().max(1.0) as usize;
    let cols = cols.min(items.len());
    let cell = (width - gap * (cols - 1) as f32) / cols as f32;
    let mut changed = false;
    for chunk in items.chunks_mut(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (value, label) in chunk {
                ui.allocate_ui_with_layout(
                    vec2(cell, 22.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_max_width(cell);
                        changed |= labelled_switch(ui, value, label);
                    },
                );
            }
        });
    }
    changed
}

/// The 36 pt switch plus a label that wraps inside whatever width is left.
fn labelled_switch(ui: &mut egui::Ui, value: &mut bool, label: &str) -> bool {
    let mut changed = crisol::switch(ui, value, label);
    let from = ui.min_rect();
    let rest = ui.available_width().max(24.0);
    ui.scope(|ui| {
        ui.set_max_width(rest);
        let response = ui.add(
            egui::Label::new(RichText::new(label).size(crate::fonts::size(ui.ctx(), 13.0)))
                .wrap_mode(egui::TextWrapMode::Wrap)
                // The switch is reached with Tab, and has the same name.
                .sense(Sense::CLICK),
        );
        spotlight(ui, &response.clone().with_new_rect(response.rect.union(from)), label);
        if response.clicked() {
            *value = !*value;
            changed = true;
        }
    });
    changed
}

impl App {
    pub fn ui_settings(&mut self, ctx: &egui::Context) {
        let shown = egui::Id::unique("ferret-settings-shown");
        if !self.settings_open {
            ctx.data_mut(|d| d.remove::<bool>(shown));
            return;
        }
        // The keyboard goes in with it: a screen reader says where it is only then.
        let opens = !ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default(shown), true));
        let mut open = true;
        // Wider with larger text, but never wider than the window.
        let scale = crisol::style::get(ctx).text_scale().max(1.0);
        let width = (780.0 * scale).min(ctx.content_rect().width() - 32.0);
        Dialog::new("ferret-settings", tr("Settings"), &mut open)
            .close(tr("Close"))
            .width(width)
            .show(ctx, |ui| {
                // As tall on every page and with whatever is searched: a dialog that has grown
                // does not shrink again.
                let size = vec2(ui.available_width(), crate::sheet::room(ctx, 520.0));
                let row = egui::Layout::left_to_right(egui::Align::Min);
                ui.allocate_ui_with_layout(size, row, |ui| {
                    ui.set_min_height(size.y);
                    // The rail shrinks with the dialog so the switches still have a column.
                    let rail = (170.0 * scale).min((ui.available_width() - 200.0).max(112.0));
                    ui.vertical(|ui| {
                        ui.set_width(rail);
                        ui.set_max_height(size.y);
                        for (page, icon, label) in PAGES {
                            if crate::chrome::place_row(
                                ui,
                                &mut self.icons,
                                icon,
                                tr(label),
                                self.settings_page == page,
                            )
                            .clicked()
                            {
                                self.settings_page = page;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let content = ui.available_width();
                        ui.set_max_height(size.y);
                        if self.settings_search(ui, opens) {
                            return;
                        }
                        // Sideways too: what a computer has (names, fonts) never widens the
                        // window.
                        egui::ScrollArea::both()
                            .max_width(content)
                            .auto_shrink(false)
                            .show(ui, |ui| {
                                let w = ui.available_width();
                                if w.is_finite() && w > 1.0 {
                                    ui.set_width(w);
                                }
                                match self.settings_page {
                                    SettingsPage::Appearance => self.page_appearance(ui),
                                    SettingsPage::Plugins => self.page_plugins(ui),
                                    SettingsPage::Shortcuts => self.page_shortcuts(ui),
                                    SettingsPage::Copy => self.page_copy(ui),
                                    SettingsPage::Behavior => self.page_behavior(ui),
                                    SettingsPage::General => self.page_general(ui),
                                }
                                if self.settings.advanced_settings {
                                    self.changed_section(ui, self.settings_page);
                                }
                            });
                    });
                });
            });
        if !open {
            self.settings_open = false;
        }
    }
}

/// A select of percentages; returns the one picked this frame. A value that is not
/// offered (edited by hand in the settings file) shows as its own entry.
fn percent_select(ui: &mut egui::Ui, label: &str, offered: &[u16], current: u16) -> Option<u16> {
    let mut values = offered.to_vec();
    if !values.contains(&current) {
        values.push(current);
        values.sort_unstable();
    }
    let labels: Vec<(usize, String)> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            (
                i,
                if *v == 100 {
                    tr("100 % (default)").to_owned()
                } else {
                    format!("{v} %")
                },
            )
        })
        .collect();
    let mut index = values.iter().position(|v| *v == current).unwrap_or(0);
    if select_found(ui, label, &mut index, &labels) {
        return values.get(index).copied();
    }
    None
}

/// A select the settings search can go to.
fn select_found(ui: &mut egui::Ui, label: &str, index: &mut usize, labels: &[(usize, String)]) -> bool {
    let r = ui.scope(|ui| Select::new(label, index, labels).width(150.0).show(ui));
    spotlight(ui, &r.response, label);
    r.inner
}

/// Colors by extension for the plain icons.
fn icon_colors(ui: &mut egui::Ui, colors: &mut std::collections::BTreeMap<String, String>) -> bool {
    let mut changed = false;
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        for (ext, hex) in colors.iter_mut() {
            let mut rgb = ferret_core::theme_file::parse_hex(hex).unwrap_or([128; 3]);
            ui.label(format!(".{ext}"));
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                *hex = ferret_core::theme_file::to_hex(rgb);
                changed = true;
            }
            if ui
                .small_button("×")
                .on_hover_text(trf!("Remove .{ext}", ext = ext))
                .clicked()
            {
                remove = Some(ext.clone());
            }
        }
        let id = egui::Id::unique("ferret-icon-color-ext");
        let mut ext: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        ui.add(crate::fonts::field(&mut ext).hint_text("pdf").desired_width(56.0));
        let clean = ext.trim().trim_start_matches('.').to_lowercase();
        if ui
            .add_enabled(!clean.is_empty(), egui::Button::new(tr("Add Color")))
            .clicked()
        {
            colors.insert(clean, "#e5534b".into());
            ext.clear();
            changed = true;
        }
        ui.data_mut(|d| d.insert_temp(id, ext));
    });
    if let Some(ext) = remove {
        colors.remove(&ext);
        changed = true;
    }
    changed
}
