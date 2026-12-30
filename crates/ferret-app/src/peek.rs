//! What is in a folder, shown while the mouse rests on it.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crisol::egui::{self, RichText, Sense, Vec2};
use crisol::theme;
use ferret_core::entry::{Entry, Sort, list_dir, sort_with};
use ferret_core::i18n::tr;
use ferret_core::worker::{self, Job};
use ferret_core::{format, trf};

use crate::app::App;

const WAIT: Duration = Duration::from_millis(800);
const SHOWN: usize = 8;

type Found = Result<(Vec<Entry>, usize), String>;

#[derive(Default)]
pub struct Peek {
    /// The folder below the mouse, and since when it rests there.
    over: Option<(PathBuf, Instant)>,
    /// The picture of the window that saw it last.
    seen: u64,
    job: Option<Job<Found>>,
    found: Option<Found>,
}

impl Peek {
    /// What is known of the folder looked into is old, if it is one of these.
    pub(crate) fn forget(&mut self, change: &ferret_core::watch::Change) {
        if self.over.as_ref().is_some_and(|(folder, _)| change.touches(folder)) {
            *self = Self::default();
        }
    }
}

impl App {
    /// The mouse is over a folder of the list.
    pub(crate) fn peek_over(&mut self, ui: &egui::Ui, folder: &Path) {
        let ctx = ui.ctx();
        // Not on a server or in an archive: each look would be a wait there.
        let busy = !self.settings.peek_folders
            || self.tab().location.server().is_some()
            || self.tab().location.archive().is_some()
            || self.marquee.is_some()
            || self.dnd.drag_kind().is_some()
            || egui::Popup::is_any_open(ctx)
            || ctx.input(|i| i.pointer.any_down());
        if busy {
            self.peek = Peek::default();
            return;
        }
        let frame = ctx.cumulative_frame_nr();
        let left = self.peek.seen + 1 < frame;
        self.peek.seen = frame;
        let same = self.peek.over.as_ref().is_some_and(|(p, _)| p == folder);
        let moving = self.peek.found.is_none() && ctx.input(|i| i.pointer.is_moving());
        if !same || left || moving {
            self.peek = Peek {
                over: Some((folder.to_path_buf(), Instant::now())),
                seen: frame,
                ..Peek::default()
            };
        }
        let rested = self.peek.over.as_ref().map_or(Duration::ZERO, |(_, at)| at.elapsed());
        if rested < WAIT {
            ctx.request_repaint_after(WAIT - rested);
            return;
        }
        if let Some(found) = self.peek.job.as_ref().and_then(|job| job.drain().pop()) {
            self.peek.found = Some(found);
            self.peek.job = None;
        }
        if self.peek.found.is_none() && self.peek.job.is_none() {
            let (folder, hidden) = (folder.to_path_buf(), self.settings.show_hidden);
            let sort: Sort = self.settings.sort_for(Some(&folder));
            self.peek.job = Some(worker::spawn("peek", self.waker.clone(), move |out, _| {
                out.send(list_dir(&folder, hidden).map_err(|e| e.to_string()).map(|mut all| {
                    let count = all.len();
                    sort_with(&mut all, sort);
                    all.truncate(SHOWN);
                    (all, count)
                }));
            }));
        }
        if let Some(found) = self.peek.found.take() {
            self.show_peek(ui, folder, &found);
            self.peek.found = Some(found);
        }
    }

    fn show_peek(&mut self, ui: &egui::Ui, folder: &Path, found: &Found) {
        let light = !self.is_dark();
        let name = folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy();
        let id = egui::Id::unique("ferret-peek");
        let anchor = egui::PopupAnchor::Pointer;
        egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id, anchor).show(|ui| {
            let t = theme::current(ui.ctx());
            ui.set_max_width(300.0);
            let (entries, count) = match found {
                Ok(found) => found,
                Err(e) => {
                    ui.label(RichText::new(e).color(t.danger));
                    return;
                }
            };
            let title = trf!("{name}: {what}", name = name, what = format::items(*count as u64));
            ui.label(RichText::new(title).strong());
            if entries.is_empty() {
                ui.label(RichText::new(tr("Folder is empty")).color(t.text_muted));
            }
            for entry in entries {
                ui.horizontal(|ui| {
                    let rect = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover()).0;
                    if let Some((tex, tint)) = crate::views::file_icon(&mut self.icons, ui.ctx(), entry, light, 16.0) {
                        ui.painter().image(tex.id(), rect, crisol::FULL_UV, tint);
                    }
                    ui.add(egui::Label::new(&entry.name).truncate());
                });
            }
            if *count > entries.len() {
                let more = trf!("and {n} more", n = count - entries.len());
                ui.label(RichText::new(more).color(t.text_muted));
            }
        });
    }
}
