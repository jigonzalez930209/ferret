//! Floating dialogs with one compact close mark.
//!
//! egui's own window close control draws an "X" from corner to corner of the
//! title-bar button, in the focus color, so it reads as a wide blue cross.
//! These windows hide that bar and use the same small gray glyph as the modals.

use crisol::egui;
use crisol::theme;
use ferret_core::i18n::tr;

/// Shows a window. `open` becomes false when the close mark is clicked.
/// The window stays movable by dragging its surface.
pub fn show<R>(
    ctx: &egui::Context,
    id: egui::Id,
    title: &str,
    open: &mut bool,
    configure: impl FnOnce(egui::Window<'_>) -> egui::Window<'_>,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<egui::InnerResponse<R>> {
    let window = configure(
        egui::Window::new(title)
            .id(id)
            .title_bar(false)
            .collapsible(false)
            .frame(crisol::dialog_frame(ctx)),
    );
    let mut close = false;
    let shown = window.show(ctx, |ui| {
        close = header(ui, title);
        body(ui)
    });
    if close {
        *open = false;
    }
    shown.and_then(|r| {
        r.inner.map(|inner| egui::InnerResponse {
            inner,
            response: r.response,
        })
    })
}

/// Title on the left, a 22 pt close mark on the right. Returns true when it was clicked.
fn header(ui: &mut egui::Ui, title: &str) -> bool {
    let t = theme::current(ui.ctx());
    let width = ui.available_width();
    let side = 22.0;
    let gap = ui.spacing().item_spacing.x;
    let mut close = false;
    // Painted, not a `Label`: the window already carries this title, and a second
    // widget with the same name makes "is this dialog open?" match twice.
    let row = ui
        .horizontal(|ui| {
            ui.set_min_width(width);
            let title_w = (width - side - gap).max(0.0);
            let galley = crate::fonts::one_line(ui, title, crate::fonts::proportional(ui.ctx(), 15.0), t.text, title_w);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(title_w, side), egui::Sense::hover());
            ui.painter().galley(
                egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
                galley,
                t.text,
            );
            close = crisol::close_glyph(ui, 14.0, tr("Close"));
        })
        .response;
    ui.painter().hline(
        row.rect.x_range(),
        row.rect.bottom() + 6.0,
        egui::Stroke::new(1.0, t.border),
    );
    ui.add_space(12.0);
    close
}
