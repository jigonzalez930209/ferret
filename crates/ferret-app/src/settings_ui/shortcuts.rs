//! Keyboard shortcuts editor and keymap presets (`page_shortcuts`).
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::trf;

use crate::app::App;
use crate::button::Button;
use crate::preferences::{heading, spotlight};

impl App {
    /// Search, rebind (click the key, then press the new one) and reset shortcuts.
    pub(super) fn page_shortcuts(&mut self, ui: &mut egui::Ui) {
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
            // The names go on in another line before they make the dialog wider: the keys and
            // their button need the rest.
            .max_col_width((ui.available_width() - 48.0 - 30.0 - crate::fonts::size(ui.ctx(), 150.0)).max(90.0))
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
