//! Themes, appearance, schedule, typography and file-icon settings (`page_appearance`).
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText, Sense, vec2};
use crisol::{Theme, ThemeId, theme};
use ferret_core::i18n::tr;
use ferret_core::settings::{TEXT_SIZES, UI_SCALES};
use ferret_core::trf;

use crate::app::App;
use crate::button::Button;
use crate::commands::Command;
use crate::preferences::heading;
use crate::themes;

use super::{icon_colors, percent_select, select_found, switch_grid, theme_card};

impl App {
    pub(super) fn page_appearance(&mut self, ui: &mut egui::Ui) {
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
        heading(ui, tr("Window"));
        self.see_through_section(ui);
        ui.add_space(8.0);
        heading(ui, tr("File icons"));
        if let Some(set) = self.icon_family(ui) {
            self.handle(&ctx, Command::UseIcons(set));
        }
        ui.add_space(4.0);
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
}
