//! Font sizes snapped onto whole device pixels, and system faces whose stems
//! sit on that grid.
//!
//! egui's bundled proportional face is Ubuntu Light, and its default hinter
//! leaves strokes between pixels. Every face Ferret installs — the desktop UI
//! font on Windows, macOS and Linux, and any later face picked up so a missing
//! character can still be drawn — uses the same grid-fitting hinting. Sizes are
//! rounded so the em box is a whole number of physical pixels.

mod system;

use std::sync::Arc;

use crisol::egui::epaint::text::{HintingTarget, SmoothHinting};
use crisol::egui::{Context, FontDefinitions, FontId, FontTweak};

/// Install desktop UI fonts, grid-fitting hinting, and a fallback that can
/// supply any character the UI face does not have. Call once, before the first frame.
pub fn install(ctx: &Context) {
    install_named(ctx, "", "");
}

/// The same with the families the user chose; an empty or missing one is the system's.
pub fn install_named(ctx: &Context, ui: &str, mono: &str) {
    let mut definitions = FontDefinitions::default();
    for data in definitions.font_data.values_mut() {
        let tweaked = Arc::make_mut(data);
        tweaked.tweak = crisp(tweaked.tweak.clone());
    }
    let catalog = system::shared();
    catalog.install_ui_faces(&mut definitions, ui, mono);
    ctx.set_fonts(definitions);
    // Replaces any previously registered provider, so a second install does not
    // stack fallbacks. FontDefinitions stay the head of every chain.
    ctx.set_font_providers(vec![catalog]);
}

/// Installed families, sorted; only the fixed-width ones with `mono`.
pub fn families(mono: bool) -> Vec<String> {
    system::shared().families(mono)
}

fn area_id() -> crisol::egui::Id {
    crisol::egui::Id::unique("ferret::fonts::area")
}

/// Draws a part of the window with its own text size, in percent of the rest.
pub fn area<R>(ui: &mut crisol::egui::Ui, percent: u16, draw: impl FnOnce(&mut crisol::egui::Ui) -> R) -> R {
    let factor = (f32::from(percent) / 100.0).clamp(0.75, 1.5);
    if percent == 100 {
        return draw(ui);
    }
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    for font in ui.style_mut().text_styles.values_mut() {
        font.size = snap_to_pixels(font.size * factor, ppp);
    }
    ctx.data_mut(|d| d.insert_temp(area_id(), factor));
    let out = draw(ui);
    ctx.data_mut(|d| d.remove::<f32>(area_id()));
    out
}

/// `points` at the current text size, rounded so the em box is a whole number of device pixels.
pub fn size(ctx: &Context, points: f32) -> f32 {
    let area = ctx.data(|d| d.get_temp::<f32>(area_id())).unwrap_or(1.0);
    snap_to_pixels(crisol::style::get(ctx).font_size(points) * area, ctx.pixels_per_point())
}

/// The proportional font of `points` at the current text size.
pub fn proportional(ctx: &Context, points: f32) -> FontId {
    FontId::proportional(size(ctx, points))
}

/// The monospace font of `points` at the current text size.
pub fn monospace(ctx: &Context, points: f32) -> FontId {
    FontId::monospace(size(ctx, points))
}

/// Round egui's text styles onto the same pixel grid. Theme changes rewrite those
/// sizes, so call this again afterwards. A scale change (DPI, interface zoom) does too.
pub fn snap_text_styles(ctx: &Context) {
    let ppp = ctx.pixels_per_point();
    ctx.data_mut(|data| data.insert_temp(scale_id(), ppp));
    ctx.all_styles_mut(|style| {
        for font in style.text_styles.values_mut() {
            font.size = snap_to_pixels(font.size, ppp);
        }
    });
}

/// Re-snap after the window scale arrives or changes, when the theme did not just reset the styles.
pub fn snap_if_scale_changed(ctx: &Context) {
    let ppp = ctx.pixels_per_point();
    let previous = ctx.data(|data| data.get_temp::<f32>(scale_id()));
    if previous != Some(ppp) {
        snap_text_styles(ctx);
    }
}

/// `points` such that `points * pixels_per_point` is a whole pixel (at least one).
pub fn snap_to_pixels(points: f32, pixels_per_point: f32) -> f32 {
    if !points.is_finite() || !pixels_per_point.is_finite() || pixels_per_point <= 0.0 {
        return points;
    }
    (points * pixels_per_point).round().max(1.0) / pixels_per_point
}

/// A single-line field as tall as a toolbar icon, with the glyphs centered in the box.
pub fn field(text: &mut String) -> crisol::egui::TextEdit<'_> {
    crisol::egui::TextEdit::singleline(text)
        .align(crisol::egui::Align2::LEFT_CENTER)
        .margin(crisol::egui::Margin::symmetric(8, 0))
        .min_size(crisol::egui::vec2(0.0, 28.0))
}

/// `text` laid out on one line, cut with "…" when wider than `width`.
pub fn one_line(
    ui: &crisol::egui::Ui,
    text: &str,
    font: FontId,
    color: crisol::egui::Color32,
    width: f32,
) -> Arc<crisol::egui::Galley> {
    use crisol::egui::text::{LayoutJob, TextFormat, TextWrapping};
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping::truncate_at_width(width.max(1.0));
    ui.fonts_mut(|f| f.layout_job(job))
}

fn scale_id() -> crisol::egui::Id {
    crisol::egui::Id::unique("ferret::fonts::pixels_per_point")
}

/// Smooth anti-aliased hinting with subpixel positioning: keeps vertical stems
/// legible while preserving curved/diagonal outlines and even spacing at 1x DPI.
pub(crate) fn crisp(existing: FontTweak) -> FontTweak {
    FontTweak {
        hinting: Some(true),
        subpixel_binning: Some(true),
        hinting_target: HintingTarget::Smooth(SmoothHinting {
            light: true,
            symmetric_rendering: true,
            preserve_linear_metrics: true,
        }),
        ..existing
    }
}

#[cfg(test)]
mod tests {
    use super::snap_to_pixels;

    #[test]
    fn sizes_land_on_whole_device_pixels() {
        assert_eq!(snap_to_pixels(12.0, 1.0), 12.0);
        assert_eq!(snap_to_pixels(12.5, 1.0), 13.0);
        let at_125 = snap_to_pixels(14.0, 1.25);
        let pixels = at_125 * 1.25;
        assert!((pixels - pixels.round()).abs() < 1e-4, "{pixels}");
        assert!(snap_to_pixels(f32::NAN, 1.0).is_nan());
        assert_eq!(snap_to_pixels(12.0, 0.0), 12.0);
    }
}
