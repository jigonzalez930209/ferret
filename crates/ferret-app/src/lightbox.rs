//! Full-window picture viewer (Shift+Space on an image or video): the full-size
//! picture, arrow keys through the folder's pictures, wheel zoom and drag to pan,
//! fit / fill, and a slideshow.
use ferret_core::i18n::tr;
use std::path::{Path, PathBuf};

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, Key, Rect, RichText, Sense, TextureHandle, TextureOptions, Vec2, pos2, vec2};
use ferret_core::media;
use ferret_core::preview::Image;
use ferret_core::worker::{self, Job};

use crate::app::App;

/// Longest side of the full-size picture.
const FULL_SIZE: u32 = 2560;

#[derive(Default)]
pub struct Lightbox {
    path: Option<PathBuf>,
    job: Option<Job<Image>>,
    texture: Option<TextureHandle>,
    pub zoom: f32,
    pub pan: Vec2,
    /// Fill the window (crop) instead of fitting the whole picture.
    pub fill: bool,
    pub slideshow: bool,
    next_at: f64,
}

/// Pictures the lightbox can show.
pub fn viewable(path: &Path) -> bool {
    media::has_thumbnail(path)
}

impl App {
    /// The image lightbox is open on a picture.
    pub fn image_lightbox_active(&self) -> bool {
        self.preview.lightbox_open && self.preview.path.as_deref().is_some_and(viewable)
    }

    /// Pictures of the current folder in view order.
    fn lightbox_items(&self) -> Vec<PathBuf> {
        let tab = self.tab();
        (0..tab.visible.len())
            .filter_map(|row| tab.visible_entry(row))
            .filter(|e| !e.is_dir() && viewable(&e.path))
            .map(|e| e.path.clone())
            .collect()
    }

    /// Shows picture `step` places away (wrapping), selecting it in the list.
    pub fn lightbox_step(&mut self, step: isize) {
        let items = self.lightbox_items();
        let Some(current) = self.preview.path.clone() else {
            return;
        };
        if items.is_empty() {
            return;
        }
        let i = items.iter().position(|p| *p == current).unwrap_or(0) as isize;
        let n = items.len() as isize;
        let next = items[((i + step).rem_euclid(n)) as usize].clone();
        self.select_only(&next);
        self.lightbox.zoom = 1.0;
        self.lightbox.pan = Vec2::ZERO;
    }

    fn select_only(&mut self, path: &Path) {
        let tab = self.tab();
        let index = (0..tab.visible.len()).find(|&r| tab.visible_entry(r).is_some_and(|e| e.path == path));
        let tab = self.tab_mut();
        tab.selected.clear();
        tab.selected.insert(path.to_path_buf());
        if let Some(i) = index {
            tab.cursor = Some(i);
            tab.anchor = Some(i);
            tab.scroll_to_cursor = true;
        }
    }

    /// Keys while the lightbox shows a picture; returns true when it took the keyboard.
    pub fn lightbox_keys(&mut self, ctx: &egui::Context) -> bool {
        if !self.image_lightbox_active() {
            return false;
        }
        let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        if pressed(Key::Escape) || pressed(Key::Space) {
            self.preview.lightbox_open = false;
            self.lightbox.slideshow = false;
        } else if pressed(Key::ArrowRight) || pressed(Key::ArrowDown) || pressed(Key::PageDown) {
            self.lightbox_step(1);
        } else if pressed(Key::ArrowLeft) || pressed(Key::ArrowUp) || pressed(Key::PageUp) {
            self.lightbox_step(-1);
        } else if pressed(Key::Home) {
            let first = self.lightbox_items().first().cloned();
            if let Some(p) = first {
                self.select_only(&p);
            }
        } else if pressed(Key::End) {
            let last = self.lightbox_items().last().cloned();
            if let Some(p) = last {
                self.select_only(&p);
            }
        } else if pressed(Key::F) {
            self.lightbox.fill = !self.lightbox.fill;
            self.lightbox.zoom = 1.0;
            self.lightbox.pan = Vec2::ZERO;
        } else if pressed(Key::S) {
            self.lightbox.slideshow = !self.lightbox.slideshow;
            self.lightbox.next_at = 0.0;
        } else if pressed(Key::Plus) || pressed(Key::Equals) {
            self.lightbox.zoom = (self.lightbox.zoom * 1.25).min(16.0);
        } else if pressed(Key::Minus) {
            self.lightbox.zoom = (self.lightbox.zoom / 1.25).max(0.1);
        } else if pressed(Key::Num0) {
            self.lightbox.zoom = 1.0;
            self.lightbox.pan = Vec2::ZERO;
        }
        // Other keys must not reach the file list underneath.
        true
    }

    /// Draws the picture viewer; returns false when the current item is not a picture.
    pub fn ui_image_lightbox(&mut self, ctx: &egui::Context) -> bool {
        if !self.image_lightbox_active() {
            self.lightbox.slideshow = false;
            return false;
        }
        let Some(path) = self.preview.path.clone() else {
            return false;
        };
        let lb = &mut self.lightbox;
        if lb.path.as_ref() != Some(&path) {
            lb.path = Some(path.clone());
            lb.texture = None;
            if lb.zoom == 0.0 {
                lb.zoom = 1.0;
            }
            let p = path.clone();
            lb.job = Some(worker::spawn("lightbox", self.waker.clone(), move |out, _| {
                if let Ok((img, _)) = media::thumbnail_any(&p, FULL_SIZE) {
                    out.send(img);
                }
            }));
        }
        if let Some(img) = lb.job.as_ref().and_then(|j| j.drain().pop()) {
            lb.job = None;
            let color = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
            lb.texture = Some(ctx.load_texture("lightbox", color, TextureOptions::LINEAR));
        }
        let now = ctx.input(|i| i.time);
        if lb.slideshow {
            let secs = f64::from(self.settings.slideshow_secs.max(1));
            if lb.next_at == 0.0 {
                lb.next_at = now + secs;
            }
            if now >= lb.next_at {
                lb.next_at = now + secs;
                self.lightbox_step(1);
            }
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                (self.lightbox.next_at - now).max(0.05),
            ));
        }
        let items = self.lightbox_items();
        let index = items.iter().position(|p| *p == path);
        // The full-size picture once loaded, the preview's meanwhile.
        let texture = self.lightbox.texture.clone().or_else(|| self.preview_texture());
        let screen = ctx.content_rect();
        let mut close = false;
        let mut step = 0isize;
        egui::Area::new(egui::Id::unique("ferret-image-lightbox"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                ui.painter().rect_filled(rect, 0, Color32::from_black_alpha(250));
                let lb = &mut self.lightbox;
                if let Some(tex) = &texture {
                    let size = tex.size_vec2();
                    let area = rect.shrink2(vec2(24.0, 56.0));
                    let fit = (area.width() / size.x).min(area.height() / size.y);
                    let cover = (area.width() / size.x).max(area.height() / size.y);
                    let base = if lb.fill { cover } else { fit.min(1.0) };
                    // Scroll zooms; dragging pans.
                    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                    if resp.hovered() && scroll != 0.0 {
                        lb.zoom = (lb.zoom * (1.0 + scroll * 0.0015)).clamp(0.1, 16.0);
                    }
                    if resp.dragged() {
                        lb.pan += resp.drag_delta();
                    }
                    if resp.double_clicked() {
                        lb.zoom = if (lb.zoom - 1.0).abs() < 0.01 {
                            (1.0 / base).max(1.0)
                        } else {
                            1.0
                        };
                        lb.pan = Vec2::ZERO;
                    }
                    let shown = Rect::from_center_size(area.center() + lb.pan, size * base * lb.zoom);
                    ui.painter()
                        .with_clip_rect(rect)
                        .image(tex.id(), shown, crisol::FULL_UV, Color32::WHITE);
                } else {
                    ui.put(
                        Rect::from_center_size(rect.center(), vec2(40.0, 40.0)),
                        egui::Spinner::new(),
                    );
                }
                // Top bar.
                let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 44.0));
                ui.painter().rect_filled(bar, 0, Color32::from_black_alpha(120));
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let counter = index
                    .map(|i| format!("{} / {}", i + 1, items.len()))
                    .unwrap_or_default();
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(12.0, 6.0))), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.label(RichText::new(&name).color(Color32::WHITE).strong());
                        ui.label(RichText::new(&counter).color(Color32::from_gray(170)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if Button::new(tr("Close"))
                                .size(Size::Sm)
                                .variant(ButtonVariant::Ghost)
                                .show(ui)
                                .clicked()
                            {
                                close = true;
                            }
                            let show = if lb.slideshow {
                                tr("Pause slideshow")
                            } else {
                                tr("Slideshow")
                            };
                            if Button::new(show)
                                .size(Size::Sm)
                                .variant(ButtonVariant::Ghost)
                                .show(ui)
                                .clicked()
                            {
                                lb.slideshow = !lb.slideshow;
                                lb.next_at = 0.0;
                            }
                            let mode = if lb.fill { tr("Fit") } else { tr("Fill") };
                            if Button::new(mode)
                                .size(Size::Sm)
                                .variant(ButtonVariant::Ghost)
                                .show(ui)
                                .clicked()
                            {
                                lb.fill = !lb.fill;
                                lb.zoom = 1.0;
                                lb.pan = Vec2::ZERO;
                            }
                            ui.label(
                                RichText::new(format!("{}%", (lb.zoom * 100.0).round() as u32))
                                    .color(Color32::from_gray(170)),
                            );
                        });
                    });
                });
                // Side arrows.
                for (dir, x) in [(-1isize, rect.left() + 28.0), (1, rect.right() - 28.0)] {
                    let r = Rect::from_center_size(pos2(x, rect.center().y), vec2(40.0, 64.0));
                    let hit = ui.interact(r, ui.scope_id().with(("lb-arrow", dir)), Sense::click());
                    let alpha = if hit.hovered() { 200 } else { 90 };
                    ui.painter().rect_filled(r, 8, Color32::from_black_alpha(alpha));
                    let c = r.center();
                    let s = 8.0 * dir as f32;
                    ui.painter().line_segment(
                        [pos2(c.x - s * 0.5, c.y - 10.0), pos2(c.x + s * 0.5, c.y)],
                        egui::Stroke::new(2.5, Color32::WHITE),
                    );
                    ui.painter().line_segment(
                        [pos2(c.x + s * 0.5, c.y), pos2(c.x - s * 0.5, c.y + 10.0)],
                        egui::Stroke::new(2.5, Color32::WHITE),
                    );
                    if hit
                        .on_hover_text(if dir < 0 {
                            tr("Previous (Left)")
                        } else {
                            tr("Next (Right)")
                        })
                        .clicked()
                    {
                        step = dir;
                    }
                }
                let hint = tr("Left / Right browse · wheel zoom · drag pan · F fit/fill · S slideshow · Esc close");
                ui.painter().text(
                    pos2(rect.center().x, rect.bottom() - 18.0),
                    egui::Align2::CENTER_CENTER,
                    hint,
                    crate::fonts::proportional(ui.ctx(), 11.0),
                    Color32::from_gray(150),
                );
            });
        if step != 0 {
            self.lightbox_step(step);
        }
        if close {
            self.preview.lightbox_open = false;
            self.lightbox.slideshow = false;
        }
        true
    }
}
