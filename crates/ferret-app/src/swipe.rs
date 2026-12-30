//! Two fingers to one side on a touchpad: back and forward.
use crisol::egui::{self, Align2, Event, MouseWheelSource, MouseWheelUnit, TouchPhase, pos2, vec2};
use crisol::theme;

use crate::app::App;
use crate::commands::Command;

/// What a line of a wheel is, for those that only count lines.
const LINE: f32 = 40.0;
/// How far the fingers go, in points.
const FAR: f32 = 140.0;
/// Without news for this long, the fingers are not there.
const PAUSE: f64 = 0.35;

#[derive(Default)]
pub(crate) struct Swipe {
    x: f32,
    y: f32,
    last: f64,
    begun: bool,
    /// It moved something of the window, or it has gone somewhere: the rest of it does nothing.
    spent: bool,
}

/// How many points the fingers moved; `None` for a wheel. Only macOS says which one it is. On
/// Wayland a touchpad counts points, and on X11 and Windows parts of a line.
fn by_fingers(unit: MouseWheelUnit, delta: egui::Vec2, source: MouseWheelSource) -> Option<egui::Vec2> {
    match (source, unit) {
        (MouseWheelSource::Trackpad, _) | (MouseWheelSource::Unknown, MouseWheelUnit::Point) => Some(delta),
        (MouseWheelSource::Unknown, MouseWheelUnit::Line) if delta.x.fract() != 0.0 || delta.y.fract() != 0.0 => {
            Some(delta * LINE)
        }
        _ => None,
    }
}

impl Swipe {
    /// `moved` by the fingers in this picture, and how much of the sideways nobody `left` used.
    fn step(&mut self, moved: egui::Vec2, left: f32, now: f64) -> Option<Command> {
        if now - self.last > PAUSE {
            *self = Self::default();
        }
        self.last = now;
        self.x += moved.x;
        self.y += moved.y.abs();
        // Of the first of them, the window only hears in the next picture.
        if self.begun && moved.x.abs() > 0.5 && left == 0.0 {
            self.spent = true;
        }
        self.begun = true;
        if self.spent || self.x.abs() < FAR || self.x.abs() < 2.0 * self.y {
            return None;
        }
        self.spent = true;
        // The contents go with the fingers: to the right, what was before comes in.
        Some(if self.x > 0.0 { Command::Back } else { Command::Forward })
    }

    /// From 0 to 1, with its sign, while it is a swipe that can still go somewhere.
    fn progress(&self) -> f32 {
        let sideways = self.x.abs() > 2.0 * self.y && self.x.abs() > 12.0;
        if self.spent || !sideways { 0.0 } else { self.x / FAR }
    }
}

impl App {
    /// After the whole window is made: what scrolls has taken its part.
    pub(crate) fn swipe(&mut self, ctx: &egui::Context) -> Option<Command> {
        if !self.settings.swipe_back || ctx.input(|i| i.pointer.any_down()) {
            return None;
        }
        let (moved, any, ended, left, now) = ctx.input(|i| {
            let mut moved = egui::Vec2::ZERO;
            let (mut any, mut ended) = (false, false);
            for event in &i.events {
                if let Event::MouseWheel {
                    unit,
                    delta,
                    phase,
                    source,
                    modifiers,
                } = event
                    && modifiers.is_none()
                    && let Some(delta) = by_fingers(*unit, *delta, *source)
                {
                    any = true;
                    ended |= matches!(phase, TouchPhase::End | TouchPhase::Cancel);
                    moved += delta;
                }
            }
            (moved, any, ended, i.smooth_scroll_delta.x, i.time)
        });
        if any {
            log::debug!("fingers: moved {moved:?}, left {left}, ended {ended}");
        }
        let command = any.then(|| self.swiping.step(moved, left, now)).flatten();
        if ended {
            self.swiping = Swipe::default();
        }
        self.paint_swipe(ctx, now);
        command
    }

    fn paint_swipe(&mut self, ctx: &egui::Context, now: f64) {
        let tab = self.tab();
        let (back, forward) = (!tab.back.is_empty(), !tab.forward.is_empty());
        let progress = self.swiping.progress();
        let can = if progress > 0.0 { back } else { forward };
        if progress == 0.0 || !can || now - self.swiping.last > PAUSE {
            return;
        }
        let t = theme::current(ctx);
        let window = ctx.content_rect();
        let share = progress.abs().min(1.0);
        let (icon, x) = if progress > 0.0 {
            ("arrow-left", window.left() + 8.0 + 28.0 * share)
        } else {
            ("arrow-right", window.right() - 8.0 - 28.0 * share)
        };
        let center = pos2(x, window.center().y);
        egui::Area::new(egui::Id::unique("ferret-swipe"))
            .order(egui::Order::Foreground)
            .interactable(false)
            .pivot(Align2::CENTER_CENTER)
            .fixed_pos(center)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), egui::Sense::hover());
                let painter = ui.painter();
                painter.circle_filled(rect.center(), 18.0, t.surface.gamma_multiply(share));
                painter.circle_stroke(
                    rect.center(),
                    18.0,
                    egui::Stroke::new(1.0, t.border.gamma_multiply(share)),
                );
                self.icons
                    .paint(ui, icon, rect.center(), 18.0, t.accent.gamma_multiply(share));
            });
        // It goes away by itself when the fingers stop.
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(PAUSE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wheel_is_not_fingers() {
        use MouseWheelSource::Unknown;
        let line = |x| by_fingers(MouseWheelUnit::Line, vec2(x, 0.0), Unknown);
        assert_eq!((line(1.0), line(-3.0)), (None, None));
        assert_eq!(line(0.5), Some(vec2(LINE / 2.0, 0.0)));
        let points = vec2(1.0, 0.0);
        assert_eq!(by_fingers(MouseWheelUnit::Point, points, Unknown), Some(points));
        assert_eq!(
            by_fingers(MouseWheelUnit::Line, vec2(0.5, 0.0), MouseWheelSource::Wheel),
            None
        );
    }

    #[test]
    fn only_a_clear_swipe_goes_somewhere_and_once() {
        let run = |steps: &[(f32, f32, f32)]| -> Vec<Command> {
            let mut s = Swipe::default();
            let steps = steps.iter().enumerate();
            steps
                .filter_map(|(i, (x, y, left))| s.step(vec2(*x, *y), *left, 10.0 + i as f64 * 0.02))
                .collect()
        };
        assert_eq!(run(&[(50.0, 1.0, 50.0); 9]), [Command::Back]);
        assert_eq!(run(&[(-50.0, 1.0, -50.0); 9]), [Command::Forward]);
        let mut late = [(50.0, 0.0, 50.0); 9];
        late[0].2 = 0.0;
        assert_eq!(run(&late), [Command::Back]);
        // Up and down with the hand not quite straight, and what a table used.
        assert_eq!(run(&[(20.0, 40.0, 20.0); 20]), []);
        assert_eq!(run(&[(50.0, 0.0, 0.0); 9]), []);
        // Small ones far from each other are not one.
        let mut s = Swipe::default();
        for i in 0..9 {
            assert_eq!(s.step(vec2(50.0, 0.0), 50.0, f64::from(i)), None);
        }
    }
}
