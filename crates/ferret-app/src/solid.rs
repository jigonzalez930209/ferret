//! A 3D model of a plugin in the previewer: the hand turns it, the wheel brings it nearer.
use std::sync::Arc;

use crisol::components::prelude::*;
use crisol::egui::{
    self, Color32, ColorImage, CursorIcon, PointerButton, Rect, TextureHandle, TextureOptions, Vec2, vec2,
};
use ferret_core::i18n::tr;
use ferret_core::scene::{Camera, Look, Scene};
use ferret_core::worker::{self, Job, Waker};

use crate::picture::{MAX_ZOOM, MIN_ZOOM};

/// A whole turn, in seconds.
const TURN: f32 = 14.0;
/// With more triangles than this it only turns by hand, and is drawn faster while it moves.
const HEAVY: usize = 300_000;
/// The most pixels of a picture.
const PIXELS: f32 = 2_500_000.0;

pub struct Solid {
    scene: Arc<Scene>,
    pub camera: Camera,
    /// It turns by itself, until it is taken.
    pub turning: bool,
    texture: Option<TextureHandle>,
    /// What the texture shows.
    drawn: Option<(Camera, Look)>,
    job: Option<(Job<ColorImage>, Camera, Look)>,
}

/// What does not change with each model.
pub struct Around<'a> {
    pub icons: &'a mut crisol::Icons,
    pub waker: &'a Waker,
    /// Whether the floor is shown.
    pub floor: &'a mut bool,
    /// The user asked for less movement.
    pub still: bool,
    /// On something dark, whatever the theme is.
    pub dark: bool,
}

impl Solid {
    pub fn new(scene: Arc<Scene>) -> Self {
        Self {
            turning: scene.triangles() <= HEAVY,
            scene,
            camera: Camera::default(),
            texture: None,
            drawn: None,
            job: None,
        }
    }

    /// Something of it is on screen already.
    pub fn is_drawn(&self) -> bool {
        self.texture.is_some()
    }

    /// Draws it in `room`; true when it is double-clicked.
    pub fn show(&mut self, ui: &mut egui::Ui, room: Vec2, zoom: &mut f32, around: Around<'_>) -> bool {
        let (rect, resp) = ui.allocate_exact_size(room, egui::Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tr("3D model")));
        let before = self.camera;
        let aside = ui.input(|i| i.modifiers.shift);
        let by = resp.drag_delta() / rect.height().max(1.0);
        if resp.dragged_by(PointerButton::Primary) && !aside {
            self.turning = false;
            self.camera.drag(by.x, by.y);
        } else if resp.dragged() {
            self.turning = false;
            self.camera.pan = [self.camera.pan[0] + by.x, self.camera.pan[1] + by.y];
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(if resp.dragged() {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });
            // The wheel is for the model, not for what it is in.
            let wheel = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta)).y;
            let pinch = ui.input(egui::InputState::zoom_delta);
            *zoom = (*zoom * pinch * (wheel * 0.004).exp()).clamp(MIN_ZOOM, MAX_ZOOM);
        }
        self.camera.zoom = *zoom;
        if self.turning && !around.still {
            // It does not jump after a while without being drawn.
            let passed = ui.input(|i| i.stable_dt).min(0.1);
            self.camera.yaw =
                (self.camera.yaw + passed / TURN * std::f32::consts::TAU).rem_euclid(std::f32::consts::TAU);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
        let moving = before != self.camera;
        self.redraw(ui, rect, moving, &around);
        if let Some(tex) = &self.texture {
            ui.painter().image(tex.id(), rect, crisol::FULL_UV, Color32::WHITE);
        } else {
            ui.put(
                Rect::from_center_size(rect.center(), Vec2::splat(32.0)),
                egui::Spinner::new(),
            );
        }
        let opened = resp.double_clicked();
        self.buttons(ui, rect, zoom, around);
        opened
    }

    /// Asks for a picture when what is on screen is not what is looked at. Only one is made
    /// at a time: the hand never waits for those it has left behind.
    fn redraw(&mut self, ui: &egui::Ui, rect: Rect, moving: bool, around: &Around<'_>) {
        if let Some((job, camera, look)) = &self.job
            && let Some(img) = job.drain().pop()
        {
            self.drawn = Some((*camera, *look));
            self.job = None;
            match &mut self.texture {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.texture = Some(ui.ctx().load_texture("ferret-solid", img, TextureOptions::LINEAR)),
            }
        }
        let size = rect.size() * ui.ctx().pixels_per_point();
        let most = ui.input(|i| i.max_texture_side) as f32;
        let less = (PIXELS / (size.x * size.y).max(1.0))
            .sqrt()
            .min(most / size.max_elem().max(1.0))
            .min(1.0);
        let side = |s: f32| (s * less).max(1.0) as usize;
        let floor = if around.dark { [150, 172, 204] } else { [70, 88, 116] };
        let look = Look {
            width: side(size.x),
            height: side(size.y),
            smooth: if moving && self.scene.triangles() > HEAVY { 1 } else { 2 },
            floor: around.floor.then_some(floor),
        };
        let camera = self.camera;
        if self.job.is_some() || self.drawn == Some((camera, look)) {
            return;
        }
        let scene = self.scene.clone();
        let job = worker::spawn("solid", around.waker.clone(), move |out, _| {
            let rgba = scene.draw(&camera, &look);
            out.send(ColorImage::from_rgba_unmultiplied([look.width, look.height], &rgba));
        });
        self.job = Some((job, camera, look));
    }

    fn buttons(&mut self, ui: &mut egui::Ui, rect: Rect, zoom: &mut f32, around: Around<'_>) {
        let area = Rect::from_min_size(rect.right_bottom() - vec2(112.0, 40.0), vec2(104.0, 34.0));
        let t = crisol::theme::current(ui.ctx());
        // Clicks between the buttons are not for the model.
        ui.interact(area, ui.scope_id().with("solid-bar"), egui::Sense::click_and_drag());
        ui.painter().rect_filled(area, 8, t.surface);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(area.shrink2(vec2(4.0, 2.0)))
                .layout(layout),
            |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let floor = if *around.floor {
                    tr("Hide the floor")
                } else {
                    tr("Show the floor")
                };
                if IconButton::new("grid-3x3", floor).show(ui, around.icons).clicked() {
                    *around.floor = !*around.floor;
                }
                if IconButton::new("rotate-ccw", tr("Back to the first view"))
                    .show(ui, around.icons)
                    .clicked()
                {
                    self.camera = Camera::default();
                    *zoom = 1.0;
                    self.turning = false;
                }
                let (icon, tip) = if self.turning {
                    ("pause", tr("Stop turning"))
                } else {
                    ("play", tr("Turn by itself"))
                };
                if IconButton::new(icon, tip).show(ui, around.icons).clicked() {
                    self.turning = !self.turning;
                }
            },
        );
    }
}
