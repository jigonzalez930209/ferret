// No console window behind the app in Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod renderer;

use std::path::PathBuf;
use std::sync::Arc;

use crisol::{eframe, egui};
use ferret_core::chooser;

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
    // Also what an update runs to see whether the new program works here.
    if std::env::args_os().nth(1).is_some_and(|a| a == "--version") {
        use std::io::Write;
        let _ = writeln!(std::io::stdout(), "ferret-rs {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    // A second Ferret holds the menu that other programs add to Windows.
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == ferret_core::shell_menu::ARGUMENT)
    {
        let done = ferret_core::shell_menu::serve();
        if let Err(e) = &done {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "{e}");
        }
        std::process::exit(i32::from(done.is_err()));
    }
    // For scripts, and for the uninstallers: without them folders would open with nothing.
    if let Some(done) = std::env::args_os().nth(1).and_then(|a| folders(&a)) {
        if let Err(e) = &done {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "{e}");
        }
        std::process::exit(i32::from(done.is_err()));
    }
    #[cfg(target_os = "linux")]
    if let Some(serve) = std::env::args_os().nth(1).and_then(|a| service(&a)) {
        let done = ferret_core::platform::this_program()
            .map_err(|e| e.to_string())
            .and_then(|exe| serve(&exe));
        if let Err(e) = &done {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "{e}");
        }
        std::process::exit(i32::from(done.is_err()));
    }
    // Kept in memory too, for the diagnostic report.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn"))
        .format(|out, record| {
            use std::io::Write;
            let line = format!("{} {}: {}", record.level(), record.target(), record.args());
            ferret_app::diagnostics::remember(line.clone());
            writeln!(out, "{line}")
        })
        .init();
    if let Some(dir) = ferret_core::settings::config_dir() {
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(exe) = ferret_app::updater::current_exe_path()
            && ferret_app::updater::safety::on_start(&dir, &exe)
            && ferret_app::updater::spawn_restart(Some(&exe)).is_ok()
        {
            return Ok(());
        }
        ferret_app::diagnostics::install_crash_log(dir);
        // Asks the bus and the desktop: not before the window.
        std::thread::spawn(ferret_core::default_manager::repair);
    }
    // Another program wants a file: what it asks comes in one line.
    let request = match std::env::args_os().nth(1) {
        Some(a) if a == chooser::ARGUMENT => {
            let mut line = String::new();
            let read = std::io::stdin().read_line(&mut line).map_err(|e| e.to_string());
            match read.and_then(|_| serde_json::from_str::<chooser::Request>(&line).map_err(|e| e.to_string())) {
                Ok(request) => Some(request),
                Err(e) => {
                    log::error!("cannot understand what is asked: {e}");
                    std::process::exit(2);
                }
            }
        }
        _ => None,
    };
    let start = std::env::args_os()
        .nth(1)
        .map(whole_drive)
        .map(address)
        .and_then(|p| p.canonicalize().ok())
        .map(|p| ferret_core::places::strip_verbatim(&p));
    let initial_settings = ferret_core::settings::load();
    {
        use ferret_core::i18n::{self, Language};
        i18n::set(Language::of_setting(&initial_settings.language));
    }
    let icon = window_icon();
    let title = request.as_ref().map(|r| r.title.clone()).filter(|t| !t.is_empty());
    let chooses = request.is_some();
    let make_options = || {
        let mut options = crisol::native_options(title.as_deref().unwrap_or("Ferret"));
        let mut viewport = options
            .viewport
            .with_app_id("io.github.jigonzalez930209.ferret")
            .with_transparent(initial_settings.window_opacity < 100)
            .with_min_inner_size([720.0, 480.0]);
        if chooses {
            viewport = viewport.with_inner_size([1040.0, 700.0]);
        } else {
            viewport = as_it_was(viewport, &initial_settings);
        }
        if let Some(icon) = icon.clone() {
            viewport = viewport.with_icon(icon);
        }
        options.viewport = viewport;
        options
    };
    let Some(request) = request else {
        return renderer::run(make_options, Box::new(move |ctx| ferret_app::App::new(ctx, start)));
    };
    let slot = ferret_app::chooser_ui::Slot::default();
    let answer = slot.clone();
    let done = renderer::run(
        make_options,
        Box::new(move |ctx| {
            let config = ferret_core::settings::config_dir();
            let mut app = ferret_app::App::to_choose(ctx, request, config, slot);
            app.system_clipboard = true;
            app
        }),
    );
    if done.is_ok() {
        use std::io::Write;
        let answer = answer.lock().ok().and_then(|mut a| a.take()).unwrap_or_default();
        let text = serde_json::to_string(&answer).unwrap_or_default();
        let _ = writeln!(std::io::stdout(), "{text}");
    }
    done
}

/// Where and how big the window was the last time.
fn as_it_was(mut viewport: egui::ViewportBuilder, settings: &ferret_core::settings::Settings) -> egui::ViewportBuilder {
    if let Some([w, h]) = settings.window_size {
        viewport = viewport.with_inner_size([f32::from(w.max(720)), f32::from(h.max(480))]);
    }
    if let Some([x, y]) = settings.window_pos
        && (-10_000..=20_000).contains(&x)
        && (-10_000..=20_000).contains(&y)
    {
        viewport = viewport.with_position([x as f32, y as f32]);
    }
    if settings.window_maximized {
        viewport = viewport.with_maximized(true);
    }
    viewport
}

/// Windows gives a drive as `"C:\"`, where the bar takes the quote with it: `C:"`.
fn whole_drive(arg: std::ffi::OsString) -> std::ffi::OsString {
    match arg.to_str().and_then(|a| a.strip_suffix('"')) {
        Some(drive) if cfg!(windows) => format!("{drive}\\").into(),
        _ => arg,
    }
}

/// The desktop gives a folder as an address: `file:///home/me`.
fn address(arg: std::ffi::OsString) -> PathBuf {
    #[cfg(target_os = "linux")]
    if let Some(path) = arg
        .to_str()
        .filter(|a| a.starts_with("file://"))
        .and_then(ferret_core::show_items::path_of)
    {
        return path;
    }
    PathBuf::from(arg)
}

#[cfg(target_os = "linux")]
type Serve = fn(&std::path::Path) -> Result<(), String>;

/// What the bus of the desktop starts.
#[cfg(target_os = "linux")]
fn service(arg: &std::ffi::OsStr) -> Option<Serve> {
    use ferret_core::{file_portal, show_items};
    match arg.to_str()? {
        show_items::ARGUMENT => Some(show_items::serve),
        file_portal::ARGUMENT => Some(file_portal::serve),
        _ => None,
    }
}

fn folders(arg: &std::ffi::OsStr) -> Option<Result<(), String>> {
    use ferret_core::default_manager as manager;
    match arg.to_str()? {
        "--take-folders" => Some(manager::make_default()),
        "--give-back-folders" => Some(manager::give_back()),
        "--take-file-window" => Some(manager::take_file_window()),
        "--give-back-file-window" => Some(manager::give_back_file_window()),
        "--uninstalling" => Some(manager::leaving()),
        _ => None,
    }
}
