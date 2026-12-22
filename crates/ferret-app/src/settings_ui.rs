//! Settings dialog: appearance and themes, plugins, shortcuts, copy engine, general.
use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText, Sense, vec2};
use crisol::{Theme, ThemeId, theme};
use ferret_core::props::HashAlgo;
use ferret_core::settings::{ConflictPolicy, TEXT_SIZES, UI_SCALES, ViewMode};

use crate::app::{App, SettingsPage};
use crate::preferences::{heading, spotlight};
use crate::themes;

const PAGES: [(SettingsPage, &str, &str); 6] = [
    (SettingsPage::Appearance, "palette", "Themes & Mode"),
    (SettingsPage::Behavior, "mouse-pointer-click", "Behavior"),
    (SettingsPage::Plugins, "puzzle", "Plugins"),
    (SettingsPage::Shortcuts, "keyboard", "Shortcuts"),
    (SettingsPage::Copy, "zap", "Copy Engine"),
    (SettingsPage::General, "settings", "General"),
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
        format!("{family} · Active")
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
        format!("{}, +{} more", exts[..MAX_SHOWN].join(", "), exts.len() - MAX_SHOWN)
    }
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
                .sense(Sense::click()),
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
        if !self.settings_open {
            return;
        }
        let mut open = true;
        // Wider with larger text, but never wider than the window.
        let scale = crisol::style::get(ctx).text_scale().max(1.0);
        let width = (780.0 * scale).min(ctx.content_rect().width() - 32.0);
        Dialog::new("ferret-settings", "Settings", &mut open)
            .width(width)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    // The rail shrinks with the dialog so the switches still have a column.
                    let rail = (170.0 * scale).min((ui.available_width() - 200.0).max(112.0));
                    ui.vertical(|ui| {
                        ui.set_width(rail);
                        for (page, icon, label) in PAGES {
                            if crate::chrome::place_row(ui, &mut self.icons, icon, label, self.settings_page == page)
                                .clicked()
                            {
                                self.settings_page = page;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let content = ui.available_width();
                        ui.set_min_height(440.0);
                        if self.settings_search(ui) {
                            return;
                        }
                        egui::ScrollArea::vertical()
                            .max_height(490.0)
                            .max_width(content)
                            .auto_shrink([false, true])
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

    fn page_appearance(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        Label::new("Themes & Appearance").strong().show(ui);
        ui.add_space(6.0);
        let mut follow = self.theme.follow_system();
        if switch_grid(ui, &mut [(&mut follow, "Follow the system light / dark mode")]) {
            self.theme.set_follow_system(&ctx, follow);
            self.save_settings();
        }
        let mut reduced = self.theme.reduced_motion();
        if switch_grid(ui, &mut [(&mut reduced, "Reduce motion")]) {
            self.theme.set_reduced_motion(&ctx, reduced);
            self.save_settings();
        }
        let mut touch = self.settings.touch;
        if switch_grid(ui, &mut [(&mut touch, "Large text and touch")]) {
            self.settings.touch = touch;
            self.apply_appearance(&ctx);
            self.save_settings();
        }
        self.day_section(ui);
        ui.add_space(8.0);
        heading(ui, "Built-in themes");
        let custom_active = self.settings.theme.strip_prefix("custom:").map(str::to_owned);
        ui.horizontal_wrapped(|ui| {
            for id in ThemeId::ALL {
                let active = custom_active.is_none() && self.theme.requested() == id;
                if theme_card(ui, &Theme::for_id(id), id.label(), id.family(), active).clicked() {
                    self.set_builtin_theme(&ctx, id);
                }
            }
        });
        let all = self.settings.advanced_settings || custom_active.is_some();
        if all {
            self.custom_themes_section(ui, custom_active.as_deref());
        }
        ui.add_space(8.0);
        heading(ui, "Accent and density");
        ui.horizontal_wrapped(|ui| {
            let accents: [(Option<&str>, &str); 6] = [
                (None, "Theme"),
                (Some("#58a6ff"), "Blue"),
                (Some("#8250df"), "Purple"),
                (Some("#1a7f37"), "Green"),
                (Some("#e06c2b"), "Orange"),
                (Some("#cf222e"), "Red"),
            ];
            for (hex, name) in accents {
                let selected = self.settings.accent.as_deref() == hex;
                let color = hex
                    .and_then(ferret_core::theme_file::parse_hex)
                    .map(|[r, g, b]| Color32::from_rgb(r, g, b));
                let (rect, r) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                ui.painter()
                    .circle_filled(rect.center(), 9.0, color.unwrap_or(t.accent));
                if selected {
                    ui.painter()
                        .circle_stroke(rect.center(), 11.0, egui::Stroke::new(2.0, t.text));
                }
                if r.on_hover_text(name).clicked() {
                    self.settings.accent = hex.map(str::to_owned);
                    self.apply_appearance(&ctx);
                    self.save_settings();
                }
            }
            ui.add_space(16.0);
            let options = [
                ("compact".to_owned(), "Compact".to_owned()),
                ("default".to_owned(), "Cozy".to_owned()),
                ("comfortable".to_owned(), "Spacious".to_owned()),
            ];
            let mut density = self.settings.density.clone();
            let labels: Vec<(usize, String)> = options.iter().enumerate().map(|(i, (_, l))| (i, l.clone())).collect();
            let mut index = options.iter().position(|(k, _)| *k == density).unwrap_or(1);
            if Select::new("Density", &mut index, &labels).width(140.0).show(ui) {
                density = options.get(index).map(|o| o.0.clone()).unwrap_or_default();
                self.settings.density = density;
                self.apply_appearance(&ctx);
                self.save_settings();
            }
        });
        ui.add_space(8.0);
        heading(ui, "Size");
        ui.horizontal_wrapped(|ui| {
            if let Some(percent) = percent_select(ui, "Text size", &TEXT_SIZES, self.settings.text_size) {
                self.set_text_size(&ctx, percent);
            }
            ui.add_space(16.0);
            if let Some(percent) = percent_select(ui, "Interface scale", &UI_SCALES, self.settings.ui_scale) {
                self.set_ui_scale(&ctx, percent);
            }
        });
        ui.label(
            RichText::new(
                "Text size changes only the letters; interface scale enlarges everything (Ctrl++ / Ctrl+- / Ctrl+0).",
            )
            .color(t.text_muted)
            .size(crate::fonts::size(ui.ctx(), 11.5)),
        );
        if self.settings.advanced_settings {
            self.type_section(ui);
        }
    }

    fn custom_themes_section(&mut self, ui: &mut egui::Ui, custom_active: Option<&str>) {
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            heading(ui, "Custom themes");
            if let Some(dir) = self.themes_dir()
                && Button::new("Open themes folder")
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
            {
                let _ = std::fs::create_dir_all(&dir);
                let _ = open::that_detached(&dir);
            }
        });
        ui.label(
            RichText::new("Drop a .toml theme in the themes folder; it is loaded without restarting.")
                .size(crate::fonts::size(ui.ctx(), 11.5))
                .color(t.text_muted),
        );
        let mut customs = self.custom_themes.clone();
        customs.sort_by_key(|t| !self.settings.favorite_themes.contains(&t.id));
        let mut action = None;
        let mut trash = None;
        ui.horizontal_wrapped(|ui| {
            for theme in &customs {
                let active = custom_active == Some(theme.id.as_str());
                let family = if theme.file.dark {
                    "Custom · Dark"
                } else {
                    "Custom · Light"
                };
                let tokens = themes::to_crisol(theme);
                let card = theme_card(ui, &tokens, &theme.file.name, family, active);
                if card.clicked() {
                    self.set_custom_theme(&ctx, &theme.id);
                }
                let file = self
                    .themes_dir()
                    .map(|d| d.join(format!("{}.toml", theme.id)))
                    .filter(|f| f.is_file());
                card.context_menu(|ui| {
                    let mut first = self.settings.favorite_themes.contains(&theme.id);
                    if ui.checkbox(&mut first, "Show First").changed() {
                        if first {
                            self.settings.favorite_themes.insert(theme.id.clone());
                        } else {
                            self.settings.favorite_themes.remove(&theme.id);
                        }
                        self.save_settings();
                    }
                    if ui.button("Duplicate and Edit").clicked() {
                        action = Some((theme.clone(), None));
                    }
                    if ui
                        .add_enabled(file.is_some(), egui::Button::new("Edit or Rename"))
                        .clicked()
                    {
                        action = Some((theme.clone(), Some(theme.id.clone())));
                    }
                    if ui
                        .add_enabled(file.is_some(), egui::Button::new("Move to Trash"))
                        .clicked()
                    {
                        trash.clone_from(&file);
                    }
                });
            }
        });
        if let Some((theme, editing)) = action {
            let name = match &editing {
                Some(_) => theme.file.name.clone(),
                None => format!("{} copy", theme.file.name),
            };
            let tokens = themes::to_crisol(&theme);
            self.theme_draft = Some(crate::theme_editor::Draft::from_theme(&name, &tokens, editing));
            self.apply_appearance(&ctx);
        }
        if let Some(file) = trash {
            match ferret_core::ops::trash(std::slice::from_ref(&file)) {
                Ok(()) => {
                    if self.settings.theme.strip_prefix("custom:") == file.file_stem().and_then(|s| s.to_str()) {
                        let mode = if self.is_dark() {
                            ThemeId::GithubDark
                        } else {
                            ThemeId::GithubLight
                        };
                        self.set_builtin_theme(&ctx, mode);
                    }
                    self.reload_custom_themes();
                }
                Err(e) => self.toast_result(Err(e.to_string())),
            }
        }
        for e in &self.theme_errors {
            ui.label(
                RichText::new(e)
                    .color(t.danger)
                    .size(crate::fonts::size(ui.ctx(), 11.5)),
            );
        }
        ui.add_space(8.0);
        self.theme_editor_ui(ui);
        ui.add_space(8.0);
        heading(ui, "Shape and depth");
        ui.horizontal_wrapped(|ui| {
            let corners = [
                ("sharp".to_owned(), "Sharp".to_owned()),
                ("rounded".to_owned(), "Rounded".to_owned()),
                ("pill".to_owned(), "Pill".to_owned()),
            ];
            let labels: Vec<(usize, String)> = corners.iter().enumerate().map(|(i, (_, l))| (i, l.clone())).collect();
            let mut index = corners
                .iter()
                .position(|(k, _)| *k == self.settings.corner_style)
                .unwrap_or(1);
            if select_found(ui, "Corners", &mut index, &labels) {
                self.settings.corner_style = corners.get(index).map(|c| c.0.clone()).unwrap_or_default();
                self.apply_appearance(&ctx);
                self.save_settings();
            }
            let cards = [
                (String::new(), "Cards: the same".to_owned()),
                ("sharp".to_owned(), "Cards: sharp".to_owned()),
                ("rounded".to_owned(), "Cards: rounded".to_owned()),
                ("pill".to_owned(), "Cards: very round".to_owned()),
            ];
            let labels: Vec<(usize, String)> = cards.iter().enumerate().map(|(i, (_, l))| (i, l.clone())).collect();
            let mut index = cards
                .iter()
                .position(|(k, _)| *k == self.settings.card_corners)
                .unwrap_or(0);
            if select_found(ui, "Card corners", &mut index, &labels) {
                self.settings.card_corners = cards.get(index).map(|c| c.0.clone()).unwrap_or_default();
                self.apply_appearance(&ctx);
                self.save_settings();
            }
        });
        if switch_grid(ui, &mut [(&mut self.settings.flat_shadows, "Flat (no shadows)")]) {
            self.apply_appearance(&ctx);
            self.save_settings();
        }
    }

    /// Light and dark by the hour, and the accent of the desktop.
    fn day_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut changed = switch_grid(
            ui,
            &mut [
                (&mut self.settings.theme_schedule, "Light by day, dark by night"),
                (&mut self.settings.system_accent, "Accent color of the desktop"),
            ],
        );
        if self.settings.theme_schedule {
            ui.horizontal(|ui| {
                for (label, value) in [
                    ("Light from", &mut self.settings.light_from),
                    ("Dark from", &mut self.settings.dark_from),
                ] {
                    ui.label(label);
                    let r = ui.add(crate::fonts::field(value).desired_width(56.0));
                    changed |= r.changed();
                    if ferret_core::desktop::parse_clock(value).is_none() {
                        ui.label(RichText::new("like 07:30").color(theme::current(ui.ctx()).danger));
                    }
                }
            });
        }
        if changed {
            self.schedule_dark = None;
            self.apply_appearance(&ctx);
            self.save_settings();
        }
    }

    /// Fonts, text size of each part of the window and the look of the file icons.
    fn type_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut changed = false;
        ui.add_space(8.0);
        heading(ui, "Text size by area");
        ui.horizontal_wrapped(|ui| {
            for (label, value) in [
                ("Sidebar", &mut self.settings.sidebar_text),
                ("Files", &mut self.settings.list_text),
                ("Previewer", &mut self.settings.preview_text),
            ] {
                ui.label(label);
                changed |= ui
                    .add(egui::DragValue::new(value).range(75..=150).suffix(" %"))
                    .changed();
            }
        });
        ui.add_space(8.0);
        heading(ui, "Fonts");
        for (label, mono) in [("Interface font", false), ("Fixed-width font", true)] {
            let value = if mono {
                &mut self.settings.mono_font
            } else {
                &mut self.settings.ui_font
            };
            ui.horizontal(|ui| {
                ui.add_sized([120.0, 24.0], egui::Label::new(label));
                let shown = if value.is_empty() {
                    "The system's".to_owned()
                } else {
                    value.clone()
                };
                let button = ui.button(shown);
                button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                egui::Popup::menu(&button).show(|ui| {
                    ui.set_min_width(240.0);
                    if ui.selectable_label(value.is_empty(), "The system's").clicked() {
                        value.clear();
                        changed = true;
                    }
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for name in crate::fonts::families(mono) {
                            if ui.selectable_label(*value == name, &name).clicked() {
                                *value = name;
                                changed = true;
                            }
                        }
                    });
                });
            });
        }
        ui.add_space(8.0);
        heading(ui, "File icons");
        changed |= switch_grid(ui, &mut [(&mut self.settings.plain_icons, "Plain icons in one color")]);
        if self.settings.plain_icons {
            changed |= icon_colors(ui, &mut self.settings.icon_colors);
        }
        if changed {
            self.apply_appearance(&ctx);
            self.save_settings();
        }
    }

    fn page_plugins(&mut self, ui: &mut egui::Ui) {
        use crate::plugins::{MarketplaceFilter, PluginTab, is_user_installed, user_plugins_dir};

        let t = theme::current(ui.ctx());
        ui.horizontal(|ui| {
            Label::new("Plugins").strong().show(ui);
            let installed_label = format!("Installed ({})", self.plugins.len());
            if Button::new(&installed_label)
                .size(Size::Sm)
                .variant(if self.plugin_catalog.tab == PluginTab::Installed {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .show(ui)
                .clicked()
            {
                self.plugin_catalog.tab = PluginTab::Installed;
            }
            if Button::new("Marketplace")
                .size(Size::Sm)
                .variant(if self.plugin_catalog.tab == PluginTab::Marketplace {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .show(ui)
                .clicked()
            {
                self.plugin_catalog.tab = PluginTab::Marketplace;
                if !self.plugin_catalog.fetched_once && !self.plugin_catalog.loading && !self.suppress_window_spawn {
                    self.refresh_plugin_catalog();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(dir) = user_plugins_dir()
                    && Button::new("Open folder")
                        .size(Size::Sm)
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = open::that_detached(&dir);
                }
                if Button::new("Rescan")
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    self.rediscover_plugins();
                }
            });
        });
        ui.add_space(6.0);

        match self.plugin_catalog.tab {
            PluginTab::Installed => {
                ui.label(
                    RichText::new(
                        "Plugins are external programs described by plugin.toml. They run only when enabled, \
                         one request at a time, with a timeout.",
                    )
                    .size(crate::fonts::size(ui.ctx(), 11.5))
                    .color(t.text_muted),
                );
                let available = ferret_plugins::sandbox::available();
                let mut sandbox = self.settings.plugin_sandbox;
                let label = if available {
                    "Run plugins in a sandbox (read-only files, no internet unless allowed)"
                } else {
                    "Run plugins in a sandbox (needs bubblewrap, not found)"
                };
                if ui
                    .add_enabled(available, egui::Checkbox::new(&mut sandbox, label))
                    .changed()
                {
                    self.settings.plugin_sandbox = sandbox;
                    self.save_settings();
                    self.apply_plugin_policies();
                }
                ui.add_space(6.0);
                if self.plugins.is_empty() {
                    ui.label(
                        RichText::new("No plugins found. Open the Marketplace tab to install official plugins.")
                            .color(t.text_muted),
                    );
                }
                let plugins = self.plugins.clone();
                let mut changed = false;
                let mut uninstall_target: Option<(String, String)> = None;
                let mut grant_change: Option<(String, Vec<ferret_plugins::Permission>)> = None;
                for p in &plugins {
                    let m = &p.manifest;
                    let removable = is_user_installed(p);
                    let on = self.settings.enabled_plugins.contains(&m.id);
                    let card_id = ui.scope_id().with(("installed-plugin-card", &m.id));
                    let prev_rect = ui.data(|d| d.get_temp::<egui::Rect>(card_id));
                    let card_hovered = prev_rect.is_some_and(|r| ui.rect_contains_pointer(r));
                    let stroke = if on {
                        egui::Stroke::new(1.5, t.accent)
                    } else {
                        egui::Stroke::new(1.0, t.border)
                    };
                    egui::Frame::new()
                        .fill(t.surface)
                        .stroke(stroke)
                        .corner_radius(crisol::style::get(ui.ctx()).container())
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let right_reserve = 34.0 + if removable && card_hovered { 30.0 } else { 0.0 };
                                let title = format!("{}  {}", m.name, m.version);
                                paint_truncated_title(ui, &title, ui.available_width() - right_reserve, t.text);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let (eye_icon, eye_tip) = if on {
                                        ("eye", "Disable plugin")
                                    } else {
                                        ("eye-off", "Enable plugin")
                                    };
                                    if IconButton::new(eye_icon, eye_tip)
                                        .active(on)
                                        .show(ui, &mut self.icons)
                                        .clicked()
                                    {
                                        if on {
                                            self.settings.enabled_plugins.retain(|id| id != &m.id);
                                        } else {
                                            self.settings.enabled_plugins.push(m.id.clone());
                                        }
                                        changed = true;
                                    }
                                    if removable
                                        && card_hovered
                                        && IconButton::new("trash-2", "Uninstall")
                                            .show(ui, &mut self.icons)
                                            .clicked()
                                    {
                                        uninstall_target = Some((m.id.clone(), m.name.clone()));
                                    }
                                });
                            });
                            if !m.description.is_empty() {
                                ui.label(
                                    RichText::new(&m.description)
                                        .size(crate::fonts::size(ui.ctx(), 12.0))
                                        .color(t.text_muted),
                                );
                            }
                            let asked = m.consent_needed();
                            if !asked.is_empty() {
                                let decided = self.settings.plugin_grants.get(&m.id).cloned();
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(if decided.is_some() {
                                            "Allowed to:"
                                        } else {
                                            "Will ask to:"
                                        })
                                        .size(crate::fonts::size(ui.ctx(), 11.5))
                                        .color(t.text_muted),
                                    );
                                    for perm in &asked {
                                        let name = crate::plugin_v2::permission_name(*perm);
                                        let mut on = decided.as_ref().is_some_and(|d| d.iter().any(|g| g == name));
                                        if ui.checkbox(&mut on, perm.describe()).changed() {
                                            let mut now: Vec<ferret_plugins::Permission> = asked
                                                .iter()
                                                .copied()
                                                .filter(|p| {
                                                    decided.as_ref().is_some_and(|d| {
                                                        d.iter().any(|g| g == crate::plugin_v2::permission_name(*p))
                                                    })
                                                })
                                                .collect();
                                            if on {
                                                now.push(*perm);
                                            } else {
                                                now.retain(|p| p != perm);
                                            }
                                            grant_change = Some((m.id.clone(), now));
                                        }
                                    }
                                });
                            }
                            let mut points = Vec::new();
                            for a in &m.actions {
                                let mut s = format!("menu: {}", a.title);
                                if a.toolbar {
                                    s.push_str(" (toolbar)");
                                }
                                if a.batch {
                                    s.push_str(" (batch)");
                                }
                                points.push(s);
                            }
                            for w in &m.widgets {
                                points.push(format!("widget: {}", w.title));
                            }
                            for pv in &m.previewers {
                                let mut kinds = summarize_extensions(&pv.extensions);
                                if pv.directories {
                                    let sep = if kinds.is_empty() { "" } else { ", " };
                                    kinds = format!("folders{sep}{kinds}");
                                }
                                points.push(format!("previews: {kinds}"));
                            }
                            if !points.is_empty() {
                                ui.label(
                                    RichText::new(points.join(" · "))
                                        .font(crate::fonts::monospace(ui.ctx(), 11.0))
                                        .color(t.text_muted),
                                );
                            }
                            ui.label(
                                RichText::new(p.dir.display().to_string())
                                    .font(crate::fonts::monospace(ui.ctx(), 10.5))
                                    .color(t.text_muted),
                            );
                            let rect = ui.min_rect().expand(10.0);
                            ui.data_mut(|d| d.insert_temp(card_id, rect));
                        });
                    ui.add_space(4.0);
                }
                for e in &self.plugin_errors {
                    ui.label(
                        RichText::new(e)
                            .color(t.danger)
                            .size(crate::fonts::size(ui.ctx(), 11.5)),
                    );
                }
                if let Some((id, granted)) = grant_change {
                    self.set_plugin_grants(&id, &granted);
                }
                if changed {
                    self.save_settings();
                    self.preview.clear_cache();
                    self.preview.path = None;
                }
                if let Some((id, name)) = uninstall_target {
                    self.uninstall_plugin(&id, &name);
                }
            }
            PluginTab::Marketplace => {
                ui.horizontal(|ui| {
                    let right_controls = 72.0
                        + if self.plugin_catalog.query.is_empty() {
                            0.0
                        } else {
                            28.0
                        };
                    let search_w = (ui.available_width() - right_controls).max(120.0);
                    let search_resp = ui.add(
                        crate::fonts::field(&mut self.plugin_catalog.query)
                            .desired_width(search_w)
                            .hint_text("Search plugins or extensions (pdf, svg, rs)…"),
                    );
                    let search_clicked = IconButton::new("search", "Search").show(ui, &mut self.icons).clicked();
                    let enter_pressed = search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (search_clicked || enter_pressed)
                        && self.plugin_catalog.entries.is_empty()
                        && !self.plugin_catalog.loading
                        && !self.suppress_window_spawn
                    {
                        self.refresh_plugin_catalog();
                    }
                    if !self.plugin_catalog.query.is_empty()
                        && IconButton::new("x", "Clear search").show(ui, &mut self.icons).clicked()
                    {
                        self.plugin_catalog.query.clear();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let refresh_tip = if self.plugin_catalog.loading {
                            "Refreshing catalog…"
                        } else {
                            "Refresh catalog"
                        };
                        if IconButton::new("refresh-cw", refresh_tip)
                            .show(ui, &mut self.icons)
                            .clicked()
                            && !self.plugin_catalog.loading
                        {
                            self.refresh_plugin_catalog();
                        }
                    });
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (filter, label) in [
                        (MarketplaceFilter::All, "All"),
                        (MarketplaceFilter::Available, "Available"),
                        (MarketplaceFilter::Installed, "Installed"),
                        (MarketplaceFilter::Updates, "Updates"),
                    ] {
                        if Button::new(label)
                            .size(Size::Sm)
                            .variant(if self.plugin_catalog.filter == filter {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .show(ui)
                            .clicked()
                        {
                            self.plugin_catalog.filter = filter;
                        }
                    }
                });
                ui.add_space(6.0);
                if self.plugin_catalog.loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Fetching official plugin catalog…").color(t.text_muted));
                    });
                }
                if let Some(err) = &self.plugin_catalog.error {
                    ui.label(
                        RichText::new(err)
                            .color(t.danger)
                            .size(crate::fonts::size(ui.ctx(), 11.5)),
                    );
                }
                let updates = self.plugin_catalog.updates(&self.plugins).len();
                if updates > 0
                    && self.plugin_catalog.installing.is_none()
                    && Button::new(&format!("Update All ({updates})"))
                        .size(Size::Sm)
                        .show(ui)
                        .clicked()
                {
                    self.update_all_plugins();
                }
                let entries = self.plugin_catalog.filtered_entries(&self.plugins);
                let installing_id = self.plugin_catalog.installing.clone();
                if entries.is_empty() && !self.plugin_catalog.loading {
                    let empty_msg = if self.plugin_catalog.entries.is_empty() {
                        "Click \"Refresh\" to load official plugins from ferret-official-plugin."
                    } else {
                        "No plugins match your search or filter."
                    };
                    ui.label(
                        RichText::new(empty_msg)
                            .color(t.text_muted)
                            .size(crate::fonts::size(ui.ctx(), 11.5)),
                    );
                }
                let mut uninstall_target: Option<(String, String)> = None;
                for entry in entries {
                    let installed = self.plugins.iter().find(|p| p.manifest.id == entry.id);
                    let installed_version = installed.map(|p| p.manifest.version.clone());
                    let removable = installed.is_some_and(is_user_installed);
                    let is_installing = installing_id.as_deref() == Some(entry.id.as_str());
                    let card_id = ui.scope_id().with(("marketplace-plugin-card", &entry.id));
                    let prev_rect = ui.data(|d| d.get_temp::<egui::Rect>(card_id));
                    let card_hovered = prev_rect.is_some_and(|r| ui.rect_contains_pointer(r));
                    Card::new().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let badge_w = if installed_version.is_some() { 112.0 } else { 0.0 };
                            let icons_w = if is_installing {
                                28.0
                            } else if card_hovered {
                                30.0 + if removable { 30.0 } else { 0.0 }
                            } else {
                                0.0
                            };
                            let right_reserve = badge_w + icons_w + 8.0;
                            let title = format!("{}  {}", entry.name, entry.version);
                            paint_truncated_title(ui, &title, ui.available_width() - right_reserve, t.text);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if is_installing {
                                    ui.spinner();
                                } else if card_hovered {
                                    let (icon, tip) = if installed_version.as_deref() == Some(entry.version.as_str()) {
                                        ("refresh-cw", "Reinstall plugin")
                                    } else if installed_version.is_some() {
                                        ("download", "Update plugin")
                                    } else {
                                        ("download", "Install plugin")
                                    };
                                    if IconButton::new(icon, tip).show(ui, &mut self.icons).clicked()
                                        && installing_id.is_none()
                                    {
                                        self.install_official_plugin(entry.clone());
                                    }
                                    if removable
                                        && IconButton::new("trash-2", "Uninstall plugin")
                                            .show(ui, &mut self.icons)
                                            .clicked()
                                    {
                                        uninstall_target = Some((entry.id.clone(), entry.name.clone()));
                                    }
                                }
                                if let Some(ver) = &installed_version {
                                    let badge = if ver == &entry.version {
                                        format!("Installed {ver}")
                                    } else {
                                        format!("Update {ver} -> {}", entry.version)
                                    };
                                    Badge::new(&badge).tone(Tone::Accent).show(ui);
                                }
                            });
                        });
                        if !entry.description.is_empty() {
                            ui.label(
                                RichText::new(&entry.description)
                                    .size(crate::fonts::size(ui.ctx(), 12.0))
                                    .color(t.text_muted),
                            );
                        }
                        if !entry.extensions.is_empty() {
                            ui.label(
                                RichText::new(format!("previews: {}", summarize_extensions(&entry.extensions)))
                                    .font(crate::fonts::monospace(ui.ctx(), 11.0))
                                    .color(t.text_muted),
                            );
                        }
                        let rect = ui.min_rect().expand(10.0);
                        ui.data_mut(|d| d.insert_temp(card_id, rect));
                    });
                    ui.add_space(4.0);
                }
                if let Some((id, name)) = uninstall_target {
                    self.uninstall_plugin(&id, &name);
                }
            }
        }
    }

    fn page_copy(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        Label::new("Copy Engine").strong().show(ui);
        ui.add_space(6.0);
        let mut changed = switch_grid(
            ui,
            &mut [(
                &mut self.settings.copy.verify,
                "Verify every file with a checksum after copying",
            )],
        );
        let algos = [
            (HashAlgo::Blake3, "BLAKE3 (fast)".to_owned()),
            (HashAlgo::Sha256, "SHA-256".to_owned()),
        ];
        changed |= Select::new("Checksum", &mut self.settings.copy.hash, &algos)
            .width(200.0)
            .show(ui);
        let policies = [
            (ConflictPolicy::Ask, "Ask".to_owned()),
            (ConflictPolicy::Overwrite, "Overwrite".to_owned()),
            (ConflictPolicy::OverwriteIfNewer, "Overwrite if newer".to_owned()),
            (ConflictPolicy::Skip, "Skip".to_owned()),
            (ConflictPolicy::Rename, "Keep both (rename)".to_owned()),
        ];
        changed |= Select::new("When a file exists", &mut self.settings.copy.conflict, &policies)
            .width(200.0)
            .show(ui);
        let buffers = [
            (256u32, "256 KiB".to_owned()),
            (1024, "1 MiB".to_owned()),
            (4096, "4 MiB".to_owned()),
            (16384, "16 MiB".to_owned()),
        ];
        changed |= Select::new("Buffer", &mut self.settings.copy.buffer_kib, &buffers)
            .width(200.0)
            .show(ui);
        let mut closes = vec![
            (0u32, "Never".to_owned()),
            (2, "After 2 s".to_owned()),
            (4, "After 4 s".to_owned()),
            (8, "After 8 s".to_owned()),
            (15, "After 15 s".to_owned()),
        ];
        let current = self.settings.copy.auto_close_secs;
        if !closes.iter().any(|(secs, _)| *secs == current) {
            closes.push((current, format!("After {current} s")));
        }
        changed |= Select::new("Close when done", &mut self.settings.copy.auto_close_secs, &closes)
            .width(200.0)
            .show(ui);
        let mut limits = vec![
            (0u32, "No limit".to_owned()),
            (1, "1 MB/s".to_owned()),
            (5, "5 MB/s".to_owned()),
            (10, "10 MB/s".to_owned()),
            (25, "25 MB/s".to_owned()),
            (50, "50 MB/s".to_owned()),
            (100, "100 MB/s".to_owned()),
        ];
        let current = self.settings.copy.limit_mb;
        if !limits.iter().any(|(mb, _)| *mb == current) {
            limits.push((current, format!("{current} MB/s")));
        }
        changed |= Select::new("Speed limit", &mut self.settings.copy.limit_mb, &limits)
            .width(200.0)
            .show(ui);
        let retries = [
            (0u32, "Don't retry".to_owned()),
            (1, "Once".to_owned()),
            (3, "3 times".to_owned()),
            (5, "5 times".to_owned()),
        ];
        changed |= Select::new("Retry on errors", &mut self.settings.copy.retries, &retries)
            .width(200.0)
            .show(ui);
        changed |= ui
            .checkbox(
                &mut self.settings.copy.resume,
                "Continue interrupted copies where they stopped",
            )
            .on_hover_text("A file that failed keeps its partial copy; copying it again continues it")
            .changed();
        ui.add_space(8.0);
        ui.label(RichText::new("Devices & servers").strong());
        changed |= ui
            .checkbox(&mut self.settings.notify_devices, "Tell me when a drive is plugged in")
            .changed();
        changed |= ui
            .checkbox(
                &mut self.settings.discover_servers,
                "Show servers on this network in My PC",
            )
            .on_hover_text("Looks for SMB, SFTP, WebDAV and FTP servers that announce themselves (mDNS)")
            .changed();
        ui.horizontal(|ui| {
            ui.label("Give up connecting after");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.remote_timeout_secs)
                        .range(5..=120)
                        .suffix(" s"),
                )
                .changed();
        });
        ui.label(
            RichText::new(
                "Files are written to a temporary .ferret-part file and renamed when complete. \
                 Failed files are logged and the rest of the batch continues. A window that \
                 finished without errors closes by itself; pointing at it keeps it open.",
            )
            .size(crate::fonts::size(ui.ctx(), 11.5))
            .color(t.text_muted),
        );
        if changed {
            self.save_settings();
        }
    }

    /// Toolbar buttons, status bar segments and sidebar sections to show.
    fn layout_section(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        changed |= self.toolbar_editor(ui);
        heading(ui, "Status bar");
        let sb = &mut self.settings.status_bar;
        changed |= switch_grid(
            ui,
            &mut [
                (&mut sb.item_count, "Item count"),
                (&mut sb.selection, "Selection size"),
                (&mut sb.free_space, "Free space"),
                (&mut sb.clipboard, "Clipboard"),
                (&mut sb.transfers, "Transfer progress"),
                (&mut sb.hints, "Shortcut hints"),
            ],
        );
        ui.add_space(6.0);
        heading(ui, "Sidebar sections");
        let sec = &mut self.settings.sidebar_sections;
        changed |= switch_grid(
            ui,
            &mut [
                (&mut sec.starred, "Starred"),
                (&mut sec.devices, "Devices"),
                (&mut sec.frequent, "Frequent folders"),
            ],
        );
        if Button::new("Reset layout")
            .size(Size::Sm)
            .variant(ButtonVariant::Ghost)
            .show(ui)
            .clicked()
        {
            self.settings.toolbar = Default::default();
            self.settings.toolbar_order.clear();
            self.settings.toolbar_extra.clear();
            self.settings.section_order.clear();
            self.settings.collapsed_sections.clear();
            self.settings.status_bar = Default::default();
            self.settings.sidebar_sections = Default::default();
            changed = true;
        }
        ui.add_space(8.0);
        changed
    }

    /// Pick a familiar behavior; the exact changes are listed before they are applied.
    fn presets_section(&mut self, ui: &mut egui::Ui) {
        use ferret_core::presets::Preset;
        let ctx = ui.ctx().clone();
        let id = egui::Id::unique("preset-pending");
        let pending: Option<usize> = ctx.data(|d| d.get_temp(id));
        heading(ui, "Behavior preset");
        ui.horizontal_wrapped(|ui| {
            for (i, preset) in Preset::ALL.iter().enumerate() {
                if Button::new(preset.label())
                    .size(Size::Sm)
                    .variant(if pending == Some(i) {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    })
                    .show(ui)
                    .on_hover_text(preset.blurb())
                    .clicked()
                {
                    ctx.data_mut(|d| d.insert_temp(id, i));
                }
            }
        });
        if let Some(preset) = pending.and_then(|i| Preset::ALL.get(i).copied()) {
            let lines = preset.diff(&self.settings);
            ui.label(preset.blurb());
            if lines.is_empty() {
                ui.label("Nothing would change: your settings already match.");
            }
            for line in &lines {
                ui.label(RichText::new(format!("• {line}")).font(crate::fonts::monospace(ui.ctx(), 12.0)));
            }
            ui.horizontal(|ui| {
                if Button::new("Apply").size(Size::Sm).show(ui).clicked() {
                    preset.apply(&mut self.settings);
                    self.apply_appearance(&ctx);
                    self.save_settings();
                    self.toasts.success(format!("Applied \"{}\"", preset.label()));
                    ctx.data_mut(|d| d.remove::<usize>(id));
                }
                if Button::new("Cancel")
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    ctx.data_mut(|d| d.remove::<usize>(id));
                }
            });
        }
        ui.add_space(8.0);
    }

    fn page_general(&mut self, ui: &mut egui::Ui) {
        Label::new("General").strong().show(ui);
        ui.add_space(6.0);
        self.presets_section(ui);
        let all = self.settings.advanced_settings;
        let mut changed = false;
        if all {
            changed |= self.layout_section(ui);
            self.layouts_section(ui);
        }
        let mut hidden = self.settings.show_hidden;
        if switch_grid(ui, &mut [(&mut hidden, "Show hidden files")]) {
            self.handle(&ui.ctx().clone(), crate::commands::Command::ToggleHidden);
        }
        changed |= switch_grid(ui, &mut [(&mut self.settings.show_preview, "Show the previewer")]);
        if all {
            changed |= switch_grid(
                ui,
                &mut [
                    (&mut self.settings.list_zebra, "Alternate row shading in List view"),
                    (&mut self.settings.list_dividers, "Row dividers in List view"),
                ],
            );
        }
        let views = [
            (ViewMode::List, "List".to_owned()),
            (ViewMode::Grid, "Grid".to_owned()),
            (ViewMode::Columns, "Columns".to_owned()),
        ];
        let view = ui.scope(|ui| {
            Select::new("Default view", &mut self.settings.view, &views)
                .width(200.0)
                .show(ui)
        });
        spotlight(ui, &view.response, "Default view");
        changed |= view.inner;
        ui.horizontal(|ui| {
            ui.label(format!(
                "{} folders remember their own view.",
                self.settings.folder_views.len()
            ));
            if Button::new("Forget")
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
            {
                self.settings.folder_views.clear();
                changed = true;
            }
        });
        if all {
            changed |= self.media_section(ui);
            changed |= self.usage_section(ui);
        }
        if let Some(path) = self.config_dir.as_ref().map(|d| d.join("settings.toml")) {
            ui.label(RichText::new(path.display().to_string()).font(crate::fonts::monospace(ui.ctx(), 11.0)));
        }
        ui.add_space(10.0);
        heading(ui, "Updates");
        changed |= switch_grid(
            ui,
            &mut [
                (&mut self.settings.updates.enabled, "Enable update checks"),
                (
                    &mut self.settings.updates.auto,
                    "Download updates automatically in the background",
                ),
            ],
        );
        if let Ok(exe) = crate::updater::current_exe_path()
            && crate::updater::safety::backup_of(&exe).is_file()
            && ui
                .button("Go Back to the Previous Version")
                .on_hover_text("Puts back the version this one replaced; it opens on the next start")
                .clicked()
        {
            let result = crate::updater::safety::rollback(&exe);
            self.toast_result(result.map(|()| "The previous version opens the next time you start Ferret.".into()));
        }
        if Button::new("Check for Updates")
            .size(Size::Sm)
            .variant(ButtonVariant::Secondary)
            .show(ui)
            .clicked()
        {
            self.check_for_updates();
        }
        if self.settings.advanced_settings {
            ui.add_space(10.0);
            self.index_section(ui);
        }
        self.transfer_section(ui);
        if changed {
            self.save_settings();
        }
    }
}

impl App {
    /// Disk usage reports: exclusions and what counts as an old file.
    fn usage_section(&mut self, ui: &mut egui::Ui) -> bool {
        let t = theme::current(ui.ctx());
        let mut changed = false;
        ui.add_space(10.0);
        heading(ui, "Disk usage");
        changed |= switch_grid(
            ui,
            &mut [(
                &mut self.settings.scan_one_filesystem,
                "Reports stay on one drive (skip other mounted drives)",
            )],
        );
        ui.label("Leave out of reports, one per line (name, *.pattern or /path):");
        let id = egui::Id::unique("scan-exclude-text");
        let mut text = ui
            .ctx()
            .data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| self.settings.scan_exclude.join("\n"));
        let r = ui.add(
            egui::TextEdit::multiline(&mut text)
                .desired_rows(3)
                .hint_text("node_modules\n*.iso\n~/VirtualBox VMs")
                .desired_width(360.0),
        );
        if r.changed() {
            self.settings.scan_exclude = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect();
            changed = true;
        }
        ui.ctx().data_mut(|d| d.insert_temp(id, text));
        ui.horizontal(|ui| {
            ui.label("Old files: unused for");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.old_files_months)
                        .range(1..=120)
                        .suffix(" months"),
                )
                .changed();
            ui.label("and at least");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.old_files_min_mb)
                        .range(0..=100_000)
                        .suffix(" MB"),
                )
                .changed();
        });
        ui.horizontal(|ui| {
            ui.label("Remind me to clean up every");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.cleanup_reminder_days)
                        .range(0..=365)
                        .suffix(" days"),
                )
                .on_hover_text("0 turns the reminder off")
                .changed();
        });
        ui.label(
            RichText::new("Open a report from the Map view's list button or the palette (Usage Report).")
                .color(t.text_muted)
                .size(crate::fonts::size(ui.ctx(), 11.5)),
        );
        changed
    }

    /// Pictures & video: gallery, saved thumbnails, slideshow, ffmpeg status.
    fn media_section(&mut self, ui: &mut egui::Ui) -> bool {
        let t = theme::current(ui.ctx());
        let mut changed = false;
        ui.add_space(10.0);
        heading(ui, "Pictures & video");
        if switch_grid(
            ui,
            &mut [(&mut self.settings.gallery, "Gallery: large thumbnails in Grid view")],
        ) {
            changed = true;
        }
        ui.horizontal(|ui| {
            ui.label("Saved thumbnails up to");
            let r = ui.add(
                egui::DragValue::new(&mut self.settings.thumb_cache_mb)
                    .range(0..=8192)
                    .speed(16)
                    .suffix(" MB"),
            );
            if r.changed() {
                self.thumbs.set_disk_limit(self.settings.thumb_cache_mb);
                changed = true;
            }
            // Measured at most every two seconds: the folder may hold thousands of files.
            let id = egui::Id::unique("thumb-disk-size");
            let now = ui.input(|i| i.time);
            let used = match ui.ctx().data(|d| d.get_temp::<(f64, u64)>(id)) {
                Some((at, bytes)) if now - at < 2.0 => bytes,
                _ => {
                    let bytes = self.thumbs.disk_size();
                    ui.ctx().data_mut(|d| d.insert_temp(id, (now, bytes)));
                    bytes
                }
            };
            ui.label(RichText::new(format!("({} used)", ferret_core::format::size(used))).color(t.text_muted));
            if Button::new("Clear")
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
            {
                match self.thumbs.clear_disk() {
                    Ok(()) => self.toasts.success("Saved thumbnails cleared"),
                    Err(e) => self.toasts.error(format!("Cannot clear thumbnails: {e}")),
                };
            }
        });
        ui.horizontal(|ui| {
            ui.label("Slideshow: each picture for");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.slideshow_secs)
                        .range(1..=60)
                        .suffix(" s"),
                )
                .changed();
        });
        let (msg, color) = if ferret_core::media::has_tool("ffmpeg") {
            (
                "ffmpeg found: video thumbnails, HEIC / AVIF and media details are on.",
                t.text_muted,
            )
        } else {
            (
                "Install ffmpeg for video thumbnails, HEIC / AVIF and media details.",
                t.warning,
            )
        };
        ui.label(RichText::new(msg).color(color).size(crate::fonts::size(ui.ctx(), 11.5)));
        changed
    }

    /// Search, rebind (click the key, then press the new one) and reset shortcuts.
    fn page_shortcuts(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        let ctx = ui.ctx().clone();
        let title = Label::new("Keyboard Shortcuts").strong().show(ui);
        spotlight(ui, &title, "Keyboard Shortcuts");
        ui.add_space(6.0);
        heading(ui, "Shortcut style");
        ui.horizontal_wrapped(|ui| {
            for (name, blurb, typing, back, keys) in crate::commands::keymap_presets() {
                let mine = &self.settings;
                let on = mine.typing == typing
                    && mine.backspace_back == back
                    && mine.keybindings.len() == keys.len()
                    && keys
                        .iter()
                        .all(|(id, k)| mine.keybindings.get(*id).is_some_and(|m| m == k));
                let button = Button::new(name)
                    .size(Size::Sm)
                    .variant(if on {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    })
                    .show(ui)
                    .on_hover_text(blurb);
                if button.clicked() {
                    self.settings.typing = typing;
                    self.settings.backspace_back = back;
                    self.settings.keybindings = keys.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect();
                    self.rebuild_keymaps();
                    self.save_settings();
                }
            }
            for (label, command) in [
                ("Export…", crate::commands::Command::ExportKeys),
                ("Import…", crate::commands::Command::ImportKeys),
            ] {
                if Button::new(label)
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    self.settings_open = false;
                    self.handle(&ctx, command);
                }
            }
        });
        ui.add_space(6.0);
        let search_id = egui::Id::unique("shortcut-search");
        let capture_id = egui::Id::unique("shortcut-capture");
        let mut query: String = ctx.data(|d| d.get_temp(search_id)).unwrap_or_default();
        let mut capturing: Option<String> = ctx.data(|d| d.get_temp(capture_id));
        ui.horizontal(|ui| {
            ui.add(
                crate::fonts::field(&mut query)
                    .hint_text("Search shortcuts")
                    .desired_width(220.0),
            );
            if Button::new("Reset all")
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
            {
                self.settings.keybindings.clear();
                self.rebuild_keymaps();
                self.save_settings();
            }
        });
        ui.label(
            RichText::new("Click a shortcut, then press the new keys. Esc cancels.")
                .color(t.text_muted)
                .size(crate::fonts::size(ui.ctx(), 11.5)),
        );
        ui.add_space(4.0);
        // The key pressed while capturing (Esc cancels), taken from the input by
        // `App::keyboard` before the dialog could react to it.
        let pressed: Option<(egui::Key, egui::Modifiers)> = capturing.as_ref().and_then(|_| {
            ctx.data_mut(|d| {
                let key = d.get_temp::<(egui::Key, egui::Modifiers)>(capture_id.with("key"));
                d.remove::<(egui::Key, egui::Modifiers)>(capture_id.with("key"));
                key
            })
        });
        let mut message: Option<String> = ctx.data(|d| d.get_temp(capture_id.with("msg")));
        if let (Some(id), Some((key, mods))) = (capturing.clone(), pressed) {
            if key == egui::Key::Escape {
                capturing = None;
            } else {
                match crate::commands::conflict(&id, mods, key, &self.settings.keybindings) {
                    Some(other) => {
                        message = Some(format!(
                            "{} is already used by \"{}\". Rebind that one first.",
                            crate::commands::format_shortcut(mods, key),
                            other.label
                        ));
                    }
                    None => {
                        self.settings
                            .keybindings
                            .insert(id, crate::commands::format_shortcut(mods, key));
                        self.rebuild_keymaps();
                        self.save_settings();
                        message = None;
                    }
                }
                capturing = None;
            }
        }
        if let Some(m) = &message {
            ui.label(
                RichText::new(m)
                    .color(t.warning)
                    .size(crate::fonts::size(ui.ctx(), 12.0)),
            );
        }
        let q = query.trim().to_ascii_lowercase();
        let overrides = self.settings.keybindings.clone();
        let mut reset: Option<&'static str> = None;
        let mut start: Option<&'static str> = None;
        egui::Grid::new("shortcuts")
            .num_columns(3)
            .striped(true)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                for b in crate::commands::bindings().iter().filter(|b| !b.alias) {
                    let (mods, key) = crate::commands::effective(b, &overrides);
                    let text = crate::commands::format_shortcut(mods, key);
                    if !q.is_empty()
                        && !b.label.to_ascii_lowercase().contains(&q)
                        && !text.to_ascii_lowercase().contains(&q)
                    {
                        continue;
                    }
                    ui.label(b.label);
                    let waiting = capturing.as_deref() == Some(b.id);
                    let label = if waiting { "Press keys…".to_owned() } else { text };
                    let changed = overrides.contains_key(b.id);
                    let r = ui.add(egui::Button::new(
                        RichText::new(label)
                            .font(crate::fonts::monospace(ui.ctx(), 12.0))
                            .color(if changed { t.accent } else { t.text }),
                    ));
                    if r.clicked() {
                        start = Some(b.id);
                    }
                    if changed
                        && IconButton::new("rotate-ccw", "Reset")
                            .size(IconButtonSize::Small)
                            .show(ui, &mut self.icons)
                            .clicked()
                    {
                        reset = Some(b.id);
                    } else if !changed {
                        ui.label("");
                    }
                    ui.end_row();
                }
            });
        if let Some(id) = start {
            capturing = Some(id.to_owned());
            message = None;
        }
        if let Some(id) = reset {
            self.settings.keybindings.remove(id);
            self.rebuild_keymaps();
            self.save_settings();
        }
        ctx.data_mut(|d| {
            d.insert_temp(search_id, query);
            match capturing {
                Some(c) => {
                    d.insert_temp(capture_id, c);
                }
                None => {
                    d.remove::<String>(capture_id);
                }
            }
            match message {
                Some(m) => {
                    d.insert_temp(capture_id.with("msg"), m);
                }
                None => {
                    d.remove::<String>(capture_id.with("msg"));
                }
            }
        });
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
                    "100 % (default)".to_owned()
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
            if ui.small_button("×").on_hover_text(format!("Remove .{ext}")).clicked() {
                remove = Some(ext.clone());
            }
        }
        let id = egui::Id::unique("ferret-icon-color-ext");
        let mut ext: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        ui.add(crate::fonts::field(&mut ext).hint_text("pdf").desired_width(56.0));
        let clean = ext.trim().trim_start_matches('.').to_lowercase();
        if ui
            .add_enabled(!clean.is_empty(), egui::Button::new("Add Color"))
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
