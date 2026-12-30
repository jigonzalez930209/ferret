//! The desktop seen through the window. Only its panels: menus and dialogs, that take their
//! look from the theme, stay solid.
use crisol::egui;
use crisol::theme;
use ferret_core::i18n::tr;

use crate::app::App;
use crate::button::Button;

/// The least the window can be, so that it can be read.
pub const LEAST: u8 = 40;

impl App {
    /// 1 when the window is solid, also when it was not made for anything else.
    fn opacity(&self) -> f32 {
        if self.see_through {
            f32::from(self.settings.window_opacity.clamp(LEAST, 100)) / 100.0
        } else {
            1.0
        }
    }

    pub(crate) fn window_clear(&self) -> [f32; 4] {
        if self.see_through {
            // Nothing below: what is painted decides.
            [0.0; 4]
        } else {
            self.theme.clear_color()
        }
    }

    pub(crate) fn paint_see_through(&self, ui: &mut egui::Ui) {
        if !self.see_through {
            return;
        }
        let opacity = self.opacity();
        let fill = theme::current(ui.ctx()).background.gamma_multiply(opacity);
        ui.painter().rect_filled(ui.ctx().content_rect(), 0.0, fill);
        if opacity < 1.0 {
            let visuals = ui.visuals_mut();
            // They are over the one just painted: enough to be told apart from it.
            visuals.window_fill = visuals.window_fill.gamma_multiply(opacity * 0.5);
            visuals.panel_fill = visuals.panel_fill.gamma_multiply(opacity * 0.5);
        }
    }

    pub(crate) fn see_through_section(&mut self, ui: &mut egui::Ui) {
        let label = tr("Opacity of the window");
        let changed = ui
            .horizontal(|ui| {
                ui.label(label);
                let slider = egui::Slider::new(&mut self.settings.window_opacity, LEAST..=100)
                    .suffix(" %")
                    .trailing_fill(true);
                let slider = ui.add(slider);
                crate::preferences::spotlight(ui, &slider, label);
                slider.drag_stopped() || (slider.changed() && !slider.dragged())
            })
            .inner;
        if changed {
            self.save_settings();
        }
        if self.settings.window_opacity >= 100 || self.see_through {
            return;
        }
        if self.can_see_through {
            ui.horizontal(|ui| {
                ui.weak(tr("The desktop is seen through the window once Ferret opens again."));
                if Button::new(tr("Restart Ferret")).show(ui).clicked() {
                    self.save_settings();
                    match crate::updater::spawn_restart(None) {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => {
                            self.toasts.error(e);
                        }
                    }
                }
            });
        } else {
            ui.weak(tr(
                "This computer draws without a graphics card, and there the window is always solid.",
            ));
        }
    }
}
