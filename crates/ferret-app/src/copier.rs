//! The copier window: one per running transfer, fed only by engine events.
use std::collections::VecDeque;
use std::path::PathBuf;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText, Sense, Stroke, pos2, vec2};
use crisol::theme;
use ferret_copy::{Conflict, Event, FileItem, FileState, Handle, HashAlgo, JobSpec, Op, Progress, Resolution, Summary};
use ferret_core::format;
use ferret_core::worker::Waker;

use crate::app::App;

const HISTORY: usize = 120;

pub struct CopyUi {
    pub id: u64,
    handle: Handle,
    pub op: Op,
    pub dest: PathBuf,
    pub sources: Vec<PathBuf>,
    pub files: Vec<FileItem>,
    pub progress: Progress,
    pub paused: bool,
    pub conflict: Option<Conflict>,
    pub apply_all: bool,
    pub log: Vec<String>,
    pub summary: Option<Summary>,
    pub speeds: VecDeque<f64>,
    pub hidden: bool,
    pub verify: bool,
    pub algo: HashAlgo,
    pub closed: bool,
    /// When the countdown to closing started (egui time), after a clean finish.
    pub closing_since: Option<f64>,
}

impl CopyUi {
    pub fn new(spec: JobSpec, waker: Waker, verify: bool) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let (op, dest, sources) = (spec.op, spec.dest_dir.clone(), spec.sources.clone());
        let algo = spec.verify.unwrap_or_default();
        Self {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            handle: ferret_copy::start(spec, waker),
            op,
            dest,
            sources,
            files: Vec::new(),
            progress: Progress::default(),
            paused: false,
            conflict: None,
            apply_all: false,
            log: Vec::new(),
            summary: None,
            speeds: VecDeque::new(),
            hidden: false,
            verify,
            algo,
            closed: false,
            closing_since: None,
        }
    }

    pub fn finished(&self) -> bool {
        self.summary.is_some()
    }

    /// Finished with every file done or skipped, nothing failed, nothing cancelled and
    /// nothing logged: the window can go away on its own.
    pub fn finished_cleanly(&self) -> bool {
        self.summary.as_ref().is_some_and(|s| s.failed == 0 && !s.cancelled) && self.log.is_empty()
    }

    /// Seconds left before the window closes itself, when it will.
    pub fn closes_in(&self, now: f64, after_secs: u32) -> Option<f64> {
        if after_secs == 0 || !self.finished_cleanly() {
            return None;
        }
        let since = self.closing_since?;
        Some((f64::from(after_secs) - (now - since)).max(0.0))
    }

    /// Applies engine events; true when the job finished during this call.
    pub fn poll(&mut self) -> bool {
        let mut finished = false;
        for event in self.handle.events.try_iter() {
            match event {
                Event::Planned(files) => self.files = files,
                Event::State(i, state) => {
                    if let Some(f) = self.files.get_mut(i) {
                        f.state = state;
                    }
                }
                Event::Progress(p) => {
                    if p.speed > 0.0 || !self.speeds.is_empty() {
                        self.speeds.push_back(p.speed);
                        if self.speeds.len() > HISTORY {
                            self.speeds.pop_front();
                        }
                    }
                    self.progress = p;
                }
                Event::Conflict(c) => self.conflict = Some(c),
                Event::Paused(p) => self.paused = p,
                Event::Log(line) => self.log.push(line),
                Event::Finished(s) => {
                    self.summary = Some(s);
                    finished = true;
                }
            }
        }
        finished
    }

    fn resolve(&mut self, r: Resolution) {
        self.handle.resolve(r, self.apply_all);
        self.conflict = None;
    }
}

fn state_badge(ui: &mut egui::Ui, state: &FileState) {
    let (label, tone) = match state {
        FileState::Pending => ("Pending", Tone::Muted),
        FileState::Copying => ("Copying", Tone::Accent),
        FileState::Verifying => ("Verifying", Tone::Accent),
        FileState::Done => ("Done", Tone::Neutral),
        FileState::Verified => ("Hash OK", Tone::Custom(theme::current(ui.ctx()).success)),
        FileState::Skipped => ("Skipped", Tone::Warning),
        FileState::Failed(_) => ("Error", Tone::Danger),
    };
    let r = Badge::new(label).tone(tone).show(ui);
    if let FileState::Failed(e) = state {
        r.on_hover_text(e);
    }
}

fn sparkline(ui: &mut egui::Ui, speeds: &VecDeque<f64>, color: Color32, grid: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    ui.painter()
        .rect_stroke(rect, 4.0, Stroke::new(1.0, grid), egui::StrokeKind::Inside);
    let max = speeds.iter().copied().fold(1.0, f64::max);
    if speeds.len() < 2 {
        return;
    }
    let step = rect.width() / (HISTORY - 1) as f32;
    let start = rect.right() - step * (speeds.len() - 1) as f32;
    let points: Vec<egui::Pos2> = speeds
        .iter()
        .enumerate()
        .map(|(i, s)| {
            pos2(
                start + i as f32 * step,
                rect.bottom() - 3.0 - (s / max) as f32 * (rect.height() - 6.0),
            )
        })
        .collect();
    ui.painter().add(egui::Shape::line(points, Stroke::new(1.5, color)));
}

impl App {
    pub fn ui_copies(&mut self, ctx: &egui::Context) {
        let verify_algo = self.settings.copy.hash;
        let auto_close = self.settings.copy.auto_close_secs;
        let now = ctx.input(|i| i.time);
        for copy in &mut self.copies {
            if copy.hidden || copy.closed {
                continue;
            }
            if copy.finished_cleanly() && copy.closing_since.is_none() {
                copy.closing_since = Some(now);
            }
            let closes_in = copy.closes_in(now, auto_close);
            let mut open = true;
            let title = match copy.op {
                Op::Copy => "Ferret Copier",
                Op::Move => "Ferret Mover",
            };
            let shown = egui::Window::new(title)
                .id(egui::Id::unique(("ferret-copy", copy.id)))
                .frame(crisol::dialog_frame(ctx))
                .collapsible(false)
                .resizable(true)
                .default_width(520.0)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(ctx.content_rect().center() + egui::vec2(0.0, (copy.id % 4) as f32 * 24.0))
                .open(&mut open)
                .show(ctx, |ui| copy_body(ui, copy, verify_algo, closes_in));
            if let Some(left) = closes_in {
                // Pointing at the window keeps it: the countdown starts again on leaving.
                let hovered = shown.as_ref().is_some_and(|w| w.response.contains_pointer());
                if hovered {
                    copy.closing_since = Some(now);
                } else if left <= 0.0 {
                    copy.closed = true;
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(left.min(1.0)));
                }
            }
            if !open {
                if copy.finished() {
                    copy.closed = true;
                } else {
                    copy.hidden = true;
                }
            }
        }
        self.copies.retain(|c| !c.closed);
    }
}

fn copy_body(ui: &mut egui::Ui, copy: &mut CopyUi, verify_algo: HashAlgo, closes_in: Option<f64>) {
    let t = theme::current(ui.ctx());
    let p = copy.progress;
    ui.horizontal(|ui| {
        let verb = if copy.op == Op::Copy { "Copying" } else { "Moving" };
        let status = match &copy.summary {
            Some(s) if s.cancelled => "Cancelled".to_owned(),
            Some(_) => "Finished".to_owned(),
            None if copy.paused => "Paused".to_owned(),
            None => format!(
                "{verb} {} of {}",
                format::size(p.done_bytes),
                format::size(p.total_bytes)
            ),
        };
        ui.label(RichText::new(status).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format::speed(p.speed))
                    .font(crate::fonts::monospace(ui.ctx(), 13.0))
                    .color(t.accent),
            );
        });
    });
    let source = copy
        .sources
        .first()
        .and_then(|s| s.parent())
        .map(|s| s.display().to_string())
        .unwrap_or_default();
    ui.label(
        RichText::new(format!("{source}  ->  {}", copy.dest.display()))
            .font(crate::fonts::monospace(ui.ctx(), 11.5))
            .color(t.text_muted),
    );
    ui.add_space(6.0);
    let eta = p.eta.map(format::duration).unwrap_or_else(|| "--:--".into());
    ui.add(
        egui::ProgressBar::new(p.fraction())
            .text(format!(
                "{:.0}% · {} · ETA {eta}",
                p.fraction() * 100.0,
                format::items(p.done_files as u64)
            ))
            .fill(if copy.paused { t.warning } else { t.accent }),
    );
    if let Some(i) = p.current
        && let Some(f) = copy.files.get(i)
        && p.current_size > 0
    {
        let name = f
            .src
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        ui.add(
            egui::ProgressBar::new(p.current_done as f32 / p.current_size as f32)
                .desired_height(6.0)
                .text(RichText::new(name).size(crate::fonts::size(ui.ctx(), 11.0))),
        );
    }
    ui.horizontal(|ui| {
        let row = |ui: &mut egui::Ui, k: &str, v: String| {
            ui.label(
                RichText::new(k)
                    .size(crate::fonts::size(ui.ctx(), 11.5))
                    .color(t.text_muted),
            );
            ui.label(RichText::new(v).font(crate::fonts::monospace(ui.ctx(), 11.5)));
            ui.add_space(10.0);
        };
        row(ui, "Average", format::speed(p.average));
        row(ui, "Elapsed", format::duration(p.elapsed));
        row(ui, "Files", format!("{}/{}", p.done_files, p.total_files));
    });
    sparkline(ui, &copy.speeds, t.accent, t.border);

    if let Some(conflict) = copy.conflict.clone() {
        ui.add_space(6.0);
        let name = conflict
            .dst
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let newer = match (conflict.src_modified, conflict.dst_modified) {
            (Some(s), Some(d)) if s > d => " · source is newer",
            (Some(s), Some(d)) if s < d => " · target is newer",
            _ => "",
        };
        let message = format!(
            "Conflict: {name} ({} vs {}){newer}",
            format::size(conflict.src_size),
            format::size(conflict.dst_size)
        );
        Banner::new(&message).tone(Tone::Warning).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, r) in [
                    ("Replace", Resolution::Overwrite),
                    ("Replace if newer", Resolution::OverwriteIfNewer),
                    ("Skip", Resolution::Skip),
                    ("Keep both", Resolution::Rename),
                ] {
                    if Button::new(label).size(Size::Sm).show(ui).clicked() {
                        copy.resolve(r);
                    }
                }
                Checkbox::new(&mut copy.apply_all).label("Apply to all").show(ui);
            });
        });
    }

    ui.add_space(6.0);
    egui::ScrollArea::vertical()
        .max_height(180.0)
        .auto_shrink([false, true])
        .show_rows(ui, 24.0, copy.files.len(), |ui, range| {
            for f in range.filter_map(|i| copy.files.get(i)) {
                ui.horizontal(|ui| {
                    ui.set_height(22.0);
                    let name = f
                        .src
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    ui.label(RichText::new(name).size(crate::fonts::size(ui.ctx(), 12.5)))
                        .on_hover_text(f.src.display().to_string());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        state_badge(ui, &f.state);
                        if f.size > 0 {
                            ui.label(
                                RichText::new(format::size(f.size))
                                    .font(crate::fonts::monospace(ui.ctx(), 11.0))
                                    .color(t.text_muted),
                            );
                        }
                    });
                });
            }
        });
    if !copy.log.is_empty() {
        egui::CollapsingHeader::new(RichText::new(format!("Log ({})", copy.log.len())).color(t.danger))
            .id_salt(("copy-log", copy.id))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(100.0).show(ui, |ui| {
                    for line in &copy.log {
                        ui.label(RichText::new(line).font(crate::fonts::monospace(ui.ctx(), 11.0)));
                    }
                });
            });
    }
    ui.separator();
    // The outcome gets its own line, so it never runs into the controls below.
    if let Some(s) = &copy.summary {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} done · {} skipped · {} failed", s.done, s.skipped, s.failed)).color(
                    if s.failed > 0 || s.cancelled {
                        t.danger
                    } else {
                        t.text_muted
                    },
                ),
            );
            if let Some(left) = closes_in {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("Closing in {} s", left.ceil() as u64))
                            .color(t.text_muted)
                            .size(crate::fonts::size(ui.ctx(), 11.5)),
                    );
                });
            }
        });
    }
    ui.horizontal(|ui| {
        let running = copy.summary.is_none();
        let label = format!("Verify {} after copying", verify_algo.label());
        if Checkbox::new(&mut copy.verify).label(&label).enabled(running).show(ui) {
            copy.algo = verify_algo;
            copy.handle.set_verify(copy.verify.then_some(verify_algo));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if running {
                if Button::new("Cancel")
                    .variant(ButtonVariant::Destructive)
                    .show(ui)
                    .clicked()
                {
                    copy.handle.cancel();
                }
                let pause = if copy.paused { "Resume" } else { "Pause" };
                if Button::new(pause).variant(ButtonVariant::Primary).show(ui).clicked() {
                    if copy.paused {
                        copy.handle.resume()
                    } else {
                        copy.handle.pause()
                    }
                }
                if Button::new("Hide")
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .on_hover_text("Keep running; reopen from the status bar")
                    .clicked()
                {
                    copy.hidden = true;
                }
            } else {
                if Button::new("Close").variant(ButtonVariant::Primary).show(ui).clicked() {
                    copy.closed = true;
                }
            }
        });
    });
}
