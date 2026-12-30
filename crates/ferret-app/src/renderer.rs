//! Opens the window with the renderer the machine can run and installs the
//! borderless window frame hook on Windows.
//!
//! Ferret draws with OpenGL (`glow`). Windows machines without a working OpenGL 2 driver
//! (virtual machines, remote desktops, missing GPU drivers) only offer OpenGL 1.1, so there a
//! failed start is retried with `wgpu` on Direct3D 12, which Windows can run in software.
//! The Windows 7 build has no Direct3D 12 and leaves the fallback out.

use std::sync::{Arc, Mutex};

use crisol::eframe::{self, NativeOptions, Renderer};
use crisol::egui;

/// Makes the application, once there is a window.
pub(crate) type Make = Box<dyn FnOnce(&egui::Context) -> ferret_app::App + Send>;

/// Run the application, falling back to another renderer where the platform has one.
pub(crate) fn run(options: impl Fn() -> NativeOptions, make: Make) -> eframe::Result {
    let slot = Arc::new(Mutex::new(Some(make)));
    let first = attempt(options(), Renderer::Glow, &slot);
    #[cfg(all(windows, not(target_vendor = "win7")))]
    if let Err(error) = &first
        && slot.lock().is_ok_and(|launch| launch.is_some())
    {
        log::warn!("OpenGL is unavailable ({error}); retrying with Direct3D (wgpu)");
        return attempt(options(), Renderer::Wgpu, &slot);
    }
    first
}

fn attempt(mut options: NativeOptions, renderer: Renderer, slot: &Arc<Mutex<Option<Make>>>) -> eframe::Result {
    options.renderer = renderer;
    // Direct3D gives windows that are always solid.
    let can_see_through = renderer == Renderer::Glow;
    let see_through = can_see_through && options.viewport.transparent == Some(true);
    options.viewport.transparent = Some(see_through);
    let slot = slot.clone();
    eframe::run_native(
        "Ferret",
        options,
        Box::new(move |cc| {
            let make = slot
                .lock()
                .ok()
                .and_then(|mut launch| launch.take())
                .ok_or("the application was already started")?;
            crisol::start_window_frame(cc);
            log::info!("renderer={renderer}");
            let mut app = make(&cc.egui_ctx);
            app.see_through = see_through;
            app.can_see_through = can_see_through;
            Ok(Box::new(app))
        }),
    )
}
