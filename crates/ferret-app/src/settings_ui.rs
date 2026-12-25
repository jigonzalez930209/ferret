//! Settings dialog: appearance and themes, plugins, shortcuts, copy engine, general.
use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText, Sense, vec2};
use crisol::{Theme, ThemeId, theme};
use ferret_core::i18n::{later, tr};
use ferret_core::props::HashAlgo;
use ferret_core::settings::{ConflictPolicy, TEXT_SIZES, UI_SCALES, ViewMode};
use ferret_core::trf;

use crate::app::{App, SettingsPage};
use crate::preferences::{heading, spotlight};
use crate::themes;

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
        Dialog::new("ferret-settings", tr("Settings"), &mut open)
            .width(width)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    // The rail shrinks with the dialog so the switches still have a column.
                    let rail = (170.0 * scale).min((ui.available_width() - 200.0).max(112.0));
                    ui.vertical(|ui| {
                        ui.set_width(rail);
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
        Label::new(tr("Themes & Appearance")).strong().show(ui);
        ui.add_space(6.0);
        let mut follow = self.theme.follow_system();
        if switch_grid(ui, &mut [(&mut follow, tr("Follow the system light / dark mode"))]) {
            self.theme.set_follow_system(&ctx, follow);
            self.save_settings();
        }
        let mut reduced = self.theme.reduced_motion();
        if switch_grid(ui, &mut [(&mut reduced, tr("Reduce motion"))]) {
            self.theme.set_reduced_motion(&ctx, reduced);
            self.save_settings();
        }
        let mut touch = self.settings.touch;
        if switch_grid(ui, &mut [(&mut touch, tr("Large text and touch"))]) {
            self.settings.touch = touch;
            self.apply_appearance(&ctx);
            self.save_settings();
        }
        self.day_section(ui);
        ui.add_space(8.0);
        heading(ui, tr("Built-in themes"));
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
        heading(ui, tr("Accent and density"));
        ui.horizontal_wrapped(|ui| {
            let accents: [(Option<&str>, &str); 6] = [
                (None, tr("Theme")),
                (Some("#58a6ff"), tr("Blue")),
                (Some("#8250df"), tr("Purple")),
                (Some("#1a7f37"), tr("Green")),
                (Some("#e06c2b"), tr("Orange")),
                (Some("#cf222e"), tr("Red")),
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
                ("compact".to_owned(), tr("Compact").to_owned()),
                ("default".to_owned(), tr("Cozy").to_owned()),
                ("comfortable".to_owned(), tr("Spacious").to_owned()),
            ];
            let mut density = self.settings.density.clone();
            let labels: Vec<(usize, String)> = options.iter().enumerate().map(|(i, (_, l))| (i, l.clone())).collect();
            let mut index = options.iter().position(|(k, _)| *k == density).unwrap_or(1);
            if Select::new(tr("Density"), &mut index, &labels).width(140.0).show(ui) {
                density = options.get(index).map(|o| o.0.clone()).unwrap_or_default();
                self.settings.density = density;
                self.apply_appearance(&ctx);
                self.save_settings();
            }
        });
        ui.add_space(8.0);
        heading(ui, tr("Size"));
        ui.horizontal_wrapped(|ui| {
            if let Some(percent) = percent_select(ui, tr("Text size"), &TEXT_SIZES, self.settings.text_size) {
                self.set_text_size(&ctx, percent);
            }
            ui.add_space(16.0);
            if let Some(percent) = percent_select(ui, tr("Interface scale"), &UI_SCALES, self.settings.ui_scale) {
                self.set_ui_scale(&ctx, percent);
            }
        });
        ui.label(
            RichText::new(tr(
                "Text size changes only the letters; interface scale enlarges everything (Ctrl++ / Ctrl+- / Ctrl+0).",
            ))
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
            heading(ui, tr("Custom themes"));
            if let Some(dir) = self.themes_dir()
                && Button::new(tr("Open themes folder"))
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
            RichText::new(tr(
                "Drop a .toml theme in the themes folder; it is loaded without restarting.",
            ))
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
                    tr("Custom · Dark")
                } else {
                    tr("Custom · Light")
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
                    if ui.checkbox(&mut first, tr("Show First")).changed() {
                        if first {
                            self.settings.favorite_themes.insert(theme.id.clone());
                        } else {
                            self.settings.favorite_themes.remove(&theme.id);
                        }
                        self.save_settings();
                    }
                    if ui.button(tr("Duplicate and Edit")).clicked() {
                        action = Some((theme.clone(), None));
                    }
                    if ui
                        .add_enabled(file.is_some(), egui::Button::new(tr("Edit or Rename")))
                        .clicked()
                    {
                        action = Some((theme.clone(), Some(theme.id.clone())));
                    }
                    if ui
                        .add_enabled(file.is_some(), egui::Button::new(tr("Move to Trash")))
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
                None => trf!("{name} copy", name = theme.file.name),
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
        heading(ui, tr("Shape and depth"));
        ui.horizontal_wrapped(|ui| {
            let corners = [
                ("sharp".to_owned(), tr("Sharp").to_owned()),
                ("rounded".to_owned(), tr("Rounded").to_owned()),
                ("pill".to_owned(), tr("Pill").to_owned()),
            ];
            let labels: Vec<(usize, String)> = corners.iter().enumerate().map(|(i, (_, l))| (i, l.clone())).collect();
            let mut index = corners
                .iter()
                .position(|(k, _)| *k == self.settings.corner_style)
                .unwrap_or(1);
            if select_found(ui, tr("Corners"), &mut index, &labels) {
                self.settings.corner_style = corners.get(index).map(|c| c.0.clone()).unwrap_or_default();
                self.apply_appearance(&ctx);
                self.save_settings();
            }
            let cards = [
                (String::new(), tr("Cards: the same").to_owned()),
                ("sharp".to_owned(), tr("Cards: sharp").to_owned()),
                ("rounded".to_owned(), tr("Cards: rounded").to_owned()),
                ("pill".to_owned(), tr("Cards: very round").to_owned()),
            ];
            let labels: Vec<(usize, String)> = cards.iter().enumerate().map(|(i, (_, l))| (i, l.clone())).collect();
            let mut index = cards
                .iter()
                .position(|(k, _)| *k == self.settings.card_corners)
                .unwrap_or(0);
            if select_found(ui, tr("Card corners"), &mut index, &labels) {
                self.settings.card_corners = cards.get(index).map(|c| c.0.clone()).unwrap_or_default();
                self.apply_appearance(&ctx);
                self.save_settings();
            }
        });
        if switch_grid(ui, &mut [(&mut self.settings.flat_shadows, tr("Flat (no shadows)"))]) {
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
                (&mut self.settings.theme_schedule, tr("Light by day, dark by night")),
                (&mut self.settings.system_accent, tr("Accent color of the desktop")),
            ],
        );
        if self.settings.theme_schedule {
            ui.horizontal(|ui| {
                for (label, value) in [
                    (tr("Light from"), &mut self.settings.light_from),
                    (tr("Dark from"), &mut self.settings.dark_from),
                ] {
                    ui.label(label);
                    let r = ui.add(crate::fonts::field(value).desired_width(56.0));
                    changed |= r.changed();
                    if ferret_core::desktop::parse_clock(value).is_none() {
                        ui.label(RichText::new(tr("like 07:30")).color(theme::current(ui.ctx()).danger));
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
        heading(ui, tr("Text size by area"));
        ui.horizontal_wrapped(|ui| {
            for (label, value) in [
                (tr("Sidebar"), &mut self.settings.sidebar_text),
                (tr("Files"), &mut self.settings.list_text),
                (tr("Previewer"), &mut self.settings.preview_text),
            ] {
                ui.label(label);
                changed |= ui
                    .add(egui::DragValue::new(value).range(75..=150).suffix(" %"))
                    .changed();
            }
        });
        ui.add_space(8.0);
        heading(ui, tr("Fonts"));
        for (label, mono) in [(tr("Interface font"), false), (tr("Fixed-width font"), true)] {
            let value = if mono {
                &mut self.settings.mono_font
            } else {
                &mut self.settings.ui_font
            };
            ui.horizontal(|ui| {
                ui.add_sized([120.0, 24.0], egui::Label::new(label));
                let shown = if value.is_empty() {
                    tr("The system's").to_owned()
                } else {
                    value.clone()
                };
                let button = ui.button(shown);
                button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                egui::Popup::menu(&button).show(|ui| {
                    ui.set_min_width(240.0);
                    if ui.selectable_label(value.is_empty(), tr("The system's")).clicked() {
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
        heading(ui, tr("File icons"));
        let filled = self.settings.filled_icons;
        changed |= switch_grid(
            ui,
            &mut [
                (&mut self.settings.plain_icons, tr("Plain icons in one color")),
                (&mut self.settings.filled_icons, tr("Filled icons")),
            ],
        );
        // The color icons are always filled: asking for it means the plain ones.
        self.settings.plain_icons |= self.settings.filled_icons && !filled;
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
            Label::new(tr("Plugins")).strong().show(ui);
            let installed_label = trf!("Installed ({n})", n = self.plugins.len());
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
            if Button::new(tr("Marketplace"))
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
                    && Button::new(tr("Open folder"))
                        .size(Size::Sm)
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = open::that_detached(&dir);
                }
                if Button::new(tr("Rescan"))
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
                    RichText::new(tr(
                        "Plugins are external programs described by plugin.toml. They run only when enabled, \
                         one request at a time, with a timeout.",
                    ))
                    .size(crate::fonts::size(ui.ctx(), 11.5))
                    .color(t.text_muted),
                );
                let available = ferret_plugins::sandbox::available();
                let mut sandbox = self.settings.plugin_sandbox;
                let label = if available {
                    tr("Run plugins in a sandbox (read-only files, no internet unless allowed)")
                } else {
                    tr("Run plugins in a sandbox (needs bubblewrap, not found)")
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
                        RichText::new(tr(
                            "No plugins found. Open the Marketplace tab to install official plugins.",
                        ))
                        .color(t.text_muted),
                    );
                }
                self.ui_viewer_settings(ui);
                let plugins = self.plugins.clone();
                let mut changed = false;
                let mut uninstall_target: Option<(String, String)> = None;
                let mut grant_change: Option<(String, Vec<ferret_plugins::Permission>)> = None;
                let mut help_of: Option<String> = None;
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
                                let right_reserve = 64.0 + if removable { 30.0 } else { 0.0 };
                                let title = format!("{}  {}", m.name, m.version);
                                paint_truncated_title(ui, &title, ui.available_width() - right_reserve, t.text);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let (eye_icon, eye_tip) = if on {
                                        ("eye", tr("Disable plugin"))
                                    } else {
                                        ("eye-off", tr("Enable plugin"))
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
                                    if IconButton::new("circle-question-mark", tr("Help of this plugin"))
                                        .show(ui, &mut self.icons)
                                        .clicked()
                                    {
                                        help_of = Some(m.id.clone());
                                    }
                                    if removable {
                                        let trash = with_place(ui, card_hovered, |ui| {
                                            IconButton::new("trash-2", tr("Uninstall")).show(ui, &mut self.icons)
                                        });
                                        if trash.inner.clicked() {
                                            uninstall_target = Some((m.id.clone(), m.name.clone()));
                                        }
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
                                            tr("Allowed to:")
                                        } else {
                                            tr("Will ask to:")
                                        })
                                        .size(crate::fonts::size(ui.ctx(), 11.5))
                                        .color(t.text_muted),
                                    );
                                    for perm in &asked {
                                        let name = crate::plugin_v2::permission_name(*perm);
                                        let mut on = decided.as_ref().is_some_and(|d| d.iter().any(|g| g == name));
                                        if ui.checkbox(&mut on, crate::plugin_v2::permission_text(*perm)).changed() {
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
                                let mut s = trf!("menu: {title}", title = a.title);
                                if a.toolbar {
                                    s.push_str(tr(" (toolbar)"));
                                }
                                if a.batch {
                                    s.push_str(tr(" (batch)"));
                                }
                                points.push(s);
                            }
                            for w in &m.widgets {
                                points.push(trf!("widget: {title}", title = w.title));
                            }
                            for pv in &m.previewers {
                                let mut kinds = summarize_extensions(&pv.extensions);
                                if pv.directories {
                                    let sep = if kinds.is_empty() { "" } else { ", " };
                                    kinds = format!("folders{sep}{kinds}");
                                }
                                points.push(trf!("previews: {kinds}", kinds = kinds));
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
                if let Some(id) = help_of {
                    self.settings_open = false;
                    self.guide_open = Some(crate::help::Guide::of_plugin(self, &id));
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
                            .hint_text(tr("Search plugins or extensions (pdf, svg, rs)…")),
                    );
                    let search_clicked = IconButton::new("search", tr("Search"))
                        .show(ui, &mut self.icons)
                        .clicked();
                    let enter_pressed = search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (search_clicked || enter_pressed)
                        && self.plugin_catalog.entries.is_empty()
                        && !self.plugin_catalog.loading
                        && !self.suppress_window_spawn
                    {
                        self.refresh_plugin_catalog();
                    }
                    if !self.plugin_catalog.query.is_empty()
                        && IconButton::new("x", tr("Clear search"))
                            .show(ui, &mut self.icons)
                            .clicked()
                    {
                        self.plugin_catalog.query.clear();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let refresh_tip = if self.plugin_catalog.loading {
                            tr("Refreshing catalog…")
                        } else {
                            tr("Refresh catalog")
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
                        (MarketplaceFilter::All, tr("All")),
                        (MarketplaceFilter::Available, tr("Available")),
                        (MarketplaceFilter::Installed, tr("Installed")),
                        (MarketplaceFilter::Updates, tr("Updates")),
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
                        ui.label(RichText::new(tr("Fetching official plugin catalog…")).color(t.text_muted));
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
                    && Button::new(&trf!("Update All ({updates})", updates = updates))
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
                        tr("Click \"Refresh\" to load official plugins from ferret-official-plugin.")
                    } else {
                        tr("No plugins match your search or filter.")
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
                            // The buttons have their place also when they are not seen: the card
                            // does not grow and nothing moves under the pointer.
                            let icons_w = if removable { 60.0 } else { 30.0 };
                            let right_reserve = badge_w + icons_w + 8.0;
                            let title = format!("{}  {}", entry.name, entry.version);
                            paint_truncated_title(ui, &title, ui.available_width() - right_reserve, t.text);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let up_to_date = installed_version.as_deref() == Some(entry.version.as_str());
                                let (icon, tip) = if up_to_date {
                                    ("refresh-cw", tr("Reinstall plugin"))
                                } else if installed_version.is_some() {
                                    ("download", tr("Update plugin"))
                                } else {
                                    ("download", tr("Install plugin"))
                                };
                                // What there is to install is always offered.
                                let seen = !is_installing && (card_hovered || !up_to_date);
                                let main =
                                    with_place(ui, seen, |ui| IconButton::new(icon, tip).show(ui, &mut self.icons));
                                if is_installing {
                                    ui.put(main.response.rect.shrink(5.0), egui::Spinner::new());
                                }
                                if main.inner.clicked() && installing_id.is_none() {
                                    self.install_official_plugin(entry.clone());
                                }
                                if removable {
                                    let trash = with_place(ui, card_hovered && !is_installing, |ui| {
                                        IconButton::new("trash-2", tr("Uninstall plugin")).show(ui, &mut self.icons)
                                    });
                                    if trash.inner.clicked() {
                                        uninstall_target = Some((entry.id.clone(), entry.name.clone()));
                                    }
                                }
                                if let Some(ver) = &installed_version {
                                    let badge = if ver == &entry.version {
                                        trf!("Installed {ver}", ver = ver)
                                    } else {
                                        trf!("Update {ver} -> {version}", ver = ver, version = entry.version)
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
                                RichText::new(trf!(
                                    "previews: {summarize_extensions}",
                                    summarize_extensions = summarize_extensions(&entry.extensions)
                                ))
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
        Label::new(tr("Copy Engine")).strong().show(ui);
        ui.add_space(6.0);
        let mut changed = switch_grid(
            ui,
            &mut [(
                &mut self.settings.copy.verify,
                tr("Verify every file with a checksum after copying"),
            )],
        );
        let algos = [
            (HashAlgo::Blake3, tr("BLAKE3 (fast)").to_owned()),
            (HashAlgo::Sha256, "SHA-256".to_owned()),
        ];
        changed |= Select::new(tr("Checksum"), &mut self.settings.copy.hash, &algos)
            .width(200.0)
            .show(ui);
        let policies = [
            (ConflictPolicy::Ask, tr("Ask").to_owned()),
            (ConflictPolicy::Overwrite, tr("Overwrite").to_owned()),
            (ConflictPolicy::OverwriteIfNewer, tr("Overwrite if newer").to_owned()),
            (ConflictPolicy::Skip, tr("Skip").to_owned()),
            (ConflictPolicy::Rename, tr("Keep both (rename)").to_owned()),
        ];
        changed |= Select::new(tr("When a file exists"), &mut self.settings.copy.conflict, &policies)
            .width(200.0)
            .show(ui);
        let buffers = [
            (256u32, "256 KiB".to_owned()),
            (1024, "1 MiB".to_owned()),
            (4096, "4 MiB".to_owned()),
            (16384, "16 MiB".to_owned()),
        ];
        changed |= Select::new(tr("Buffer"), &mut self.settings.copy.buffer_kib, &buffers)
            .width(200.0)
            .show(ui);
        let mut closes = vec![
            (0u32, tr("Never").to_owned()),
            (2, tr("After 2 s").to_owned()),
            (4, tr("After 4 s").to_owned()),
            (8, tr("After 8 s").to_owned()),
            (15, tr("After 15 s").to_owned()),
        ];
        let current = self.settings.copy.auto_close_secs;
        if !closes.iter().any(|(secs, _)| *secs == current) {
            closes.push((current, trf!("After {current} s", current = current)));
        }
        changed |= Select::new(tr("Close when done"), &mut self.settings.copy.auto_close_secs, &closes)
            .width(200.0)
            .show(ui);
        let mut limits = vec![
            (0u32, tr("No limit").to_owned()),
            (1, tr("1 MB/s").to_owned()),
            (5, tr("5 MB/s").to_owned()),
            (10, tr("10 MB/s").to_owned()),
            (25, tr("25 MB/s").to_owned()),
            (50, tr("50 MB/s").to_owned()),
            (100, tr("100 MB/s").to_owned()),
        ];
        let current = self.settings.copy.limit_mb;
        if !limits.iter().any(|(mb, _)| *mb == current) {
            limits.push((current, format!("{current} MB/s")));
        }
        changed |= Select::new(tr("Speed limit"), &mut self.settings.copy.limit_mb, &limits)
            .width(200.0)
            .show(ui);
        let retries = [
            (0u32, tr("Don't retry").to_owned()),
            (1, tr("Once").to_owned()),
            (3, tr("3 times").to_owned()),
            (5, tr("5 times").to_owned()),
        ];
        changed |= Select::new(tr("Retry on errors"), &mut self.settings.copy.retries, &retries)
            .width(200.0)
            .show(ui);
        changed |= ui
            .checkbox(
                &mut self.settings.copy.resume,
                tr("Continue interrupted copies where they stopped"),
            )
            .on_hover_text(tr(
                "A file that failed keeps its partial copy; copying it again continues it",
            ))
            .changed();
        ui.add_space(8.0);
        ui.label(RichText::new(tr("Devices & servers")).strong());
        changed |= ui
            .checkbox(
                &mut self.settings.notify_devices,
                tr("Tell me when a drive is plugged in"),
            )
            .changed();
        changed |= ui
            .checkbox(
                &mut self.settings.discover_servers,
                tr("Show servers on this network in My PC"),
            )
            .on_hover_text(tr(
                "Looks for computers and servers that announce themselves (WS-Discovery, and mDNS on Linux)",
            ))
            .changed();
        ui.horizontal(|ui| {
            ui.label(tr("Give up connecting after"));
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.remote_timeout_secs)
                        .range(5..=120)
                        .suffix(" s"),
                )
                .changed();
        });
        ui.label(
            RichText::new(tr(
                "Files are written to a temporary .ferret-part file and renamed when complete. \
                 Failed files are logged and the rest of the batch continues. A window that \
                 finished without errors closes by itself; pointing at it keeps it open.",
            ))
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
        heading(ui, tr("Status bar"));
        let sb = &mut self.settings.status_bar;
        changed |= switch_grid(
            ui,
            &mut [
                (&mut sb.item_count, tr("Item count")),
                (&mut sb.selection, tr("Selection size")),
                (&mut sb.free_space, tr("Free space")),
                (&mut sb.clipboard, tr("Clipboard")),
                (&mut sb.transfers, tr("Transfer progress")),
                (&mut sb.hints, tr("Shortcut hints")),
            ],
        );
        ui.add_space(6.0);
        heading(ui, tr("Sidebar sections"));
        let sec = &mut self.settings.sidebar_sections;
        changed |= switch_grid(
            ui,
            &mut [
                (&mut sec.starred, tr("Starred")),
                (&mut sec.devices, tr("Devices")),
                (&mut sec.frequent, tr("Frequent folders")),
            ],
        );
        if Button::new(tr("Reset layout"))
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
        heading(ui, tr("Behavior preset"));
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
                ui.label(tr("Nothing would change: your settings already match."));
            }
            for line in &lines {
                ui.label(RichText::new(format!("• {line}")).font(crate::fonts::monospace(ui.ctx(), 12.0)));
            }
            ui.horizontal(|ui| {
                if Button::new(tr("Apply")).size(Size::Sm).show(ui).clicked() {
                    preset.apply(&mut self.settings);
                    self.apply_appearance(&ctx);
                    self.save_settings();
                    self.toasts.success(trf!("Applied \"{what}\"", what = preset.label()));
                    ctx.data_mut(|d| d.remove::<usize>(id));
                }
                if Button::new(tr("Cancel"))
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

    /// The language, by its own name: whoever cannot read the interface finds it.
    pub(crate) fn language_section(&mut self, ui: &mut egui::Ui) {
        use ferret_core::i18n::Language;
        let mut options = vec![(String::new(), tr("The system's").to_owned())];
        options.extend(Language::ALL.map(|l| (l.code().to_owned(), l.name().to_owned())));
        let mut at = options
            .iter()
            .position(|(c, _)| *c == self.settings.language)
            .unwrap_or(0);
        let names: Vec<(usize, String)> = options.iter().map(|(_, n)| n.clone()).enumerate().collect();
        let label = if tr("Language") == "Language" {
            tr("Language")
        } else {
            tr("Language (language)")
        };
        let shown = ui.scope(|ui| Select::new(label, &mut at, &names).width(260.0).show(ui));
        crate::preferences::spotlight(ui, &shown.response, tr("Language"));
        if shown.inner
            && let Some((code, _)) = options.get(at)
        {
            self.settings.language.clone_from(code);
            self.apply_language();
            self.save_settings();
        }
        ui.add_space(8.0);
    }

    fn page_general(&mut self, ui: &mut egui::Ui) {
        Label::new(tr("General")).strong().show(ui);
        ui.add_space(6.0);
        self.language_section(ui);
        self.presets_section(ui);
        let all = self.settings.advanced_settings;
        let mut changed = false;
        if all {
            changed |= self.layout_section(ui);
            self.layouts_section(ui);
        }
        let mut hidden = self.settings.show_hidden;
        if switch_grid(ui, &mut [(&mut hidden, tr("Show hidden files"))]) {
            self.handle(&ui.ctx().clone(), crate::commands::Command::ToggleHidden);
        }
        if !self.settings.hidden_items.is_empty() {
            ui.horizontal(|ui| {
                ui.label(trf!(
                    "Hidden by you in Ferret: {what}",
                    what = ferret_core::format::items(self.settings.hidden_items.len() as u64)
                ));
                if Button::new(tr("Stop Hiding Them"))
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    let all = self.settings.hidden_items.iter().cloned().collect();
                    self.handle(&ui.ctx().clone(), crate::commands::Command::SetHidden(all, false));
                }
            });
        }
        changed |= switch_grid(ui, &mut [(&mut self.settings.show_preview, tr("Show the previewer"))]);
        if all {
            changed |= switch_grid(
                ui,
                &mut [
                    (&mut self.settings.list_zebra, tr("Alternate row shading in List view")),
                    (&mut self.settings.list_dividers, tr("Row dividers in List view")),
                ],
            );
        }
        let views = [
            (ViewMode::List, tr("List").to_owned()),
            (ViewMode::Grid, tr("Grid").to_owned()),
            (ViewMode::Columns, tr("Columns").to_owned()),
        ];
        let view = ui.scope(|ui| {
            Select::new(tr("Default view"), &mut self.settings.view, &views)
                .width(200.0)
                .show(ui)
        });
        spotlight(ui, &view.response, tr("Default view"));
        changed |= view.inner;
        ui.horizontal(|ui| {
            ui.label(trf!(
                "{n} folders remember their own view.",
                n = self.settings.folder_views.len()
            ));
            if Button::new(tr("Forget"))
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
        heading(ui, tr("Updates"));
        changed |= switch_grid(
            ui,
            &mut [
                (&mut self.settings.updates.enabled, tr("Enable update checks")),
                (
                    &mut self.settings.updates.auto,
                    tr("Download updates automatically in the background"),
                ),
            ],
        );
        if let Ok(exe) = crate::updater::current_exe_path()
            && crate::updater::safety::backup_of(&exe).is_file()
            && ui
                .button(tr("Go Back to the Previous Version"))
                .on_hover_text(tr(
                    "Puts back the version this one replaced; it opens on the next start",
                ))
                .clicked()
        {
            let result = crate::updater::safety::rollback(&exe);
            self.toast_result(result.map(|()| tr("The previous version opens the next time you start Ferret.").into()));
        }
        if Button::new(tr("Check for Updates"))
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
        heading(ui, tr("Disk usage"));
        changed |= switch_grid(
            ui,
            &mut [(
                &mut self.settings.scan_one_filesystem,
                tr("Reports stay on one drive (skip other mounted drives)"),
            )],
        );
        ui.label(tr("Leave out of reports, one per line (name, *.pattern or /path):"));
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
            ui.label(tr("Old files: unused for"));
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.old_files_months)
                        .range(1..=120)
                        .suffix(tr(" months")),
                )
                .changed();
            ui.label(tr("and at least"));
            changed |= ui
                .add(
                    egui::DragValue::new(&mut self.settings.old_files_min_mb)
                        .range(0..=100_000)
                        .suffix(" MB"),
                )
                .changed();
        });
        changed |= switch_grid(
            ui,
            &mut [(
                &mut self.settings.cleanup_tools,
                tr("Clean Up in the File menu: duplicates, caches and empty folders"),
            )],
        );
        ui.add_enabled_ui(self.settings.cleanup_tools, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr("Remind me to clean up every"));
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut self.settings.cleanup_reminder_days)
                            .range(0..=365)
                            .suffix(tr(" days")),
                    )
                    .on_hover_text(tr("0 turns the reminder off"))
                    .changed();
            })
        });
        ui.label(
            RichText::new(tr(
                "Open a report from the Map view's list button or the palette (Usage Report).",
            ))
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
        heading(ui, tr("Pictures & video"));
        if switch_grid(
            ui,
            &mut [(&mut self.settings.gallery, tr("Gallery: large thumbnails in Grid view"))],
        ) {
            changed = true;
        }
        ui.horizontal(|ui| {
            ui.label(tr("Saved thumbnails up to"));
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
            ui.label(RichText::new(trf!("({size} used)", size = ferret_core::format::size(used))).color(t.text_muted));
            if Button::new(tr("Clear"))
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
            {
                match self.thumbs.clear_disk() {
                    Ok(()) => self.toasts.success(tr("Saved thumbnails cleared")),
                    Err(e) => self.toasts.error(trf!("Cannot clear thumbnails: {e}", e = e)),
                };
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr("Slideshow: each picture for"));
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
                tr("ffmpeg found: video thumbnails, HEIC / AVIF and media details are on."),
                t.text_muted,
            )
        } else {
            (
                tr("Install ffmpeg for video thumbnails, HEIC / AVIF and media details."),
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
        let title = Label::new(tr("Keyboard Shortcuts")).strong().show(ui);
        spotlight(ui, &title, tr("Keyboard Shortcuts"));
        ui.add_space(6.0);
        heading(ui, tr("Shortcut style"));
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
                (tr("Export…"), crate::commands::Command::ExportKeys),
                (tr("Import…"), crate::commands::Command::ImportKeys),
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
                    .hint_text(tr("Search shortcuts"))
                    .desired_width(220.0),
            );
            if Button::new(tr("Reset all"))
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
            RichText::new(tr("Click a shortcut, then press the new keys. Esc cancels."))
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
                        message = Some(trf!(
                            "{format_shortcut} is already used by \"{what}\". Rebind that one first.",
                            format_shortcut = crate::commands::format_shortcut(mods, key),
                            what = other.label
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
                    let label = if waiting { tr("Press keys…").to_owned() } else { text };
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
                        && IconButton::new("rotate-ccw", tr("Reset"))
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
