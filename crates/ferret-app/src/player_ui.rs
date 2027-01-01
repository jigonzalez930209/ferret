//! Playing sound and video, in the previewer and in the whole window.
use ferret_core::i18n::tr;
use std::path::Path;

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::media;
use ferret_core::player::{self, Player};
use ferret_core::subtitles::{self, Cue, Tracks};
use ferret_core::worker::{self, Job, Waker};

use crate::app::App;
use crate::button::Button;

#[derive(Default)]
pub struct PlayerState {
    pub player: Option<Player>,
    picture: Option<egui::TextureHandle>,
    error: Option<String>,
    /// The volume to go back to when the sound is turned on again.
    before_mute: Option<u8>,
    tracks: Tracks,
    reading: Option<Job<Tracks>>,
    /// The subtitle shown, and its lines once they are read.
    subtitle: Option<usize>,
    cues: Vec<Cue>,
    reading_cues: Option<Job<Result<Vec<Cue>, String>>>,
}

impl PlayerState {
    fn is_of(&self, path: &Path) -> bool {
        self.player.as_ref().is_some_and(|p| p.path == path)
    }

    /// The picture of the video being played, or where it was paused.
    pub fn picture_of(&self, path: &Path) -> Option<&egui::TextureHandle> {
        self.picture.as_ref().filter(|_| self.is_of(path))
    }

    pub fn is_playing(&self) -> bool {
        self.player.as_ref().is_some_and(Player::is_playing)
    }

    /// What the subtitle says where the video is.
    pub fn said(&self) -> Option<&str> {
        let player = self.player.as_ref()?;
        subtitles::at(&self.cues, player.position())
    }

    /// The tracks of the video, once they are read.
    pub fn tracks(&self) -> &Tracks {
        &self.tracks
    }

    fn read_subtitle(&mut self, which: Option<usize>, waker: &Waker) {
        self.subtitle = which;
        self.cues.clear();
        self.reading_cues = None;
        let Some(player) = &self.player else { return };
        let Some(chosen) = which.and_then(|i| self.tracks.subtitles.get(i)) else {
            return;
        };
        let (video, source) = (player.path.clone(), chosen.source.clone());
        self.reading_cues = Some(worker::spawn("subtitles", waker.clone(), move |out, _| {
            out.send(subtitles::cues(&video, &source));
        }));
    }

    /// Takes what the workers have read.
    fn take_read(&mut self, waker: &Waker) {
        if let Some(found) = self.reading.as_ref().and_then(|j| j.drain().pop()) {
            self.reading = None;
            self.tracks = found;
            self.read_subtitle(self.tracks.own, waker);
        }
        if let Some(read) = self.reading_cues.as_ref().and_then(|j| j.drain().pop()) {
            self.reading_cues = None;
            match read {
                Ok(cues) => self.cues = cues,
                Err(e) => self.error = Some(e),
            }
        }
    }

    /// Takes the newest picture of the video.
    pub(crate) fn follow(&mut self, ctx: &egui::Context) {
        let Some(p) = &mut self.player else { return };
        if let Some(image) = p.poll() {
            let size = [image.width as usize, image.height as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &image.rgba);
            match &mut self.picture {
                Some(tex) => tex.set(pixels, egui::TextureOptions::LINEAR),
                None => self.picture = Some(ctx.load_texture("ferret-player", pixels, egui::TextureOptions::LINEAR)),
            }
        }
        if p.is_playing() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

/// A slider whose way can be seen, filled up to where it is.
pub(crate) fn track(ui: &mut egui::Ui, value: &mut f64, to: f64, width: f32, name: &str) -> egui::Response {
    let t = theme::current(ui.ctx());
    let slider = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = width;
            let visuals = ui.visuals_mut();
            visuals.selection.bg_fill = t.accent;
            visuals.widgets.inactive.bg_fill = t.background.lerp_to_gamma(t.text, 0.28);
            for w in [
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.active,
            ] {
                w.fg_stroke = egui::Stroke::new(2.0, t.accent);
            }
            ui.add(
                egui::Slider::new(value, 0.0..=to)
                    .show_value(false)
                    .trailing_fill(true)
                    .handle_shape(egui::style::HandleShape::Circle),
            )
        })
        .inner;
    slider.widget_info(|| egui::WidgetInfo::slider(true, *value, name));
    slider
}

impl App {
    /// Starts, pauses or goes on with the file in the previewer.
    pub fn toggle_play(&mut self, path: &Path) {
        let state = &mut self.playback;
        state.error = None;
        if !state.is_of(path) {
            state.picture = None;
            match Player::open(path, self.settings.volume, self.waker.clone()) {
                Ok(p) => {
                    state.player = Some(p);
                    state.tracks = Tracks::default();
                    state.subtitle = None;
                    state.cues.clear();
                    state.reading_cues = None;
                    let video = path.to_path_buf();
                    state.reading = media::is_video(path).then(|| {
                        worker::spawn("tracks", self.waker.clone(), move |out, _| {
                            out.send(subtitles::tracks(&video));
                        })
                    });
                }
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

    /// Pauses what is playing. False when nothing was.
    pub(crate) fn pause_player(&mut self) -> bool {
        match &mut self.playback.player {
            Some(p) if p.is_playing() => {
                p.pause();
                true
            }
            _ => false,
        }
    }

    /// Stops when something else is selected or the previewer is closed.
    pub(crate) fn poll_player(&mut self) {
        self.playback.take_read(&self.waker);
        let seen = self.settings.show_preview || self.preview.lightbox_open;
        let shown = self.preview.path.as_deref().filter(|_| seen);
        if self.playback.player.as_ref().is_some_and(|p| shown != Some(&*p.path)) {
            self.playback = PlayerState::default();
        }
    }

    /// Picture and controls over the preview of a sound or a video.
    pub(crate) fn ui_player(&mut self, ui: &mut egui::Ui, path: &Path) {
        let plays = (media::is_audio(path) || media::is_video(path)) && !media::is_typescript(path);
        // At full window, it is played there.
        if !plays || self.preview.lightbox_open {
            return;
        }
        if let Err(why) = player::can_play(path) {
            let t = theme::current(ui.ctx());
            ui.add(egui::Label::new(RichText::new(why).color(t.text_muted)).wrap());
            return;
        }
        if self.playback.is_of(path) {
            self.playback.follow(ui.ctx());
        }
        if let Some(tex) = self.playback.picture_of(path) {
            let size = tex.resolution_vec2();
            let room = egui::vec2(ui.available_width(), (ui.available_height() * 0.5).max(120.0));
            let size = size * (room.x / size.x).min(room.y / size.y);
            let shown = ui.vertical_centered(|ui| ui.add(egui::Image::new(tex).fit_to_exact_size(size)));
            if let Some(said) = self.playback.said() {
                subtitle_over(ui, shown.inner.rect, said);
            }
        }
        self.player_controls(ui, path);
        ui.add_space(6.0);
    }

    /// Which sound is heard and which subtitle is shown, when there is something to choose.
    fn track_choices(&mut self, ui: &mut egui::Ui, path: &Path) {
        let state = &mut self.playback;
        if !state.is_of(path) || (state.tracks.sounds.len() < 2 && state.tracks.subtitles.is_empty()) {
            return;
        }
        let mut sound = None;
        let mut subtitle = None;
        ui.horizontal_wrapped(|ui| {
            if state.tracks.sounds.len() > 1 {
                let playing = state.player.as_ref().and_then(Player::sound);
                let first = state.tracks.sounds.first().map(|s| s.index);
                ui.menu_button(tr("Audio track"), |ui| {
                    for track in &state.tracks.sounds {
                        let on = playing.or(first) == Some(track.index);
                        if ui.radio(on, &track.label).clicked() {
                            sound = Some(track.index);
                            ui.close();
                        }
                    }
                });
            }
            if !state.tracks.subtitles.is_empty() {
                ui.menu_button(tr("Subtitles"), |ui| {
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        if ui.radio(state.subtitle.is_none(), tr("None")).clicked() {
                            subtitle = Some(None);
                            ui.close();
                        }
                        for (i, track) in state.tracks.subtitles.iter().enumerate() {
                            if ui.radio(state.subtitle == Some(i), &track.label).clicked() {
                                subtitle = Some(Some(i));
                                ui.close();
                            }
                        }
                    });
                });
            }
            if state.reading_cues.is_some() {
                ui.spinner();
            }
        });
        if let (Some(index), Some(player)) = (sound, &mut state.player)
            && let Err(e) = player.set_sound(index)
        {
            state.error = Some(e);
        }
        if let Some(which) = subtitle {
            state.error = None;
            state.read_subtitle(which, &self.waker);
        }
    }

    /// The position on a line of its own and, under it, play, the time and the volume.
    pub(crate) fn player_controls(&mut self, ui: &mut egui::Ui, path: &Path) {
        let t = theme::current(ui.ctx());
        let mut toggle = false;
        let mut volume = self.settings.volume;
        let mut volume_set = false;
        let mut problem = None;
        let state = &mut self.playback;
        let mut current = state.player.as_mut().filter(|p| p.path == path);
        let mut time = None;
        if let Some(p) = &mut current {
            let mut at = p.position();
            if let Some(length) = p.duration.filter(|d| *d > 0.0) {
                let slider = track(ui, &mut at, length, ui.available_width(), tr("Position"));
                // While dragging only the last place counts: each change restarts the sound.
                if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                    problem = p.seek(at).err();
                }
                time = Some(format!(
                    "{} / {}",
                    media::format_duration(at),
                    media::format_duration(length)
                ));
            } else {
                time = Some(media::format_duration(at));
            }
        }
        ui.horizontal(|ui| {
            let playing = current.as_ref().is_some_and(|p| p.is_playing());
            toggle = Button::new(if playing { tr("Pause") } else { tr("Play") })
                .size(Size::Sm)
                .show(ui)
                .clicked();
            if let Some(time) = &time {
                ui.label(time);
            }
            let Some(p) = &mut current else { return };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{volume} %"))
                        .color(t.text_muted)
                        .size(crate::fonts::size(ui.ctx(), 11.5)),
                );
                let mut level = f64::from(volume);
                let width = (ui.available_width() - 40.0).clamp(30.0, 90.0);
                let slider = track(ui, &mut level, 100.0, width, tr("Volume")).on_hover_text(tr("Volume"));
                volume = level.round() as u8;
                volume_set = slider.drag_stopped() || (slider.changed() && !slider.dragged());
                let (icon, tip) = if volume == 0 {
                    ("volume-x", tr("Turn the sound on"))
                } else {
                    ("volume-2", tr("Turn the sound off"))
                };
                if IconButton::new(icon, tip)
                    .size(IconButtonSize::Small)
                    .show(ui, &mut self.icons)
                    .clicked()
                {
                    volume = if volume == 0 {
                        state.before_mute.take().unwrap_or(80)
                    } else {
                        state.before_mute = Some(volume);
                        0
                    };
                    volume_set = true;
                }
                if volume_set && volume != p.volume() {
                    problem = p.set_volume(volume).err();
                }
            });
        });
        if problem.is_some() {
            state.error = problem;
        }
        self.track_choices(ui, path);
        let state = &mut self.playback;
        if let Some(e) = &state.error {
            ui.label(RichText::new(e).color(t.danger));
        }
        self.settings.volume = volume;
        if volume_set {
            self.save_settings();
        }
        if toggle {
            self.toggle_play(path);
        }
    }
}

/// The line of the subtitle, over the foot of the picture.
pub(crate) fn subtitle_over(ui: &egui::Ui, picture: egui::Rect, said: &str) {
    let size = (picture.height() * 0.055).clamp(11.0, 34.0);
    let mut job = egui::text::LayoutJob::simple(
        said.to_owned(),
        crate::fonts::proportional(ui.ctx(), size),
        egui::Color32::WHITE,
        picture.width() * 0.92,
    );
    job.halign = egui::Align::Center;
    let painter = ui.painter_at(picture);
    let galley = painter.layout_job(job);
    let at = egui::pos2(picture.center().x, picture.bottom() - galley.size().y - size * 0.6);
    let behind = galley.rect.translate(at.to_vec2()).expand2(egui::vec2(8.0, 3.0));
    painter.rect_filled(behind, 4.0, egui::Color32::from_black_alpha(170));
    painter.galley(at, galley, egui::Color32::WHITE);
}
