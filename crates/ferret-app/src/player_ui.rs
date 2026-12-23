//! Playing sound and video inside the previewer.
use ferret_core::i18n::tr;
use std::path::Path;

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::media;
use ferret_core::player::{self, Player};

use crate::app::App;
use crate::button::Button;

#[derive(Default)]
pub struct PlayerState {
    pub player: Option<Player>,
    picture: Option<egui::TextureHandle>,
    error: Option<String>,
}

impl App {
    /// Starts, pauses or goes on with the file in the previewer.
    pub fn toggle_play(&mut self, path: &Path) {
        let state = &mut self.playback;
        state.error = None;
        if state.player.as_ref().is_none_or(|p| p.path != path) {
            state.picture = None;
            match Player::open(path, self.settings.volume, self.waker.clone()) {
                Ok(p) => state.player = Some(p),
                Err(e) => {
                    state.error = Some(e);
                    return;
                }
            }
        }
        let Some(p) = &mut state.player else { return };
        if p.is_playing() {
            p.pause();
        } else if let Err(e) = p.play() {
            state.error = Some(e);
        }
    }

    /// Stops when something else is selected or the previewer is closed.
    pub(crate) fn poll_player(&mut self) {
        let shown = self.preview.path.as_deref().filter(|_| self.settings.show_preview);
        if self.playback.player.as_ref().is_some_and(|p| shown != Some(&*p.path)) {
            self.playback = PlayerState::default();
        }
    }

    /// Picture and controls under the preview of a sound or a video.
    pub(crate) fn ui_player(&mut self, ui: &mut egui::Ui, path: &Path) {
        if !(media::is_audio(path) || media::is_video(path)) {
            return;
        }
        let t = theme::current(ui.ctx());
        if let Err(why) = player::can_play(path) {
            ui.label(RichText::new(why).color(t.text_muted));
            return;
        }
        let state = &mut self.playback;
        let mut toggle = false;
        let mut volume = self.settings.volume;
        let mut problem = None;
        let mut current = state.player.as_mut().filter(|p| p.path == path);
        if let Some(p) = &mut current {
            if let Some(image) = p.poll() {
                let size = [image.width as usize, image.height as usize];
                let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &image.rgba);
                match &mut state.picture {
                    Some(tex) => tex.set(pixels, egui::TextureOptions::LINEAR),
                    None => {
                        let tex = ui
                            .ctx()
                            .load_texture("ferret-player", pixels, egui::TextureOptions::LINEAR);
                        state.picture = Some(tex);
                    }
                }
            }
            if let Some(tex) = &state.picture {
                let size = tex.size_vec2();
                let room = egui::vec2(ui.available_width(), (ui.available_height() * 0.5).max(120.0));
                let size = size * (room.x / size.x).min(room.y / size.y);
                ui.vertical_centered(|ui| ui.add(egui::Image::new(tex).fit_to_exact_size(size)));
            }
            if p.is_playing() {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        ui.horizontal(|ui| {
            let playing = current.as_ref().is_some_and(|p| p.is_playing());
            toggle = Button::new(if playing { tr("Pause") } else { tr("Play") })
                .size(Size::Sm)
                .show(ui)
                .clicked();
            let Some(p) = &mut current else { return };
            let mut at = p.position();
            if let Some(length) = p.duration.filter(|d| *d > 0.0) {
                ui.spacing_mut().slider_width = (ui.available_width() - 200.0).max(60.0);
                let slider = ui.add(egui::Slider::new(&mut at, 0.0..=length).show_value(false));
                slider.widget_info(|| egui::WidgetInfo::slider(true, at, tr("Position")));
                // While dragging only the last place counts: each change restarts the sound.
                if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                    problem = p.seek(at).err();
                }
                ui.label(format!(
                    "{} / {}",
                    media::format_duration(at),
                    media::format_duration(length)
                ));
            } else {
                ui.label(media::format_duration(at));
            }
            let level = ui
                .add(egui::DragValue::new(&mut volume).range(0..=100).suffix(" %"))
                .on_hover_text(tr("Volume"));
            if !level.dragged() && volume != p.volume() {
                problem = p.set_volume(volume).err();
            }
        });
        if problem.is_some() {
            state.error = problem;
        }
        if let Some(e) = &state.error {
            ui.label(RichText::new(e).color(t.danger));
        }
        if volume != self.settings.volume {
            self.settings.volume = volume;
            self.save_settings();
        }
        if toggle {
            self.toggle_play(path);
        }
        ui.add_space(6.0);
    }
}
