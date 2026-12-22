//! Update dialog and background auto-update polling.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::{WindowAction, apply_window_action, theme};
use ferret_core::format;

use crate::app::App;
use crate::updater::{
    AutoUpdate, DEFAULT_MANIFEST_URL, UpdateEvent, UpdateState, cached_asset_path, can_auto_install,
    install_elevation_warning, select_asset, spawn_restart, start_check, start_download, start_download_with_progress,
    start_install,
};

fn format_version(v: &str) -> String {
    let trimmed = v.trim();
    if trimmed.starts_with('v') || trimmed.starts_with('V') {
        trimmed.to_owned()
    } else {
        format!("v{trimmed}")
    }
}

fn current_version_label() -> String {
    format_version(env!("CARGO_PKG_VERSION"))
}

impl App {
    /// Checks the configured manifest without blocking the UI.
    pub fn check_for_updates(&mut self) {
        if !self.settings.updates.enabled {
            self.update = Some(UpdateState::Info(
                tr("Update checking is disabled in settings.").to_owned(),
            ));
            return;
        }
        let url = self.manifest_url();
        self.update = Some(UpdateState::Checking(start_check(
            url,
            env!("CARGO_PKG_VERSION").to_owned(),
            self.waker.clone(),
        )));
    }

    fn manifest_url(&self) -> String {
        std::env::var("FERRET_UPDATE_MANIFEST")
            .ok()
            .filter(|url| !url.trim().is_empty())
            .or_else(|| {
                let u = self.settings.updates.manifest_url.trim();
                (!u.is_empty()).then(|| u.to_owned())
            })
            .unwrap_or_else(|| DEFAULT_MANIFEST_URL.to_owned())
    }

    /// On launch, when both update switches are on (and not in headless tests):
    /// check once and download + verify any matching update in the background.
    pub fn start_auto_update(&mut self) {
        if self.suppress_window_spawn {
            return;
        }
        let updates = &self.settings.updates;
        if !updates.enabled || !updates.auto {
            return;
        }
        self.auto_update = Some(AutoUpdate::Checking(start_check(
            self.manifest_url(),
            env!("CARGO_PKG_VERSION").to_owned(),
            self.waker.clone(),
        )));
    }

    /// Advances update workers; called from `App::logic`.
    pub fn poll_updates(&mut self, ctx: &egui::Context) {
        self.poll_auto_update(ctx);
        let mut next = None;
        match &self.update {
            Some(UpdateState::Checking(rx)) => {
                if let Ok(event) = rx.try_recv() {
                    next = Some(match event {
                        UpdateEvent::Available(manifest) => {
                            if let Some(asset) = select_asset(&manifest)
                                && let Some(path) = cached_asset_path(asset)
                            {
                                UpdateState::Downloaded {
                                    path,
                                    target_version: Some(manifest.version),
                                    installing: None,
                                }
                            } else {
                                UpdateState::Available {
                                    manifest,
                                    manifest_url: self.manifest_url(),
                                    downloading: None,
                                }
                            }
                        }
                        UpdateEvent::UpToDate => UpdateState::Info(trf!(
                            "You are running the latest version ({current_version_label}).",
                            current_version_label = current_version_label()
                        )),
                        UpdateEvent::Failed(error) => UpdateState::Failed(error),
                        UpdateEvent::Downloaded(_) | UpdateEvent::Installed(_) => {
                            UpdateState::Failed(tr("Unexpected update event.").to_owned())
                        }
                    });
                }
            }
            Some(UpdateState::Available {
                manifest,
                manifest_url,
                downloading: Some(dl),
            }) => {
                if let Ok(event) = dl.rx.try_recv() {
                    next = Some(match event {
                        UpdateEvent::Downloaded(path) => UpdateState::Downloaded {
                            path,
                            target_version: Some(manifest.version.clone()),
                            installing: None,
                        },
                        UpdateEvent::Installed(outcome) => UpdateState::Installed {
                            restart: outcome.restart,
                            restart_exe: outcome.restart_exe,
                            message: outcome.message,
                        },
                        UpdateEvent::Failed(error) => UpdateState::Failed(error),
                        UpdateEvent::Available(_) | UpdateEvent::UpToDate => UpdateState::Available {
                            manifest: manifest.clone(),
                            manifest_url: manifest_url.clone(),
                            downloading: None,
                        },
                    });
                }
            }
            Some(UpdateState::Downloaded {
                path,
                target_version,
                installing: Some(rx),
            }) => {
                if let Ok(event) = rx.try_recv() {
                    next = Some(match event {
                        UpdateEvent::Installed(outcome) => UpdateState::Installed {
                            restart: outcome.restart,
                            restart_exe: outcome.restart_exe,
                            message: outcome.message,
                        },
                        UpdateEvent::Failed(error) => UpdateState::Failed(error),
                        _ => UpdateState::Downloaded {
                            path: path.clone(),
                            target_version: target_version.clone(),
                            installing: None,
                        },
                    });
                }
            }
            _ => {}
        }
        if let Some(next) = next {
            self.update = Some(next);
            ctx.request_repaint();
        }
    }

    fn poll_auto_update(&mut self, ctx: &egui::Context) {
        let next = match &self.auto_update {
            Some(AutoUpdate::Checking(rx)) => match rx.try_recv() {
                Ok(UpdateEvent::Available(manifest)) => match select_asset(&manifest) {
                    Some(asset) => {
                        log::info!("auto-update: downloading {} {}", manifest.version, asset.name);
                        Some(Some(AutoUpdate::Downloading {
                            target_version: manifest.version.clone(),
                            rx: start_download(self.manifest_url(), asset.clone(), self.waker.clone()),
                        }))
                    }
                    None => Some(None),
                },
                Ok(UpdateEvent::Failed(error)) => {
                    log::warn!("auto-update check failed: {error}");
                    Some(None)
                }
                Ok(_) | Err(TryRecvError::Disconnected) => Some(None),
                Err(TryRecvError::Empty) => None,
            },
            Some(AutoUpdate::Downloading { target_version, rx }) => match rx.try_recv() {
                Ok(UpdateEvent::Downloaded(path)) => {
                    if self.update.is_none() {
                        self.update = Some(UpdateState::Downloaded {
                            path,
                            target_version: Some(target_version.clone()),
                            installing: None,
                        });
                        ctx.request_repaint();
                    }
                    Some(None)
                }
                Ok(UpdateEvent::Failed(error)) => {
                    log::warn!("auto-update download failed: {error}");
                    Some(None)
                }
                Ok(_) | Err(TryRecvError::Disconnected) => Some(None),
                Err(TryRecvError::Empty) => None,
            },
            None => return,
        };
        if let Some(state) = next {
            self.auto_update = state;
        }
    }

    pub fn ui_update_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut state) = self.update.take() else {
            return;
        };
        let mut open = true;
        let mut download = None;
        let mut install_path = None;
        let mut restart = false;
        let mut restart_target = None;
        let mut open_folder = None;
        let mut retry_check = false;
        let t = theme::current(ctx);

        Dialog::new("ferret-update", tr("Software Update"), &mut open)
            .width(480.0)
            .show(ctx, |ui| match &mut state {
                UpdateState::Checking(_) => {
                    ui.label(
                        RichText::new(trf!(
                            "Current version: {current_version_label}",
                            current_version_label = current_version_label()
                        ))
                        .size(crate::fonts::size(ui.ctx(), 12.0))
                        .color(t.text_muted),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Checking for updates…"));
                    });
                }
                UpdateState::Available {
                    manifest,
                    manifest_url,
                    downloading,
                } => {
                    ui.label(
                        RichText::new(trf!(
                            "Current: {current_version_label}  ->  New version: {format_version}",
                            current_version_label = current_version_label(),
                            format_version = format_version(&manifest.version)
                        ))
                        .strong(),
                    );
                    if !manifest.notes.is_empty() {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(&manifest.notes)
                                .size(crate::fonts::size(ui.ctx(), 12.0))
                                .color(t.text_muted),
                        );
                    }
                    ui.add_space(8.0);
                    if let Some(dl) = downloading {
                        let (downloaded, total, verifying) = dl.progress.snapshot();
                        if verifying {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(tr("Verifying SHA-256 checksum…"));
                            });
                        } else if total > 0 {
                            let fraction = (downloaded as f32 / total as f32).clamp(0.0, 1.0);
                            let pct = (fraction * 100.0).round() as u32;
                            ui.label(trf!(
                                "Downloading update… {size} / {size2} ({pct}%)",
                                size = format::size(downloaded),
                                size2 = format::size(total),
                                pct = pct
                            ));
                            ui.add_space(4.0);
                            let (bar_rect, _) =
                                ui.allocate_exact_size(egui::vec2(ui.available_width(), 8.0), egui::Sense::hover());
                            ui.painter().rect_filled(bar_rect, 4.0, t.border);
                            if fraction > 0.0 {
                                let fill_w = (bar_rect.width() * fraction).max(8.0).min(bar_rect.width());
                                let fill_rect =
                                    egui::Rect::from_min_size(bar_rect.min, egui::vec2(fill_w, bar_rect.height()));
                                ui.painter().rect_filled(fill_rect, 4.0, t.accent);
                            }
                        } else {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(trf!("Downloading update… {size}", size = format::size(downloaded)));
                            });
                        }
                        ui.ctx().request_repaint_after(Duration::from_millis(100));
                    } else if let Some(asset) = select_asset(manifest) {
                        if let Some(warning) = install_elevation_warning() {
                            Banner::new(&warning).tone(Tone::Warning).show(ui, |_| {});
                            ui.add_space(6.0);
                        }
                        let size_note = if asset.size > 0 {
                            format!("{} ({})", asset.name, format::size(asset.size))
                        } else {
                            asset.name.clone()
                        };
                        ui.label(RichText::new(size_note).font(crate::fonts::monospace(ui.ctx(), 11.5)));
                        ui.add_space(6.0);
                        if Button::new(tr("Download"))
                            .variant(ButtonVariant::Primary)
                            .show(ui)
                            .clicked()
                        {
                            download = Some((manifest_url.clone(), asset.clone()));
                        }
                    } else {
                        ui.label(tr("No package in this release matches this platform."));
                    }
                }
                UpdateState::Downloaded {
                    path,
                    target_version,
                    installing,
                } => {
                    let version_line = match target_version {
                        Some(next) => trf!(
                            "Current: {current_version_label}  ->  Updating to: {format_version}",
                            current_version_label = current_version_label(),
                            format_version = format_version(next)
                        ),
                        None => trf!(
                            "Current version: {current_version_label}",
                            current_version_label = current_version_label()
                        ),
                    };
                    ui.label(RichText::new(version_line).strong());
                    ui.add_space(4.0);
                    ui.label(tr("Update downloaded and SHA-256 checksum verified."));
                    ui.label(
                        RichText::new(path.display().to_string())
                            .font(crate::fonts::monospace(ui.ctx(), 11.0))
                            .color(t.text_muted),
                    );
                    ui.add_space(8.0);
                    if installing.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(tr("Installing update…"));
                        });
                    } else {
                        ui.horizontal(|ui| {
                            if can_auto_install(path)
                                && Button::new(tr("Install Update"))
                                    .variant(ButtonVariant::Primary)
                                    .show(ui)
                                    .clicked()
                            {
                                install_path = Some(path.clone());
                            }
                            if Button::new(tr("Open Downloads Folder"))
                                .variant(ButtonVariant::Secondary)
                                .show(ui)
                                .clicked()
                            {
                                open_folder = Some(path.clone());
                            }
                        });
                    }
                }
                UpdateState::Installed {
                    restart: needs_restart,
                    restart_exe,
                    message,
                } => {
                    ui.label(message.as_str());
                    if *needs_restart {
                        ui.add_space(8.0);
                        if Button::new(tr("Restart Now"))
                            .variant(ButtonVariant::Primary)
                            .show(ui)
                            .clicked()
                        {
                            restart = true;
                            restart_target = restart_exe.clone();
                        }
                    }
                }
                UpdateState::Info(message) => {
                    ui.label(message.as_str());
                }
                UpdateState::Failed(error) => {
                    Banner::new(error).tone(Tone::Danger).show(ui, |_| {});
                    ui.add_space(8.0);
                    if Button::new(tr("Retry"))
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .clicked()
                    {
                        retry_check = true;
                    }
                }
            });

        if let Some((manifest_url, asset)) = download
            && let UpdateState::Available { downloading, .. } = &mut state
        {
            *downloading = Some(start_download_with_progress(manifest_url, asset, self.waker.clone()));
        }
        if let Some(path) = install_path
            && let UpdateState::Downloaded { installing, .. } = &mut state
        {
            *installing = Some(start_install(path, self.waker.clone()));
        }
        if let Some(path) = open_folder
            && let Some(parent) = path.parent()
            && let Err(error) = open::that_detached(parent)
        {
            self.toasts.error(trf!("Cannot open folder: {error}", error = error));
        }
        if restart {
            match spawn_restart(restart_target.as_deref()) {
                Ok(()) => apply_window_action(ctx, WindowAction::Close),
                Err(error) => {
                    state = UpdateState::Failed(error);
                    open = true;
                }
            }
        }
        if retry_check {
            self.check_for_updates();
        } else if open {
            self.update = Some(state);
        }
    }
}
