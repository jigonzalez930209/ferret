//! Fast, lightweight micro-animations:
//! - Window launch flight when double-clicking a folder in the previewer
//! - Click ripples on key actions (rescan, mode switches, folder launch)
//! - Row highlight pulse on newly created/renamed items
//! - Gentle scale-in on map mode transitions
//!
//! All animations respect `reduced_motion` and request repaints only while active.
use ferret_core::i18n::tr;
use std::path::{Path, PathBuf};

use crisol::egui::{self, Color32, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use crisol::theme;

/// Smooth deceleration curve in `[0.0, 1.0]`.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[derive(Clone, Debug)]
pub struct WindowLaunch {
    pub path: PathBuf,
    pub label: String,
    pub from: Rect,
    pub started: f64,
    pub duration: f64,
}

#[derive(Clone, Debug)]
struct ClickRipple {
    center: Pos2,
    started: f64,
    duration: f64,
    color: Color32,
}

#[derive(Clone, Debug)]
struct RowPulse {
    path: PathBuf,
    started: f64,
    duration: f64,
}

#[derive(Default)]
pub struct Animations {
    launch: Option<WindowLaunch>,
    ripples: Vec<ClickRipple>,
    pulses: Vec<RowPulse>,
    map_entered: Option<f64>,
}

impl Animations {
    pub fn is_launching(&self) -> bool {
        self.launch.is_some()
    }

    pub fn start_window_launch(&mut self, path: PathBuf, label: String, from: Rect, now: f64) {
        self.launch = Some(WindowLaunch {
            path,
            label,
            from,
            started: now,
            duration: 0.22,
        });
    }

    pub fn ripple(&mut self, center: Pos2, color: Color32, now: f64) {
        self.ripples.push(ClickRipple {
            center,
            started: now,
            duration: 0.22,
            color,
        });
    }

    pub fn pulse_row(&mut self, path: PathBuf, now: f64) {
        self.pulses.retain(|p| p.path != path);
        self.pulses.push(RowPulse {
            path,
            started: now,
            duration: 0.38,
        });
    }

    pub fn pulse_alpha(&self, path: &Path, now: f64, reduced_motion: bool) -> Option<f32> {
        if reduced_motion {
            return None;
        }
        let pulse = self.pulses.iter().find(|p| p.path == path)?;
        let elapsed = (now - pulse.started).max(0.0);
        if elapsed >= pulse.duration {
            return None;
        }
        let t = (elapsed / pulse.duration) as f32;
        Some(1.0 - ease_out_cubic(t))
    }

    pub fn trigger_map_enter(&mut self, now: f64) {
        self.map_entered = Some(now);
    }

    pub fn map_scale(&mut self, now: f64, reduced_motion: bool) -> (f32, bool) {
        if reduced_motion {
            self.map_entered = None;
            return (1.0, false);
        }
        let Some(started) = self.map_entered else {
            return (1.0, false);
        };
        let duration = 0.16;
        let elapsed = (now - started).max(0.0);
        if elapsed >= duration {
            self.map_entered = None;
            return (1.0, false);
        }
        let k = ease_out_cubic((elapsed / duration) as f32);
        (0.94 + 0.06 * k, true)
    }

    /// Paints active foreground ripples and window-launch flight.
    /// Returns `Some(path)` when a window launch finishes and should be opened.
    pub fn paint_overlays(&mut self, ctx: &egui::Context, reduced_motion: bool) -> Option<PathBuf> {
        let now = ctx.input(|i| i.time);
        let t = theme::current(ctx);
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, egui::Id::unique("ferret-anim-layer")));

        self.pulses.retain(|p| !reduced_motion && now - p.started < p.duration);

        let mut active = !self.pulses.is_empty();

        // Click ripples
        self.ripples.retain(|r| {
            if reduced_motion {
                return false;
            }
            let elapsed = (now - r.started).max(0.0);
            if elapsed >= r.duration {
                return false;
            }
            let p = ease_out_cubic((elapsed / r.duration) as f32);
            let radius = 6.0 + 16.0 * p;
            let alpha = 0.65 * (1.0 - p);
            painter.circle_stroke(r.center, radius, Stroke::new(1.8, r.color.gamma_multiply(alpha)));
            true
        });
        active |= !self.ripples.is_empty();

        // Window launch flight
        let mut launched = None;
        if let Some(launch) = self.launch.take() {
            if reduced_motion {
                launched = Some(launch.path);
            } else {
                let elapsed = (now - launch.started).max(0.0);
                let raw = (elapsed / launch.duration) as f32;
                if raw >= 1.0 {
                    launched = Some(launch.path);
                } else {
                    active = true;
                    let p = ease_out_cubic(raw);
                    let screen = ctx.content_rect();
                    let target_w = (screen.width() * 0.45).clamp(240.0, 420.0);
                    let target_h = (screen.height() * 0.42).clamp(160.0, 280.0);
                    let target = Rect::from_center_size(screen.center(), vec2(target_w, target_h));

                    // Lerp from clicked folder row to centered mini-window preview.
                    let rect =
                        Rect::from_min_max(launch.from.min.lerp(target.min, p), launch.from.max.lerp(target.max, p));
                    let fade = if raw > 0.8 { 1.0 - (raw - 0.8) / 0.2 } else { 1.0 };

                    // Expanding halo around the origin row.
                    let halo_pad = 12.0 * p;
                    painter.rect_stroke(
                        launch.from.expand(halo_pad),
                        6.0,
                        Stroke::new(1.5, t.accent.gamma_multiply(0.55 * (1.0 - p))),
                        StrokeKind::Outside,
                    );

                    // Flying mini-window card.
                    let card_fill = t.surface_raised.gamma_multiply(0.94 * fade);
                    let card_stroke = Stroke::new(2.0, t.accent.gamma_multiply(fade));
                    painter.rect_filled(rect, 8.0, card_fill);
                    painter.rect_stroke(rect, 8.0, card_stroke, StrokeKind::Inside);

                    // Mini title-bar strip + label when wide enough.
                    let bar_h = (22.0 * p).max(6.0).min(rect.height() * 0.35);
                    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), bar_h));
                    painter.rect_filled(bar, 6.0, t.accent.gamma_multiply(0.18 * fade));
                    if rect.width() >= 110.0 && rect.height() >= 48.0 {
                        let title = crate::fonts::proportional(ctx, 13.0);
                        painter.text(
                            pos2(rect.center().x, rect.center().y - 6.0),
                            egui::Align2::CENTER_CENTER,
                            &launch.label,
                            title,
                            t.text.gamma_multiply(fade),
                        );
                        let sub = crate::fonts::proportional(ctx, 11.0);
                        painter.text(
                            pos2(rect.center().x, rect.center().y + 12.0),
                            egui::Align2::CENTER_CENTER,
                            tr("Opening new window…"),
                            sub,
                            t.text_muted.gamma_multiply(fade),
                        );
                    }
                    self.launch = Some(launch);
                }
            }
        }

        if active {
            ctx.request_repaint();
        }
        launched
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_cubic_bounds() {
        assert_eq!(ease_out_cubic(-1.0), 0.0);
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert!(ease_out_cubic(0.5) > 0.5);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_cubic(2.0), 1.0);
    }

    #[test]
    fn window_launch_completes_and_respects_reduced_motion() {
        let ctx = egui::Context::default();
        let mut anim = Animations::default();
        let path = PathBuf::from("/tmp/folder");
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(120.0, 24.0));

        // Reduced motion completes immediately.
        anim.start_window_launch(path.clone(), "folder".into(), rect, 0.0);
        assert!(anim.is_launching());
        assert_eq!(anim.paint_overlays(&ctx, true), Some(path.clone()));
        assert!(!anim.is_launching());

        // Normal motion stays active at t=0 and completes once time passes duration.
        ctx.input_mut(|i| i.time = 0.0);
        anim.start_window_launch(path.clone(), "folder".into(), rect, 0.0);
        assert_eq!(anim.paint_overlays(&ctx, false), None);
        assert!(anim.is_launching());

        ctx.input_mut(|i| i.time = 0.5);
        assert_eq!(anim.paint_overlays(&ctx, false), Some(path));
        assert!(!anim.is_launching());
    }
}
