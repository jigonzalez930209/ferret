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
    let mut definitions = FontDefinitions::default();
    for data in definitions.font_data.values_mut() {
        let tweaked = Arc::make_mut(data);
        tweaked.tweak = crisp(tweaked.tweak.clone());
    }
    let catalog = system::shared();
    catalog.install_ui_faces(&mut definitions);
    ctx.set_fonts(definitions);
    // Replaces any previously registered provider, so a second install does not
    // stack fallbacks. FontDefinitions stay the head of every chain.
    ctx.set_font_providers(vec![catalog]);
}

/// `points` at the current text size, rounded so the em box is a whole number of device pixels.
pub fn size(ctx: &Context, points: f32) -> f32 {
    snap_to_pixels(crisol::style::get(ctx).font_size(points), ctx.pixels_per_point())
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

/// Snap stems to whole pixels. The egui default keeps advance widths linear and
/// draws every glyph the same way regardless of where it sits, which leaves
/// vertical strokes covering two pixels.
pub(crate) fn crisp(existing: FontTweak) -> FontTweak {
    FontTweak {
        hinting: Some(true),
        subpixel_binning: Some(false),
        hinting_target: HintingTarget::Smooth(SmoothHinting {
            light: false,
            symmetric_rendering: false,
            preserve_linear_metrics: false,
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
