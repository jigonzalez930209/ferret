//! Where the parts of the window go. As crisol's workbench, with other limits for the side
//! panels: the files can be left a fifth of the window, for a viewer as large as wanted.
use crisol::app::{
    BOTTOM_PANEL, BOTTOM_PANEL_MIN_HEIGHT, RIGHT_PANEL, SIDEBAR_PANEL, STATUS_BAR_PANEL, TAB_STRIP_PANEL,
    TITLE_BAR_PANEL, WorkbenchApp,
};
use crisol::egui::{self, CentralPanel, Frame, Panel};
use crisol::metrics::{STATUS_HEIGHT, TAB_HEIGHT, TITLE_HEIGHT};

use crate::app::App;
use crate::commands::Command;
use crate::terminal::HEIGHTS;

/// The least the files keep, as a part of the window.
pub const FILES_PART: f32 = 1.0 / 5.0;
/// The least of the sidebar, as a part of the window.
pub const SIDEBAR_PART: f32 = 1.0 / 20.0;
const PREVIEW_LEAST: f32 = 180.0;

/// The widths of the sidebar and the previewer in a window `window` wide, from the ones
/// that are wanted. Zero is a panel that is not shown.
pub fn widths(window: f32, sidebar: f32, preview: f32) -> (f32, f32) {
    let files = window * FILES_PART;
    let least_side = if sidebar > 0.0 { window * SIDEBAR_PART } else { 0.0 };
    let least_preview = if preview > 0.0 { PREVIEW_LEAST } else { 0.0 };
    // The sidebar stays as it is while the previewer is widened, and the other way round.
    let most_side = (window - files - least_preview).max(least_side);
    let sidebar = sidebar.clamp(least_side, most_side);
    let most_preview = (window - files - sidebar).max(least_preview);
    (sidebar, preview.clamp(least_preview, most_preview))
}

pub(crate) fn show(ui: &mut egui::Ui, app: &mut App) -> Vec<Command> {
    crisol::ensure_undecorated(ui.ctx());
    crisol::handle_window_edges(ui.ctx());
    let mut commands = Vec::new();
    if app.title_bar_visible() {
        Panel::top(TITLE_BAR_PANEL)
            .exact_size(TITLE_HEIGHT)
            .show(ui, |ui| commands.extend(app.title_bar(ui)));
    }
    let sidebar = if app.sidebar_visible() {
        app.sidebar_width()
    } else {
        0.0
    };
    let preview = if app.right_panel_visible() {
        app.right_panel_width()
    } else {
        0.0
    };
    let (sidebar, preview) = widths(ui.available_width(), sidebar, preview);
    if sidebar > 0.0 {
        let fill = ui.visuals().window_fill;
        // Their own handles change the widths: see `ui_sidebar` and `ui_preview`.
        Panel::left(SIDEBAR_PANEL)
            .resizable(false)
            .exact_size(sidebar)
            .frame(Frame::new().fill(fill))
            .show(ui, |ui| commands.extend(app.sidebar(ui)));
    }
    if preview > 0.0 {
        let fill = ui.visuals().window_fill;
        Panel::right(RIGHT_PANEL)
            .resizable(false)
            .exact_size(preview)
            .frame(Frame::new().fill(fill).inner_margin(8))
            .show(ui, |ui| commands.extend(app.right_panel(ui)));
    }
    if app.tab_strip_visible() {
        Panel::top(TAB_STRIP_PANEL)
            .exact_size(TAB_HEIGHT)
            .show(ui, |ui| commands.extend(app.tab_strip(ui)));
    }
    if app.status_bar_visible() {
        Panel::bottom(STATUS_BAR_PANEL)
            .exact_size(STATUS_HEIGHT)
            .show(ui, |ui| commands.extend(app.status_bar(ui)));
    }
    if app.bottom_panel_visible() {
        let max = (ui.available_height() * 0.6).max(BOTTOM_PANEL_MIN_HEIGHT);
        let height = app.bottom_panel_height().clamp(BOTTOM_PANEL_MIN_HEIGHT, max);
        let fill = ui.visuals().window_fill;
        Panel::bottom(BOTTOM_PANEL)
            .resizable(true)
            .default_size(height)
            .size_range(BOTTOM_PANEL_MIN_HEIGHT..=max)
            .frame(Frame::new().fill(fill).inner_margin(8))
            .show(ui, |ui| commands.extend(app.bottom_panel(ui)));
    }
    if app.terminal.open {
        // What the files keep is theirs before the terminal takes more.
        let max = (ui.available_height() - 140.0).max(f32::from(*HEIGHTS.start()));
        let height = f32::from(app.settings.terminal_height).clamp(f32::from(*HEIGHTS.start()), max);
        let fill = ui.visuals().window_fill;
        let shown = Panel::bottom("ferret-terminal-panel")
            .resizable(true)
            .default_size(height)
            .size_range(f32::from(*HEIGHTS.start())..=max)
            .frame(Frame::new().fill(fill))
            .show(ui, |ui| {
                app.terminal_panel(ui);
                ui.allocate_space(ui.available_size());
            });
        let now = shown.response.rect.height().round() as u16;
        if HEIGHTS.contains(&now) && now != app.settings.terminal_height && !ui.input(|i| i.pointer.any_down()) {
            app.settings.terminal_height = now;
            app.save_settings();
        }
    }
    CentralPanel::default().show(ui, |ui| commands.extend(app.central(ui)));
    commands.extend(app.overlays(ui));
    commands
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_keep_a_fifth_and_the_sidebar_a_twentieth() {
        assert_eq!(widths(2000.0, 240.0, 300.0), (240.0, 300.0));
        assert_eq!(widths(2000.0, 1.0, 5000.0), (100.0, 1500.0));
        assert_eq!(widths(2000.0, 5000.0, 300.0), (1420.0, 180.0));
        assert_eq!(widths(2000.0, 0.0, 5000.0), (0.0, 1600.0));
    }
}
