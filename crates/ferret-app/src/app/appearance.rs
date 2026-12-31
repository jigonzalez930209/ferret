//! Settings persistence, live theme/style application, scaling and labels sync.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32};
use crisol::{ThemeId, style};
use ferret_core::format;
use ferret_core::i18n::tr;
use ferret_core::settings;
use ferret_core::trf;

use crate::commands::{self, Command};
use crate::themes;

use super::App;

impl App {
    pub fn save_settings(&mut self) {
        self.settings.theme = self.theme_setting();
        self.settings.follow_system = self.theme.follow_system();
        self.settings.reduced_motion = self.theme.reduced_motion();
        let Some(path) = self.config_dir.as_ref().map(|d| d.join("settings.toml")) else {
            return;
        };
        if let Err(e) = settings::save_to(&self.settings, &path) {
            self.toasts.error(trf!("Cannot save settings: {e}", e = e));
        }
    }

    fn theme_setting(&self) -> String {
        if self.settings.theme.starts_with("custom:") && self.theme.custom().is_some() {
            self.settings.theme.clone()
        } else {
            self.theme.theme_setting().to_owned()
        }
    }

    /// Installs density, text size, interface scale, accent and the custom theme from
    /// the settings.
    pub fn apply_appearance(&mut self, ctx: &egui::Context) {
        self.apply_language();
        let mut density = style::Density::from_setting(&self.settings.density);
        if self.settings.touch && density.factor() < style::Density::Comfortable.factor() {
            density = style::Density::Comfortable;
        }
        let base = match self.settings.corner_style.as_str() {
            "sharp" => style::WorkbenchStyle::sharp(),
            "pill" => style::WorkbenchStyle::rounded(),
            _ => style::WorkbenchStyle::default(),
        };
        let mut workbench = base.with_density(density);
        match self.settings.card_corners.as_str() {
            "sharp" => (workbench.container_radius, workbench.dialog_radius) = (0, 0),
            "rounded" => (workbench.container_radius, workbench.dialog_radius) = (8, 10),
            "pill" => (workbench.container_radius, workbench.dialog_radius) = (14, 16),
            _ => {}
        }
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::unique("ferret-flat-shadows"), self.settings.flat_shadows);
            d.insert_temp(egui::Id::unique("ferret-touch"), self.settings.touch);
        });
        workbench.text_scale = self.settings.text_scale();
        if self.settings.touch {
            workbench.text_scale = workbench.text_scale.max(1.25);
        }
        style::set(ctx, workbench);
        // Thin bars that widen under the pointer and fade when nothing scrolls.
        ctx.all_styles_mut(|s| {
            s.spacing.scroll = egui::style::ScrollStyle {
                bar_width: 8.0,
                floating_width: 3.0,
                floating_allocated_width: 0.0,
                dormant_handle_opacity: 0.0,
                dormant_background_opacity: 0.0,
                ..egui::style::ScrollStyle::floating()
            };
        });
        // The interface scale is the app's own setting: eframe's Ctrl+/- zoom would
        // change it behind the settings' back, so the app's commands handle those keys.
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        let mut zoom = self.settings.ui_zoom();
        if self.settings.touch {
            zoom = zoom.max(1.1);
        }
        if (ctx.zoom_factor() - zoom).abs() > f32::EPSILON {
            ctx.set_zoom_factor(zoom);
        }
        crate::views::set_icon_look(
            ctx,
            crate::views::IconLook {
                set: self.settings.icon_set,
                plain: self.settings.plain_icons,
                filled: self.settings.filled_icons,
                colors: self.settings.icon_colors.clone(),
            },
        );
        let fonts = (self.settings.ui_font.clone(), self.settings.mono_font.clone());
        if self.fonts_in_use != fonts {
            crate::fonts::install_named(ctx, &fonts.0, &fonts.1);
            self.fonts_in_use = fonts;
        }
        let desktop = self.desktop_accent.filter(|_| self.settings.system_accent);
        let desktop = desktop.map(ferret_core::theme_file::to_hex);
        let accent = desktop
            .as_deref()
            .or(self.settings.accent.as_deref())
            .and_then(ferret_core::theme_file::parse_hex)
            .map(|[r, g, b]| Color32::from_rgb(r, g, b));
        // Built-in themes pick this up inside crisol. Custom themes (Ferret Dark
        // included) replace those tokens wholesale, so the accent is painted onto
        // them here or the setting would only show on the nine built-ins.
        self.theme.set_accent(ctx, accent);
        let draft = self.theme_draft.as_ref().map(|d| themes::to_crisol(&d.as_theme()));
        let custom = self
            .settings
            .theme
            .strip_prefix("custom:")
            .and_then(|id| self.custom_themes.iter().find(|t| t.id == id))
            .map(themes::to_crisol);
        let installed = draft.or(custom).map(|theme| match accent {
            Some(color) => theme.with_accent(color),
            None => theme,
        });
        self.theme.set_custom(ctx, installed);
        // Menus and dialogs too: their shadows are drawn by egui.
        let flat = self.settings.flat_shadows;
        ctx.all_styles_mut(|s| {
            let usual = if s.visuals.dark_mode {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            let shadow = |usual| if flat { egui::Shadow::NONE } else { usual };
            s.visuals.window_shadow = shadow(usual.window_shadow);
            s.visuals.popup_shadow = shadow(usual.popup_shadow);
        });
        // Theme application rewrites text styles at fractional point sizes.
        crate::fonts::snap_text_styles(ctx);
    }

    /// The language of the settings, or of the system when they do not say. Tests, which
    /// have no tips, stay in English.
    pub(crate) fn apply_language(&self) {
        use ferret_core::i18n::{self, Language};
        if self.tips_on || !self.settings.language.is_empty() {
            i18n::set(Language::of_setting(&self.settings.language));
        }
    }

    /// Sets the interface scale (percent), applies and saves it.
    pub fn set_ui_scale(&mut self, ctx: &egui::Context, percent: u16) {
        if self.settings.ui_scale == percent {
            return;
        }
        self.settings.ui_scale = percent;
        self.apply_appearance(ctx);
        self.save_settings();
    }

    /// Sets the text size (percent), applies and saves it.
    pub fn set_text_size(&mut self, ctx: &egui::Context, percent: u16) {
        if self.settings.text_size == percent {
            return;
        }
        self.settings.text_size = percent;
        self.apply_appearance(ctx);
        self.save_settings();
    }

    /// Hides files in Ferret, or stops hiding them. Nothing changes on the disk.
    pub(super) fn set_hidden(&mut self, paths: Vec<PathBuf>, hide: bool) {
        if paths.is_empty() {
            return;
        }
        for path in &paths {
            if hide {
                self.settings.hidden_items.insert(path.clone());
            } else {
                self.settings.hidden_items.remove(path);
            }
        }
        ferret_core::hidden::sync(&self.settings.hidden_items);
        self.save_settings();
        self.reload_all();
        if hide {
            let title = trf!("Hidden: {what}", what = format::items(paths.len() as u64));
            let id = self.toasts.add(
                Toast::new(ToastKind::Info, title)
                    .description(tr("Only in Ferret. Ctrl+H shows the hidden files."))
                    .action(tr("Undo"))
                    .duration(8.0),
            );
            self.toast_actions.push((id, Command::SetHidden(paths, false)));
        }
    }

    /// Labels and hidden items go with what is renamed or moved.
    pub(crate) fn follow_move(&mut self, from: &Path, to: &Path) {
        self.drawer_moved(from, to);
        ferret_core::labels::follow_move(&mut self.settings.file_labels, from, to);
        ferret_core::hidden::follow_move(&mut self.settings.hidden_items, from, to);
        ferret_core::hidden::sync(&self.settings.hidden_items);
    }

    /// Gives every tab the current color labels; cheap unless the labels changed.
    pub(super) fn sync_labels(&mut self) {
        if *self.labels_arc != self.settings.file_labels {
            self.labels_arc = Arc::new(self.settings.file_labels.clone());
        }
        let others = self
            .other
            .iter_mut()
            .chain(&mut self.more)
            .flat_map(|s| s.tabs.iter_mut());
        for tab in self.tabs.iter_mut().chain(others) {
            let by = self.settings.group_for(tab.location.place().as_deref());
            if tab.group_by != by {
                tab.group_by = by;
                tab.refilter();
                tab.scroll_to_cursor = tab.cursor.is_some();
            }
            if !Arc::ptr_eq(&tab.labels, &self.labels_arc) {
                tab.labels = self.labels_arc.clone();
                if !tab.filter.is_empty() {
                    tab.refilter();
                }
            }
        }
    }

    /// Applies `settings.keybindings` to the live keymaps.
    pub fn rebuild_keymaps(&mut self) {
        self.global_keys = commands::global_keymap_with(&self.settings.keybindings);
        self.list_keys = commands::list_keymap_with(&self.settings.keybindings);
    }

    /// Re-reads the themes folder right away (the watcher would do it within a second).
    pub fn reload_custom_themes(&mut self) {
        let dir = self.themes_dir();
        let (themes, errors) = themes::load_all(dir.as_deref());
        self.custom_themes = themes;
        self.theme_errors = errors;
    }

    pub fn set_builtin_theme(&mut self, ctx: &egui::Context, id: ThemeId) {
        self.settings.theme = id.as_setting().to_owned();
        self.theme.set_custom(ctx, None);
        self.theme.set_requested(ctx, id);
        self.save_settings();
    }

    pub fn set_custom_theme(&mut self, ctx: &egui::Context, id: &str) {
        self.settings.theme = format!("custom:{id}");
        self.apply_appearance(ctx);
        self.save_settings();
    }

    pub fn is_dark(&self) -> bool {
        self.theme.is_dark()
    }
}

/// The offered interface scale `direction` steps away from `current` (which need not be
/// one of the offered ones), held at both ends.
pub fn step_scale(current: u16, direction: i8) -> u16 {
    let scales = ferret_core::settings::UI_SCALES;
    if direction > 0 {
        scales
            .iter()
            .copied()
            .find(|&s| s > current)
            .unwrap_or(scales[scales.len() - 1])
    } else {
        scales.iter().rev().copied().find(|&s| s < current).unwrap_or(scales[0])
    }
}
