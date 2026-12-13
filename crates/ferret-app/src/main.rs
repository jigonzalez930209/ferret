// No console window behind the app in Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use std::path::PathBuf;
use std::sync::Arc;

use crisol::{eframe, egui};

fn window_icon() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!("../../../assets/icon-256.png");
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let rgba = img.into_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    Some(Arc::new(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let start = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .and_then(|p| p.canonicalize().ok());
    let mut options = crisol::native_options("Ferret");
    let mut viewport = options
        .viewport
        .with_app_id("ferret")
        .with_min_inner_size([720.0, 480.0]);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    options.viewport = viewport;
    eframe::run_native(
        "Ferret",
        options,
        Box::new(move |cc| Ok(Box::new(ferret_app::App::new(&cc.egui_ctx, start)))),
    )
}
