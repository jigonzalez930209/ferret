// No console window behind the app in Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use std::path::PathBuf;

use crisol::eframe;

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let start = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .and_then(|p| p.canonicalize().ok());
    let mut options = crisol::native_options("Ferret");
    options.viewport = options
        .viewport
        .with_app_id("ferret")
        .with_min_inner_size([720.0, 480.0]);
    eframe::run_native(
        "Ferret",
        options,
        Box::new(move |cc| Ok(Box::new(ferret_app::App::new(&cc.egui_ctx, start)))),
    )
}
