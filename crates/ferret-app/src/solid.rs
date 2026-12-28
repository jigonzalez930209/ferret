//! A 3D model of a plugin in the previewer: the hand turns it, the wheel brings it nearer.
use std::sync::Arc;

use crisol::components::prelude::*;
use crisol::egui::{
    self, Color32, ColorImage, CursorIcon, PointerButton, Rect, TextureHandle, TextureOptions, Vec2, vec2,
};
use ferret_core::i18n::tr;
use ferret_core::scene::{Camera, Cut, Look, Measure, Scene, View};
use ferret_core::trf;
use ferret_core::worker::{self, Job, Waker};

use crate::picture::{MAX_ZOOM, MIN_ZOOM};

/// A whole turn, in seconds.
const TURN: f32 = 14.0;
/// With more triangles than this it only turns by hand, and is drawn faster while it moves.
const HEAVY: usize = 300_000;
/// How wide the row of buttons is.
const BAR: f32 = 188.0;
/// The most pixels of a picture.
const PIXELS: f32 = 2_500_000.0;

pub struct Solid {
    scene: Arc<Scene>,
    pub camera: Camera,
    /// What is hidden, where it is cut and whether its edges are drawn.
    pub view: View,
    /// The list of its parts is open.
    pub listed: bool,
    /// How large what is shown is, for the view it was made with.
    size: Option<(Vec<bool>, Option<Measure>)>,
    /// It turns by itself, until it is taken.
    pub turning: bool,
    texture: Option<TextureHandle>,
    /// What the texture shows.
    drawn: Option<Asked>,
    job: Option<(Job<ColorImage>, Asked)>,
    /// It has the keyboard.
    pub(crate) focused: bool,
}

/// A picture of the model.
#[derive(Clone, PartialEq)]
struct Asked {
    camera: Camera,
    look: Look,
    view: View,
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
            view: View::default(),
            listed: false,
            size: None,
            texture: None,
            drawn: None,
            job: None,
            focused: false,
        }
    }

    /// The same as with the mouse.
    fn keys(&mut self, keys: crate::states::Moves, zoom: &mut f32) {
        let by = keys.by * 0.06;
        if by != Vec2::ZERO {
            self.turning = false;
            if keys.shift {
                self.camera.pan = [self.camera.pan[0] + by.x, self.camera.pan[1] + by.y];
            } else {
                self.camera.drag(by.x, by.y);
            }
        }
        *zoom = (*zoom * keys.zoom).clamp(MIN_ZOOM, MAX_ZOOM);
        if keys.home {
            self.first_view(zoom);
        }
        self.camera.zoom = *zoom;
    }

    fn first_view(&mut self, zoom: &mut f32) {
        self.camera = Camera::default();
        *zoom = 1.0;
        self.turning = false;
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
        if let Some(keys) = crate::states::moves(ui, &resp) {
            self.keys(keys, zoom);
        }
        self.focused = resp.has_focus();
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
        self.tell_size(ui, rect);
        if resp.has_focus() {
            let help = tr("Arrows turn it, with Shift they move it, + and - change its size, and Home goes back");
            let size = self.size.as_ref().and_then(|(_, m)| m.as_ref());
            let size = size.map_or(String::new(), |m| told(m, &self.scene.unit) + ". ");
            crate::states::describe(ui, &resp, size + help);
        }
        if self.listed {
            self.list(ui, rect, around.icons);
        }
        if self.view.cut.is_some() {
            self.cut_bar(ui, rect, around.icons);
        }
        self.buttons(ui, rect, zoom, around);
        opened
    }

    /// Asks for a picture when what is on screen is not what is looked at. Only one is made
    /// at a time: the hand never waits for those it has left behind.
    fn redraw(&mut self, ui: &egui::Ui, rect: Rect, moving: bool, around: &Around<'_>) {
        if let Some((job, asked)) = &self.job
            && let Some(img) = job.drain().pop()
        {
            self.drawn = Some(asked.clone());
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
        let asked = Asked {
            camera: self.camera,
            look,
            view: self.view.clone(),
        };
        if self.job.is_some() || self.drawn.as_ref() == Some(&asked) {
            return;
        }
        let (scene, wanted) = (self.scene.clone(), asked.clone());
        let job = worker::spawn("solid", around.waker.clone(), move |out, _| {
            let rgba = scene.draw(&wanted.camera, &wanted.look, &wanted.view);
            out.send(ColorImage::from_rgba_unmultiplied([look.width, look.height], &rgba));
        });
        self.job = Some((job, asked));
    }

    /// The size of what is shown, in a corner.
    fn tell_size(&mut self, ui: &egui::Ui, rect: Rect) {
        if self.size.as_ref().is_none_or(|(hidden, _)| *hidden != self.view.hidden) {
            self.size = Some((self.view.hidden.clone(), self.scene.measure(&self.view)));
        }
        let Some((_, Some(measure))) = &self.size else { return };
        let t = crisol::theme::current(ui.ctx());
        let font = crate::fonts::proportional(ui.ctx(), 11.0);
        let text = told(measure, &self.scene.unit);
        // Over the buttons when there is no room beside them.
        let beside = rect.width() - BAR - 28.0;
        let wide = ui.painter().layout_no_wrap(text.clone(), font.clone(), t.text).size().x;
        let galley = if wide > beside {
            ui.painter().layout(text, font, t.text, (rect.width() - 28.0).max(40.0))
        } else {
            ui.painter().layout_no_wrap(text, font, t.text)
        };
        let up = if wide > beside { 48.0 } else { 8.0 };
        // The cut has its bar there.
        if up > 8.0 && self.view.cut.is_some() {
            return;
        }
        let at = rect.left_bottom() + vec2(14.0, -up - 6.0 - galley.size().y);
        let back = Rect::from_min_size(at, galley.size()).expand2(vec2(6.0, 4.0));
        ui.painter().rect_filled(back, 6, t.surface.gamma_multiply(0.85));
        ui.painter().galley(at, galley, t.text);
    }

    /// The parts, as a tree: the eye hides one, and its name leaves it alone.
    fn list(&mut self, ui: &mut egui::Ui, rect: Rect, icons: &mut crisol::Icons) {
        const ROW: f32 = 24.0;
        let scene = self.scene.clone();
        let parts = scene.parts();
        let t = crisol::theme::current(ui.ctx());
        let all = (parts.len() as f32 + 1.0) * ROW + 12.0;
        let size = vec2(
            (rect.width() * 0.6).min(260.0),
            all.min(rect.height() - 60.0).max(ROW * 2.0),
        );
        let area = Rect::from_min_size(rect.min + Vec2::splat(8.0), size);
        ui.interact(area, ui.scope_id().with("solid-parts"), crate::states::BEHIND);
        ui.painter().rect_filled(area, 8, t.surface);
        let mut hidden = self.view.hidden.clone();
        hidden.resize(parts.len(), false);
        let before = hidden.clone();
        let inner = egui::UiBuilder::new().max_rect(area.shrink(6.0));
        ui.scope_builder(inner, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.horizontal(|ui| {
                ui.set_height(ROW);
                ui.add_enabled_ui(hidden.contains(&true), |ui| {
                    if ui.link(tr("Show all the parts")).clicked() {
                        hidden.fill(false);
                    }
                });
            });
            egui::ScrollArea::vertical()
                .id_salt("solid-tree")
                .auto_shrink([false, false])
                .show_rows(ui, ROW, parts.len(), |ui, rows| {
                    for i in rows {
                        let part = &parts[i];
                        ui.horizontal(|ui| {
                            ui.set_height(ROW);
                            let name = if part.name.is_empty() {
                                tr("No name")
                            } else {
                                &part.name
                            };
                            let (icon, tip) = if hidden[i] {
                                ("eye-off", trf!("Show {name}", name = name))
                            } else {
                                ("eye", trf!("Hide {name}", name = name))
                            };
                            ui.add_space(part.depth.min(8) as f32 * 12.0);
                            let eye = IconButton::new(icon, &tip).size(IconButtonSize::Small);
                            if eye.show(ui, icons).clicked() {
                                let to = !hidden[i];
                                for (h, _) in hidden.iter_mut().zip(scene.within(i)).filter(|(_, w)| *w) {
                                    *h = to;
                                }
                            }
                            let color = if hidden[i] { t.text_muted } else { t.text };
                            let text = egui::Label::new(egui::RichText::new(name).color(color))
                                .truncate()
                                .sense(egui::Sense::click());
                            let label = ui.add(text).on_hover_text(trf!("Only {name}", name = name));
                            if label.clicked() {
                                hidden = scene.within(i).iter().map(|w| !w).collect();
                            }
                        });
                    }
                });
        });
        if hidden != before {
            self.view.hidden = hidden;
        }
    }

    /// Along which axis it is cut, where, and which side is taken away.
    fn cut_bar(&mut self, ui: &mut egui::Ui, rect: Rect, icons: &mut crisol::Icons) {
        let Some(cut) = &mut self.view.cut else { return };
        let t = crisol::theme::current(ui.ctx());
        let width = (rect.width() - 16.0).min(330.0);
        let area = Rect::from_min_size(rect.right_bottom() - vec2(width + 8.0, 80.0), vec2(width, 34.0));
        ui.interact(area, ui.scope_id().with("solid-cut"), crate::states::BEHIND);
        ui.painter().rect_filled(area, 8, t.surface);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let inner = egui::UiBuilder::new()
            .max_rect(area.shrink2(vec2(6.0, 2.0)))
            .layout(layout);
        ui.scope_builder(inner, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (axis, name) in ["X", "Y", "Z"].into_iter().enumerate() {
                let button = ui.selectable_label(cut.axis == axis, name);
                let tip = trf!("Cut across {axis}", axis = name);
                button
                    .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, cut.axis == axis, &tip));
                if button.on_hover_text(tip).clicked() {
                    cut.axis = axis;
                }
            }
            let value = number(f64::from(self.scene.cut_at(cut)));
            let font = crate::fonts::proportional(ui.ctx(), 12.0);
            let width = (ui.available_width() - 100.0).max(30.0);
            let mut at = f64::from(cut.at);
            crate::player_ui::track(ui, &mut at, 1.0, width, tr("Where it is cut"));
            cut.at = at as f32;
            let (place, _) = ui.allocate_exact_size(vec2(52.0, 20.0), egui::Sense::hover());
            let at = place.left_center();
            ui.painter().text(at, egui::Align2::LEFT_CENTER, value, font, t.text);
            if IconButton::new("flip-horizontal-2", tr("Take the other side away"))
                .show(ui, icons)
                .clicked()
            {
                cut.flip = !cut.flip;
            }
        });
    }

    fn buttons(&mut self, ui: &mut egui::Ui, rect: Rect, zoom: &mut f32, around: Around<'_>) {
        let parts = !self.scene.parts().is_empty();
        let width = if parts { BAR } else { BAR - 30.0 };
        let area = Rect::from_min_size(rect.right_bottom() - vec2(width + 8.0, 40.0), vec2(width, 34.0));
        let t = crisol::theme::current(ui.ctx());
        // Clicks between the buttons are not for the model.
        ui.interact(area, ui.scope_id().with("solid-bar"), crate::states::BEHIND);
        ui.painter().rect_filled(area, 8, t.surface);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(area.shrink2(vec2(4.0, 2.0)))
                .layout(layout),
            |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if parts && switch(ui, around.icons, "list-tree", tr("Parts"), self.listed) {
                    self.listed = !self.listed;
                }
                if switch(
                    ui,
                    around.icons,
                    "slice",
                    tr("Cut it with a plane"),
                    self.view.cut.is_some(),
                ) {
                    self.view.cut = match self.view.cut {
                        Some(_) => None,
                        // Y grows away from who looks at first.
                        None => Some(Cut {
                            axis: 1,
                            at: 0.5,
                            flip: true,
                        }),
                    };
                }
                if switch(
                    ui,
                    around.icons,
                    "triangle",
                    tr("Edges of the triangles"),
                    self.view.wires,
                ) {
                    self.view.wires = !self.view.wires;
                }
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
                    self.first_view(zoom);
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

/// A button with a line under it while what it does is on. True when it is clicked.
fn switch(ui: &mut egui::Ui, icons: &mut crisol::Icons, icon: &str, tip: &str, on: bool) -> bool {
    let button = IconButton::new(icon, tip).show(ui, icons);
    button.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tip));
    if on {
        let line = Rect::from_center_size(button.rect.center_bottom(), vec2(14.0, 2.0));
        let accent = crisol::theme::current(ui.ctx()).accent;
        ui.painter().rect_filled(line, 1, accent);
    }
    button.clicked()
}

/// Four figures, without the zeros at the end.
pub(crate) fn number(n: f64) -> String {
    if n == 0.0 || !n.is_finite() {
        return "0".into();
    }
    let whole = n.abs().log10().floor() as i32 + 1;
    if !(-3..=9).contains(&whole) {
        return format!("{n:.3e}");
    }
    let text = format!("{n:.*}", (4 - whole).max(0) as usize);
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

/// `40 × 20 × 8.5 mm · 6120 mm³ · 12,400 triangles`.
fn told(measure: &Measure, unit: &str) -> String {
    let [x, y, z] = measure.size.map(|n| number(f64::from(n)));
    let space = if unit.is_empty() { "" } else { " " };
    let mut text = format!("{x} × {y} × {z}{space}{unit}");
    if let Some(volume) = measure.volume {
        let volume = number(volume);
        text += " · ";
        text += &if unit.is_empty() {
            trf!("volume {n}", n = volume)
        } else {
            format!("{volume} {unit}³")
        };
    }
    text + " · " + &trf!("{n} triangles", n = measure.triangles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        let texts = [0.0, 1.0, 12.5, 1234.56, 0.012_345, 98_765.4, 1e12, -2.5].map(number);
        assert_eq!(
            texts,
            ["0", "1", "12.5", "1235", "0.01235", "98765", "1.000e12", "-2.5"]
        );
        let mut measure = Measure {
            size: [40.0, 20.0, 8.5],
            volume: Some(6120.0),
            triangles: 12,
        };
        assert!(told(&measure, "mm").starts_with("40 × 20 × 8.5 mm · 6120 mm³ · "));
        measure.volume = None;
        assert!(told(&measure, "").starts_with("40 × 20 × 8.5 · 12"));
    }
}
