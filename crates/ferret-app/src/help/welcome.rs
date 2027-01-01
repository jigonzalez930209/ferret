//! First-run welcome tour (`ui_welcome`).
use crisol::components::prelude::*;
use crisol::egui::{self, Rect, Sense, Stroke, pos2, vec2};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::presets::Preset;
use ferret_core::settings::ViewMode;
use ferret_core::trf;

use crate::app::App;
use crate::button::Button;
use crate::diagrams::{self, hue};
use crate::sheet::{self, Sheet, choices, footer, note, scale, tile};

use super::{card, two_lines};

impl App {
    pub(super) fn ui_welcome(&mut self, ctx: &egui::Context) {
        let Some(step) = self.welcome_step else { return };
        let t = theme::current(ctx);
        let mut open = true;
        let mut next = Some(step);
        let steps = [
            ("palette", tr("Welcome to Ferret"), tr("Colors")),
            ("mouse-pointer-click", tr("What are you used to?"), tr("Habits")),
            ("star", tr("Size and places"), tr("Size")),
            ("keyboard", tr("Good to know"), tr("Keys")),
        ];
        let last = step + 1 == steps.len();
        let title = steps.get(step).map(|s| s.1).unwrap_or_default();
        let progress = trf!("Step {x} of {n}", x = step + 1, n = steps.len());
        let frame = Sheet::new(
            "ferret-welcome",
            if step == 0 {
                "logo"
            } else {
                steps.get(step).map_or("star", |s| s.0)
            },
            title,
        )
        .subtitle(&progress)
        .color(hue(&t, step))
        .width(720.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            if let Some(chosen) = app.welcome_route(ui, step, &steps.map(|s| (s.0, s.2))) {
                next = Some(chosen);
            }
            ui.add_space(6.0);
            let most = sheet::room(ui.ctx(), 420.0) - 80.0;
            egui::ScrollArea::vertical()
                .id_salt(("ferret-welcome-step", step))
                .max_height(most.max(100.0))
                .auto_shrink([false, true])
                .show(ui, |ui| match step {
                    0 => app.welcome_look(ui),
                    1 => app.welcome_habits(ui),
                    2 => app.welcome_size(ui),
                    _ => app.welcome_keys(ui),
                });
            footer(ui, |ui| {
                if !last && Button::new(tr("Skip")).variant(ButtonVariant::Ghost).show(ui).clicked() {
                    next = None;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let name = if last { tr("Start") } else { tr("Next") };
                    if Button::new(name).show(ui).clicked() {
                        next = (!last).then_some(step + 1);
                    }
                    let back = Button::new(tr("Back")).variant(ButtonVariant::Secondary);
                    if step > 0 && back.show(ui).clicked() {
                        next = Some(step - 1);
                    }
                });
            });
        });
        if !open {
            next = None;
        }
        if next.is_none() {
            self.settings.welcomed = true;
            self.save_settings();
        }
        self.welcome_step = next;
    }

    /// The steps as stops of a line: the ones behind are filled. Returns the one clicked.
    fn welcome_route(&mut self, ui: &mut egui::Ui, now: usize, steps: &[(&str, &str)]) -> Option<usize> {
        let t = theme::current(ui.ctx());
        let s = scale(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0 * s), Sense::hover());
        let step = rect.width() / steps.len().max(1) as f32;
        let y = rect.top() + 14.0 * s;
        let mut clicked = None;
        for (n, (icon, name)) in steps.iter().enumerate() {
            let color = hue(&t, n);
            let center = pos2(rect.left() + step * (n as f32 + 0.5), y);
            if n + 1 < steps.len() {
                let line = if n < now { color } else { t.border };
                ui.painter()
                    .hline(center.x..=center.x + step, y, Stroke::new(3.0, line));
            }
            let radius = 13.0 * s;
            let (fill, ink) = if n <= now {
                (color, t.surface)
            } else {
                (t.surface, t.text_muted)
            };
            ui.painter().circle_filled(center, radius, fill);
            let edge = if n <= now { color } else { t.border };
            ui.painter().circle_stroke(center, radius, Stroke::new(2.0, edge));
            let icon = if n < now { "check" } else { icon };
            self.icons.paint(ui, icon, center, 14.0 * s, ink);
            let font = crate::fonts::proportional(ui.ctx(), 11.5);
            let ink = if n == now { t.text } else { t.text_muted };
            let under = center + vec2(0.0, radius + 5.0);
            ui.painter().text(under, egui::Align2::CENTER_TOP, name, font, ink);
            let area = Rect::from_center_size(pos2(center.x, rect.center().y), vec2(step * 0.6, rect.height()));
            let r = ui.interact(area, ui.scope_id().with(("welcome-stop", n)), Sense::click());
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, n == now, *name));
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                clicked = Some(n);
            }
        }
        clicked
    }

    fn welcome_look(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        note(
            ui,
            tr("Choose how it looks. Everything can be changed later in Settings."),
        );
        ui.add_space(4.0);
        let custom = self.settings.theme.starts_with("custom:");
        let now = if self.theme.follow_system() {
            Some(None)
        } else {
            (!custom).then(|| Some(self.theme.requested()))
        };
        let options = [
            (None, tr("Like the system")),
            (Some(crisol::ThemeId::GithubLight), tr("Light")),
            (Some(crisol::ThemeId::GithubDark), tr("Dark")),
        ];
        match choices(ui, now, &options) {
            Some(None) => {
                self.theme.set_follow_system(&ctx, true);
                self.save_settings();
            }
            Some(Some(id)) => {
                self.theme.set_follow_system(&ctx, false);
                self.set_builtin_theme(&ctx, id);
            }
            None => {}
        }
        ui.add_space(6.0);
        let themes = self.custom_themes.clone();
        ui.horizontal_wrapped(|ui| {
            for theme in &themes {
                let active = self.settings.theme.strip_prefix("custom:") == Some(theme.id.as_str());
                let tokens = crate::themes::to_crisol(theme);
                let mode = if theme.file.dark { tr("Dark") } else { tr("Light") };
                if crate::settings_ui::theme_card(ui, &tokens, &theme.file.name, mode, active).clicked() {
                    self.theme.set_follow_system(&ctx, false);
                    self.set_custom_theme(&ctx, &theme.id);
                }
            }
        });
    }

    /// Text, row height with a sample, and the folders to keep at hand.
    fn welcome_size(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Text"));
            let sizes = [(100, tr("Normal")), (125, tr("Large")), (150, tr("Very large"))];
            if let Some(percent) = choices(ui, Some(self.settings.text_size), &sizes) {
                self.set_text_size(&ctx, percent);
            }
            ui.add_space(14.0);
            ui.label(tr("Rows"));
            let now = self.settings.density.clone();
            let rows = [
                ("compact", tr("Compact")),
                ("default", tr("Cozy")),
                ("comfortable", tr("Spacious")),
            ];
            if let Some(id) = choices(ui, Some(now.as_str()), &rows) {
                self.settings.density = id.into();
                self.apply_appearance(&ctx);
                self.save_settings();
            }
        });
        ui.add_space(6.0);
        let row = (crate::chrome::ROW_HEIGHT * crate::chrome::density_factor(&ctx)).round();
        let sample = egui::Frame::new()
            .fill(t.background)
            .stroke(Stroke::new(1.0, t.border))
            .corner_radius(6);
        sample.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, (icon, name, size)) in [
                ("folder", tr("Holidays"), tr("12 items")),
                ("file-image", "beach.jpg", "2.1 MB"),
                ("file-text", "list.txt", "1 KB"),
            ]
            .into_iter()
            .enumerate()
            {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::hover());
                if i == 1 {
                    ui.painter().rect_filled(rect.shrink(2.0), 5.0, t.selection);
                }
                let y = rect.center().y;
                self.icons
                    .paint(ui, icon, pos2(rect.left() + 18.0, y), 16.0, hue(&t, i));
                let font = crate::fonts::proportional(ui.ctx(), 13.0);
                let left = pos2(rect.left() + 34.0, y);
                ui.painter()
                    .text(left, egui::Align2::LEFT_CENTER, name, font.clone(), t.text);
                let right = pos2(rect.right() - 12.0, y);
                ui.painter()
                    .text(right, egui::Align2::RIGHT_CENTER, size, font, t.text_muted);
            }
        });
        ui.add_space(10.0);
        ui.label(tr("Folders to keep starred in the sidebar:"));
        ui.horizontal_wrapped(|ui| {
            for place in ferret_core::places::user_places() {
                let mut on = self.settings.favorites.contains(&place.path);
                if ui.checkbox(&mut on, &place.label).changed() {
                    if on {
                        self.settings.favorites.push(place.path.clone());
                    } else {
                        self.settings.favorites.retain(|p| *p != place.path);
                    }
                    self.save_settings();
                }
            }
        });
    }

    fn welcome_habits(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        let s = scale(&ctx);
        note(ui, tr("Ferret can start out like the file manager you know:"));
        ui.add_space(4.0);
        let gap = 10.0;
        let size = vec2((ui.available_width() - gap) / 2.0, 92.0 * s);
        for pair in Preset::ALL.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for preset in pair {
                    let on = preset.diff(&self.settings).is_empty();
                    let (view, dense, n) = match preset {
                        Preset::Explorer => (ViewMode::List, false, 0),
                        Preset::Finder => (ViewMode::Columns, false, 3),
                        Preset::Gnome => (ViewMode::Grid, false, 1),
                        Preset::PowerUser => (ViewMode::List, true, 2),
                    };
                    let color = hue(&t, n);
                    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, preset.label()));
                    card(ui, rect, r.hovered() || r.has_focus(), on.then_some(color));
                    let picture = Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(96.0 * s, 72.0 * s));
                    diagrams::mini_view(ui, picture, view, dense, color);
                    let left = picture.right() + 12.0;
                    two_lines(
                        ui,
                        pos2(left, rect.top() + 14.0),
                        rect.right() - left - 10.0,
                        preset.label(),
                        preset.blurb(),
                    );
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        preset.apply(&mut self.settings);
                        self.apply_appearance(&ctx);
                        self.save_settings();
                        self.reload_all();
                    }
                }
            });
            ui.add_space(4.0);
        }
        ui.add_space(4.0);
        let mut simple = self.settings.simple_interface;
        if ui
            .checkbox(&mut simple, tr("Start simple: only what is used every day in sight"))
            .changed()
        {
            self.settings.simple_interface = simple;
            self.save_settings();
        }
        let mut single = self.settings.single_click;
        if ui
            .checkbox(&mut single, tr("Open files and folders with one click"))
            .changed()
        {
            self.settings.single_click = single;
            self.save_settings();
        }
    }

    fn welcome_keys(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        let s = scale(ui.ctx());
        for (n, (icon, keys, what)) in [
            ("eye", "Space", tr("shows what is inside the selected file")),
            ("undo-2", "Ctrl+Z", tr("takes back a move, copy, rename or deletion")),
            ("terminal", "Ctrl+K", tr("finds any command by its name")),
            ("columns-2", "F3", tr("splits the window into two folders")),
            ("keyboard", "?", tr("lists every shortcut")),
        ]
        .into_iter()
        .enumerate()
        {
            ui.horizontal(|ui| {
                let side = 32.0 * s;
                let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                tile(self, ui, rect, icon, hue(&t, n));
                ui.allocate_ui_with_layout(
                    vec2(76.0 * s, side),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(76.0 * s);
                        sheet::keycaps(ui, keys, t.text);
                    },
                );
                ui.label(what);
            });
        }
        ui.add_space(6.0);
        note(ui, tr("Help › Guide explains the rest. This tour is there too."));
    }
}
