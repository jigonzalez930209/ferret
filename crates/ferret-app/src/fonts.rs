//! Font sizes that follow the text size chosen in the settings.
//!
//! Every size in the app is written at 100 % and goes through here, so the "Text size"
//! setting (crisol's `WorkbenchStyle::text_scale`) reaches labels, previews and menus
//! alike.

use crisol::egui::{Context, FontId};

/// `points` at the current text size.
pub fn size(ctx: &Context, points: f32) -> f32 {
    crisol::style::get(ctx).font_size(points)
}

/// The proportional font of `points` at the current text size.
pub fn proportional(ctx: &Context, points: f32) -> FontId {
    FontId::proportional(size(ctx, points))
}

/// The monospace font of `points` at the current text size.
pub fn monospace(ctx: &Context, points: f32) -> FontId {
    FontId::monospace(size(ctx, points))
}

/// `text` laid out on one line, cut with "…" when wider than `width`.
pub fn one_line(
    ui: &crisol::egui::Ui,
    text: &str,
    font: FontId,
    color: crisol::egui::Color32,
    width: f32,
) -> std::sync::Arc<crisol::egui::Galley> {
    use crisol::egui::text::{LayoutJob, TextFormat, TextWrapping};
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping::truncate_at_width(width.max(1.0));
    ui.fonts_mut(|f| f.layout_job(job))
}
