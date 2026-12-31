//! The copier window: one per running transfer, fed only by engine events.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::VecDeque;
use std::path::PathBuf;

use crate::button::Button;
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
    /// "Open Folder" was clicked: the app navigates to `dest`.
    pub open_folder_requested: bool,
    /// Speed limit in MB/s (0 = none), changeable while copying.
    pub limit_mb: u32,
    /// File named under the chart. Kept while the next file has not moved any
    /// bytes yet, so the row does not disappear and the bar does not flash empty.
    file_row: Option<FileRow>,
    /// Zero-speed samples skipped at a file boundary. A real stall still shows
    /// after a few of them.
    quiet_samples: u8,
    /// What each source becomes, when none of those names was in use: only then can the
    /// whole transfer be undone without touching anything older.
    fresh: Option<Vec<(PathBuf, PathBuf)>>,
    /// It has not begun: another one uses its drive.
    pub waiting: bool,
    /// The drives it reads and writes.
    pub drives: Vec<PathBuf>,
    asked: Asked,
    /// Something failed that the administrator can do.
    can_admin: bool,
    /// What it was told, to try again what failed.
    spec: JobSpec,
}

/// What was clicked in the window, for the app to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Asked {
    #[default]
    Nothing,
    /// Before the others that wait.
    First,
    /// Those that failed, again.
    Again,
    /// The same, with the permission of the administrator.
    Admin,
}

#[derive(Clone)]
struct FileRow {
    index: usize,
    name: String,
    frac: f32,
    size: u64,
}

/// The strip to paint. A new file that has not moved bytes yet keeps the previous
/// name and a full bar, instead of blanking the row for a frame.
fn remember_file(copy: &mut CopyUi) -> Option<FileRow> {
    let p = copy.progress;
    let Some(index) = p.current else {
        return copy.file_row.clone();
    };
    let Some(file) = copy.files.get(index) else {
        return copy.file_row.clone();
    };
    let frac = if p.current_size == 0 {
        1.0
    } else {
        (p.current_done as f32 / p.current_size as f32).clamp(0.0, 1.0)
    };
    let not_started = p.current_size > 0 && p.current_done == 0;
    if not_started && copy.file_row.as_ref().is_some_and(|row| row.index != index) {
        return copy.file_row.clone();
    }
    let row = FileRow {
        index,
        name: name_of(&file.src),
        frac,
        size: p.current_size,
    };
    copy.file_row = Some(row.clone());
    Some(row)
}

impl CopyUi {
    pub fn new(spec: JobSpec, waker: Waker, verify: bool) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let (op, dest, sources) = (spec.op, spec.dest_dir.clone(), spec.sources.clone());
        let fresh = sources
            .iter()
            .map(|s| Some((s.clone(), dest.join(s.file_name()?))))
            .map(|pair| pair.filter(|(_, to)| std::fs::symlink_metadata(to).is_err()))
            .collect();
        let fresh = if spec.exact.is_empty() { fresh } else { None };
        let algo = spec.verify.unwrap_or_default();
        let limit_mb = spec.limit.map_or(0, |l| (l / 1_000_000).max(1) as u32);
        Self {
            limit_mb,
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            waiting: spec.waits,
            drives: Vec::new(),
            asked: Asked::Nothing,
            can_admin: false,
            spec: spec.clone(),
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
            open_folder_requested: false,
            file_row: None,
            quiet_samples: 0,
            fresh,
        }
    }

    /// How to take a finished transfer back, when that is possible.
    pub fn undo_step(&self) -> Option<ferret_core::undo::Step> {
        if !self
            .summary
            .as_ref()
            .is_some_and(|s| s.failed + s.skipped == 0 && !s.cancelled)
        {
            return None;
        }
        let pairs = self.fresh.clone().filter(|p| !p.is_empty())?;
        Some(match self.op {
            Op::Copy => ferret_core::undo::Step::Copy { pairs },
            Op::Move => ferret_core::undo::Step::Move { pairs },
        })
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

    /// Its turn has come.
    pub fn begin(&mut self) {
        if std::mem::take(&mut self.waiting) {
            self.handle.resume();
        }
    }

    /// How much is done, from 0 to 1. Nothing, while it is not known how much there is.
    pub fn fraction(&self) -> f32 {
        if self.progress.total_files == 0 && !self.finished() {
            return 0.0;
        }
        self.progress.fraction()
    }

    /// The next of those that wait.
    pub fn put_first(&mut self) {
        self.asked = Asked::First;
    }

    /// It is using its drives now.
    fn at_work(&self) -> bool {
        !self.waiting && !self.finished() && !self.paused
    }

    /// The same copy, only with what failed.
    fn of_failed(&self) -> JobSpec {
        let failed = |f: &&FileItem| matches!(f.state, FileState::Failed(_));
        let exact: Vec<_> = (self.files.iter().filter(failed))
            .map(|f| (f.src.clone(), f.dst.clone()))
            .collect();
        JobSpec {
            sources: exact.iter().map(|(src, _)| src.clone()).collect(),
            exact,
            verify: self.verify.then_some(self.algo),
            waits: false,
            ..self.spec.clone()
        }
    }

    /// Those that failed for want of permission.
    fn refused(&self) -> Vec<(PathBuf, PathBuf)> {
        let denied = |f: &&FileItem| matches!(&f.state, FileState::Failed(e) if ferret_core::admin::denied(e));
        let files = self.files.iter().filter(denied);
        files.map(|f| (f.src.clone(), f.dst.clone())).collect()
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
                    // One file ending and the next one opening reports 0 B/s for a
                    // moment. Dropping that single dip keeps the chart from blinking.
                    let dip = p.speed <= 0.0 && self.speeds.back().is_some_and(|s| *s > 0.0);
                    if dip && self.quiet_samples < 3 {
                        self.quiet_samples += 1;
                    } else if p.speed > 0.0 || !self.speeds.is_empty() {
                        self.quiet_samples = 0;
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
                    self.can_admin = ferret_core::admin::CAN && !self.refused().is_empty();
                    finished = true;
                }
            }
        }
        finished
    }

    /// For tests driving a conflict without clicking.
    pub fn resolve_for_test(&mut self, r: Resolution) {
        self.resolve(r);
    }

    fn resolve(&mut self, r: Resolution) {
        self.handle.resolve(r, self.apply_all);
        self.conflict = None;
    }
}

/// The state's icon and color in the file list.
fn state_look(state: &FileState, t: &theme::Theme) -> (&'static str, Color32, &'static str) {
    match state {
        FileState::Pending => ("circle-dashed", t.text_muted, tr("Waiting")),
        FileState::Copying => ("loader-circle", t.accent, tr("Copying")),
        FileState::Verifying => ("gauge", t.accent, tr("Verifying")),
        FileState::Done => ("check", t.success, tr("Done")),
        FileState::Verified => ("check-check", t.success, tr("Copied and verified")),
        FileState::Skipped => ("skip-forward", t.warning, tr("Skipped")),
        FileState::Failed(_) => ("circle-x", t.danger, tr("Failed")),
    }
}

fn name_of(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// The job's color: accent while running, amber paused, green done, red on trouble.
fn tone(copy: &CopyUi, t: &theme::Theme) -> Color32 {
    match &copy.summary {
        Some(s) if s.cancelled || s.failed > 0 => t.danger,
        Some(_) => t.success,
        None if copy.paused || copy.waiting || copy.conflict.is_some() => t.warning,
        None => t.accent,
    }
}

/// A rounded progress bar; a soft highlight sweeps across while `moving`.
fn paint_bar(ui: &egui::Ui, rect: egui::Rect, fraction: f32, fill: Color32, track: Color32, moving: bool) {
    let radius = rect.height() / 2.0;
    let painter = ui.painter();
    painter.rect_filled(rect, radius, track);
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction <= 0.0 {
        return;
    }
    let width = (rect.width() * fraction).max(rect.height());
    let filled = egui::Rect::from_min_size(rect.min, vec2(width, rect.height()));
    painter.rect_filled(filled, radius, fill);
    if moving {
        let time = ui.input(|i| i.time) as f32;
        let band = 90.0_f32.min(filled.width());
        let x = filled.left() - band + ((time * 0.7).fract()) * (filled.width() + band);
        let glow = egui::Rect::from_min_size(pos2(x, filled.top()), vec2(band, filled.height()));
        ui.painter()
            .with_clip_rect(filled)
            .rect_filled(glow, radius, Color32::from_white_alpha(36));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
}

/// Speed over time as a filled area, newest on the right.
fn sparkline(ui: &mut egui::Ui, speeds: &VecDeque<f64>, color: Color32, t: &theme::Theme) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let radius = crisol::style::get(ui.ctx()).container();
    ui.painter().rect_filled(rect, radius, t.hover);
    let max = speeds.iter().copied().fold(1.0, f64::max);
    if speeds.len() < 2 {
        return;
    }
    let inner = rect.shrink2(vec2(2.0, 6.0));
    let step = inner.width() / (HISTORY - 1) as f32;
    let start = inner.right() - step * (speeds.len() - 1) as f32;
    let points: Vec<egui::Pos2> = speeds
        .iter()
        .enumerate()
        .map(|(i, s)| {
            pos2(
                start + i as f32 * step,
                inner.bottom() - (s / max) as f32 * inner.height(),
            )
        })
        .collect();
    let area = color.gamma_multiply(0.18);
    for pair in points.windows(2) {
        if let [a, b] = pair {
            ui.painter().add(egui::Shape::convex_polygon(
                vec![*a, *b, pos2(b.x, rect.bottom()), pos2(a.x, rect.bottom())],
                area,
                Stroke::NONE,
            ));
        }
    }
    ui.painter().add(egui::Shape::line(points, Stroke::new(1.6, color)));
    ui.painter().text(
        rect.left_top() + vec2(8.0, 5.0),
        egui::Align2::LEFT_TOP,
        trf!("peak {speed}", speed = format::speed(max)),
        crate::fonts::proportional(ui.ctx(), 10.0),
        t.text_muted,
    );
}

/// A small labelled value, one of the row under the bar.
fn stat(ui: &mut egui::Ui, width: f32, label: &str, value: &str, t: &theme::Theme) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 44.0), Sense::hover());
    let radius = crisol::style::get(ui.ctx()).container();
    ui.painter().rect_filled(rect, radius, t.hover);
    ui.painter().text(
        rect.left_top() + vec2(10.0, 7.0),
        egui::Align2::LEFT_TOP,
        label,
        crate::fonts::proportional(ui.ctx(), 10.5),
        t.text_muted,
    );
    let value_g = crate::fonts::one_line(ui, value, crate::fonts::monospace(ui.ctx(), 13.0), t.text, width - 20.0);
    ui.painter().galley(rect.left_top() + vec2(10.0, 22.0), value_g, t.text);
}

/// Which of the copies that wait can begin: those whose drives nobody before them uses.
fn whose_turn(copies: &[CopyUi]) -> Vec<usize> {
    let mut taken: Vec<&PathBuf> = copies.iter().filter(|c| c.at_work()).flat_map(|c| &c.drives).collect();
    let mut turn = Vec::new();
    for (i, copy) in copies.iter().enumerate().filter(|(_, c)| c.waiting) {
        if !copy.drives.iter().any(|d| taken.contains(&d)) {
            turn.push(i);
        }
        // One that waits is not overtaken by the next.
        taken.extend(&copy.drives);
    }
    turn
}

impl App {
    /// The drive where `path` is.
    pub(crate) fn drive_of(&self, path: &std::path::Path) -> Option<&ferret_core::places::Volume> {
        self.volumes
            .iter()
            .filter(|v| path.starts_with(&v.mount))
            .max_by_key(|v| v.mount.as_os_str().len())
    }

    /// Begins a copy, or puts it to wait for those that use its drives.
    pub(crate) fn begin_copy(&mut self, mut spec: JobSpec) {
        use ferret_core::places::DriveKind;
        use ferret_core::settings::Turns;
        let mut used: Vec<_> = spec.sources.iter().filter_map(|p| self.drive_of(p)).collect();
        used.extend(self.drive_of(&spec.dest_dir));
        used.dedup_by_key(|v| &v.mount);
        let copy = &self.settings.copy;
        spec.at_once = match copy.at_once {
            0 => {
                let of = |kind| match kind {
                    DriveKind::Nvme | DriveKind::Ssd => 8,
                    DriveKind::Network => 4,
                    DriveKind::Hdd | DriveKind::Usb | DriveKind::Unknown => 1,
                };
                used.iter().map(|v| of(v.kind)).min().unwrap_or(1)
            }
            n => n.min(32) as usize,
        };
        let slow = |kind| matches!(kind, DriveKind::Hdd | DriveKind::Usb);
        let drives: Vec<PathBuf> = used
            .iter()
            .filter(|v| match copy.turns {
                Turns::Always => true,
                Turns::Never => false,
                Turns::Auto => slow(v.kind),
            })
            .map(|v| v.mount.clone())
            .collect();
        spec.waits = !drives.is_empty();
        let mut copy = CopyUi::new(spec, self.waker.clone(), self.settings.copy.verify);
        copy.drives = drives;
        self.copies.push(copy);
        self.give_turns();
    }

    /// Does what was asked in the windows, and lets begin those whose turn it is.
    pub(crate) fn give_turns(&mut self) {
        if let Some(i) = self.copies.iter().position(|c| c.asked == Asked::First) {
            let mut copy = self.copies.remove(i);
            copy.asked = Asked::Nothing;
            let first = self.copies.iter().position(|c| c.waiting).unwrap_or(i);
            self.copies.insert(first.min(i), copy);
        }
        if let Some(i) = self.copies.iter().position(|c| c.asked == Asked::Again) {
            let old = self.copies.remove(i);
            self.begin_copy(old.of_failed());
        }
        if let Some(i) = self.copies.iter().position(|c| c.asked == Asked::Admin) {
            use ferret_core::admin::Task;
            let old = self.copies.remove(i);
            let pairs = old.refused();
            self.as_admin(match old.spec.op {
                ferret_copy::Op::Copy => Task::Copy(pairs),
                ferret_copy::Op::Move => Task::Move(pairs),
            });
        }
        for i in whose_turn(&self.copies) {
            if let Some(copy) = self.copies.get_mut(i) {
                copy.begin();
            }
        }
    }

    pub fn ui_copies(&mut self, ctx: &egui::Context) {
        let verify_algo = self.settings.copy.hash;
        let auto_close = self.settings.copy.auto_close_secs;
        let now = ctx.input(|i| i.time);
        let mut open_folder = None;
        let icons = &mut self.icons;
        let thumbs = &mut self.thumbs;
        let mut hidden_slot = 0;
        for copy in &mut self.copies {
            if copy.closed {
                continue;
            }
            if copy.finished_cleanly() && copy.closing_since.is_none() {
                copy.closing_since = Some(now);
            }
            let closes_in = copy.closes_in(now, auto_close);
            if closes_in.is_some_and(|left| left <= 0.0) {
                copy.closed = true;
                ctx.request_repaint();
                continue;
            }
            if let Some(left) = closes_in {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left.clamp(0.05, 0.25)));
            }
            if copy.hidden {
                // Hidden jobs live in the bottom-left corner; a click brings them back.
                mini_card(ctx, icons, copy, hidden_slot);
                hidden_slot += 1;
                continue;
            }
            let mut open = true;
            let files = copy.files.len().max(copy.sources.len());
            let title = match (copy.op, &copy.summary) {
                (_, None) if copy.waiting => trf!("{items}, waiting", items = format::items(files as u64)),
                (Op::Copy, None) => trf!("Copying {items}", items = format::items(files as u64)),
                (Op::Move, None) => trf!("Moving {items}", items = format::items(files as u64)),
                (_, Some(s)) if s.cancelled => tr("Transfer cancelled").to_owned(),
                (_, Some(s)) if s.failed > 0 => tr("Finished with errors").to_owned(),
                (_, Some(_)) => tr("Transfer complete").to_owned(),
            };
            let copy_id = copy.id;
            let _shown = crate::floating::show_staying(
                ctx,
                egui::Id::unique(("ferret-copy", copy_id)),
                &title,
                &mut open,
                |w| {
                    w.resizable(true)
                        .default_width(540.0)
                        .min_width(440.0)
                        .pivot(egui::Align2::CENTER_CENTER)
                        .default_pos(ctx.content_rect().center() + egui::vec2(0.0, (copy_id % 4) as f32 * 24.0))
                },
                |ui| copy_body(ui, icons, thumbs, copy, verify_algo, closes_in),
            );
            if copy.open_folder_requested {
                copy.open_folder_requested = false;
                open_folder = Some(copy.dest.clone());
            }
            if !open {
                if copy.finished() {
                    copy.closed = true;
                    ctx.request_repaint();
                } else {
                    copy.hidden = true;
                }
            }
        }
        self.copies.retain(|c| !c.closed);
        self.give_turns();
        if let Some(dir) = open_folder {
            self.navigate(crate::tab::Location::Dir(dir));
        }
    }
}

/// The compact card of a hidden job, stacked in the bottom-left corner over the
/// sidebar: what it does, how far, how fast. Clicking it shows the full window again.
fn mini_card(ctx: &egui::Context, icons: &mut crisol::Icons, copy: &mut CopyUi, slot: usize) {
    const W: f32 = 268.0;
    const H: f32 = 62.0;
    let t = theme::current(ctx);
    let p = copy.progress;
    let color = tone(copy, &t);
    // Above the status bar, one card per hidden job.
    let offset = vec2(10.0, -34.0 - slot as f32 * (H + 8.0));
    egui::Area::new(egui::Id::unique(("ferret-copy-mini", copy.id)))
        .anchor(egui::Align2::LEFT_BOTTOM, offset)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(W, H), Sense::click());
            let radius = crisol::style::get(ctx).container();
            let dark = t.background.r() < 128;
            crate::mypc::paint_card_shadow(ui.painter(), rect, radius, dark);
            let bg = if response.hovered() { t.hover } else { t.surface_raised };
            ui.painter()
                .rect(rect, radius, bg, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            // A colored edge says at a glance: running, paused, done or failed.
            ui.painter().rect_filled(
                egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
                egui::CornerRadius {
                    nw: radius.nw,
                    sw: radius.sw,
                    ne: 0,
                    se: 0,
                },
                color,
            );
            let icon = match (&copy.summary, copy.op) {
                (Some(s), _) if s.failed > 0 || s.cancelled => "circle-x",
                (Some(_), _) => "circle-check",
                (None, _) if copy.paused => "pause",
                (None, _) if copy.waiting => "clock",
                (None, Op::Copy) => "copy",
                (None, Op::Move) => "folder-input",
            };
            icons.paint(ui, icon, rect.left_top() + vec2(22.0, 20.0), 16.0, color);
            let status = match &copy.summary {
                Some(s) if s.cancelled => tr("Cancelled").to_owned(),
                Some(s) if s.failed > 0 => trf!("{failed} failed", failed = s.failed),
                Some(_) => tr("Done").to_owned(),
                None if copy.paused => trf!("Paused · {x}%", x = format!("{:.0}", copy.fraction() * 100.0)),
                None if copy.conflict.is_some() => tr("Needs your answer").to_owned(),
                None if copy.waiting => tr("Waiting").to_owned(),
                None => format!("{:.0}%", copy.fraction() * 100.0),
            };
            let verb = if copy.op == Op::Copy {
                tr("Copying to")
            } else {
                tr("Moving to")
            };
            let title = crate::fonts::one_line(
                ui,
                &format!("{verb} {}", name_of(&copy.dest)),
                crate::fonts::proportional(ctx, 12.5),
                t.text,
                W - 110.0,
            );
            ui.painter().galley(rect.left_top() + vec2(38.0, 10.0), title, t.text);
            ui.painter().text(
                pos2(rect.right() - 12.0, rect.top() + 11.0),
                egui::Align2::RIGHT_TOP,
                status,
                crate::fonts::proportional(ctx, 12.0),
                color,
            );
            let bar = egui::Rect::from_min_size(rect.left_top() + vec2(38.0, 33.0), vec2(W - 50.0, 6.0));
            paint_bar(ui, bar, copy.fraction(), color, t.border, copy.at_work());
            let detail = match (&copy.summary, p.eta) {
                (Some(_), _) => format!("{} · {}", format::size(p.done_bytes), format::duration(p.elapsed)),
                (None, Some(eta)) if p.speed > 0.0 => {
                    trf!(
                        "{speed} · {duration} left",
                        speed = format::speed(p.speed),
                        duration = format::duration(eta)
                    )
                }
                _ => trf!(
                    "{size} of {size2}",
                    size = format::size(p.done_bytes),
                    size2 = format::size(p.total_bytes)
                ),
            };
            ui.painter().text(
                rect.left_top() + vec2(38.0, 44.0),
                egui::Align2::LEFT_TOP,
                detail,
                crate::fonts::proportional(ctx, 10.5),
                t.text_muted,
            );
            if response.on_hover_text(tr("Show the transfer")).clicked() {
                copy.hidden = false;
            }
        });
}

fn copy_body(
    ui: &mut egui::Ui,
    icons: &mut crisol::Icons,
    thumbs: &mut crate::thumbs::Thumbs,
    copy: &mut CopyUi,
    verify_algo: HashAlgo,
    closes_in: Option<f64>,
) {
    let t = theme::current(ui.ctx());
    let p = copy.progress;
    let color = tone(copy, &t);
    let running = copy.summary.is_none();
    let width = ui.available_width();

    // Where from, where to, and the big number.
    let source = copy
        .sources
        .first()
        .and_then(|s| s.parent())
        .map(|s| s.display().to_string())
        .unwrap_or_default();
    ui.horizontal(|ui| {
        let (badge, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
        ui.painter()
            .circle_filled(badge.center(), 20.0, color.gamma_multiply(0.16));
        let icon = if copy.op == Op::Copy { "copy" } else { "folder-input" };
        icons.paint(ui, icon, badge.center(), 18.0, color);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            let room = width - 150.0;
            for (label, path) in [
                (tr("From"), source.as_str()),
                (tr("To"), &copy.dest.display().to_string()),
            ] {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        vec2(34.0, 18.0),
                        egui::Label::new(
                            RichText::new(label)
                                .size(crate::fonts::size(ui.ctx(), 11.0))
                                .color(t.text_muted),
                        ),
                    );
                    let g = crate::fonts::one_line(ui, path, crate::fonts::proportional(ui.ctx(), 12.5), t.text, room);
                    let (r, resp) = ui.allocate_exact_size(g.size(), Sense::hover());
                    ui.painter().galley(r.min, g, t.text);
                    resp.on_hover_text(path);
                });
            }
        });
        // Fixed width, so "9%" and "100%" do not shove the paths sideways.
        ui.allocate_ui_with_layout(
            vec2(72.0, 40.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.label(
                    RichText::new(format!("{:.0}%", copy.fraction() * 100.0))
                        .size(crate::fonts::size(ui.ctx(), 26.0))
                        .color(color)
                        .strong(),
                );
            },
        );
    });
    ui.add_space(10.0);

    let (bar, _) = ui.allocate_exact_size(vec2(width, 10.0), Sense::hover());
    paint_bar(
        ui,
        bar,
        copy.fraction(),
        color,
        t.border,
        copy.at_work() && copy.conflict.is_none(),
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let small_size = crate::fonts::size(ui.ctx(), 11.5);
        let small = |s: String| RichText::new(s).size(small_size).color(t.text_muted);
        ui.label(small(trf!(
            "{size} of {size2}",
            size = format::size(p.done_bytes),
            size2 = format::size(p.total_bytes)
        )));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let right = match (&copy.summary, p.eta) {
                (Some(s), _) if s.cancelled => tr("Cancelled").to_owned(),
                (Some(_), _) => trf!("Took {duration}", duration = format::duration(p.elapsed)),
                (None, _) if copy.paused => tr("Paused").to_owned(),
                (None, _) if copy.conflict.is_some() => tr("Waiting for your answer").to_owned(),
                (None, _) if copy.waiting => tr("Waiting for another copy on the same drive").to_owned(),
                (None, Some(eta)) => trf!("About {duration} left", duration = format::duration(eta)),
                (None, None) => tr("Estimating…").to_owned(),
            };
            ui.label(small(right));
        });
    });
    ui.add_space(8.0);

    // Speed, average, elapsed, files.
    let gap = 8.0;
    let tile = (width - gap * 3.0) / 4.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let speed = if running && !copy.paused {
            let held = if p.speed > 0.0 {
                p.speed
            } else {
                copy.speeds.back().copied().filter(|s| *s > 0.0).unwrap_or(0.0)
            };
            format::speed(held)
        } else {
            "–".to_owned()
        };
        stat(ui, tile, tr("Speed"), &speed, &t);
        stat(ui, tile, tr("Average"), &format::speed(p.average), &t);
        stat(ui, tile, tr("Elapsed"), &format::duration(p.elapsed), &t);
        stat(
            ui,
            tile,
            tr("Files"),
            &format!("{} / {}", p.done_files, p.total_files),
            &t,
        );
    });
    ui.add_space(8.0);
    sparkline(ui, &copy.speeds, color, &t);

    // One fixed-height strip for the whole job. Folders have size 0, and the
    // next file starts at 0 bytes: hiding the row there resizes the window
    // (it is centered) and the bar flashes empty.
    if running {
        let row = remember_file(copy);
        ui.add_space(8.0);
        let (strip, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
        if let Some(row) = row {
            let detail = if row.size == 0 {
                tr("Folder").to_owned()
            } else {
                trf!(
                    "{x}% of {size}",
                    x = format!("{:.0}", row.frac * 100.0),
                    size = format::size(row.size)
                )
            };
            let detail_g =
                ui.painter()
                    .layout_no_wrap(detail, crate::fonts::proportional(ui.ctx(), 11.0), t.text_muted);
            let name_room = (strip.width() - detail_g.size().x - 16.0).max(40.0);
            let name_g = crate::fonts::one_line(
                ui,
                &row.name,
                crate::fonts::proportional(ui.ctx(), 12.0),
                t.text,
                name_room,
            );
            ui.painter().galley(pos2(strip.left(), strip.top()), name_g, t.text);
            ui.painter().galley(
                pos2(strip.right() - detail_g.size().x, strip.top() + 1.0),
                detail_g,
                t.text_muted,
            );
            let bar = egui::Rect::from_min_size(pos2(strip.left(), strip.bottom() - 4.0), vec2(strip.width(), 4.0));
            paint_bar(ui, bar, row.frac, color.gamma_multiply(0.7), t.border, false);
        }
    } else {
        copy.file_row = None;
    }

    if let Some(conflict) = copy.conflict.clone() {
        ui.add_space(10.0);
        conflict_card(ui, icons, thumbs, copy, &conflict, &t);
    }

    ui.add_space(10.0);
    egui::ScrollArea::vertical()
        .max_height(170.0)
        .auto_shrink([false, true])
        .show_rows(ui, 26.0, copy.files.len(), |ui, range| {
            for f in range.filter_map(|i| copy.files.get(i)) {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, 6.0, t.hover);
                }
                let (icon, c, tip) = state_look(&f.state, &t);
                icons.paint(ui, icon, pos2(rect.left() + 14.0, rect.center().y), 14.0, c);
                let size = if f.size > 0 {
                    format::size(f.size)
                } else {
                    String::new()
                };
                let size_g = ui
                    .painter()
                    .layout_no_wrap(size, crate::fonts::monospace(ui.ctx(), 11.0), t.text_muted);
                let name_room = rect.width() - 40.0 - size_g.size().x - 16.0;
                let name_g = crate::fonts::one_line(
                    ui,
                    &name_of(&f.src),
                    crate::fonts::proportional(ui.ctx(), 12.5),
                    if matches!(f.state, FileState::Pending) {
                        t.text_muted
                    } else {
                        t.text
                    },
                    name_room,
                );
                let y = rect.center().y;
                ui.painter()
                    .galley(pos2(rect.left() + 30.0, y - name_g.size().y / 2.0), name_g, t.text);
                ui.painter().galley(
                    pos2(rect.right() - 8.0 - size_g.size().x, y - size_g.size().y / 2.0),
                    size_g,
                    t.text_muted,
                );
                let hover = match &f.state {
                    FileState::Failed(e) => format!("{tip}: {e}"),
                    _ => format!("{tip} · {}", f.src.display()),
                };
                resp.on_hover_text(hover);
            }
        });

    if !copy.log.is_empty() {
        egui::CollapsingHeader::new(RichText::new(trf!("Problems ({n})", n = copy.log.len())).color(t.danger))
            .id_salt(("copy-log", copy.id))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(100.0).show(ui, |ui| {
                    for line in &copy.log {
                        ui.label(RichText::new(line).font(crate::fonts::monospace(ui.ctx(), 11.0)));
                    }
                });
            });
    }

    ui.add_space(6.0);
    ui.separator();
    if let Some(s) = &copy.summary {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(trf!(
                    "{done} done · {skipped} skipped · {failed} failed",
                    done = s.done,
                    skipped = s.skipped,
                    failed = s.failed
                ))
                .color(if s.failed > 0 || s.cancelled {
                    t.danger
                } else {
                    t.text_muted
                }),
            );
            if let Some(left) = closes_in {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(trf!("Closing in {u64} s", u64 = left.ceil() as u64))
                            .color(t.text_muted)
                            .size(crate::fonts::size(ui.ctx(), 11.5)),
                    );
                });
            }
        });
    }
    ui.horizontal(|ui| {
        let label = trf!("Verify with {what}", what = verify_algo.label());
        if Checkbox::new(&mut copy.verify).label(&label).enabled(running).show(ui) {
            copy.algo = verify_algo;
            copy.handle.set_verify(copy.verify.then_some(verify_algo));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if running {
                if Button::new(tr("Cancel"))
                    .variant(ButtonVariant::Destructive)
                    .show(ui)
                    .clicked()
                {
                    copy.handle.cancel();
                }
                if copy.waiting {
                    if Button::new(tr("Start Now"))
                        .variant(ButtonVariant::Primary)
                        .show(ui)
                        .on_hover_text(tr("At the same time as the others"))
                        .clicked()
                    {
                        copy.begin();
                    }
                    if Button::new(tr("Next in Line"))
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .on_hover_text(tr("Before the other copies that wait"))
                        .clicked()
                    {
                        copy.put_first();
                    }
                    if Button::new(tr("Hide")).variant(ButtonVariant::Ghost).show(ui).clicked() {
                        copy.hidden = true;
                    }
                    return;
                }
                let pause = if copy.paused { tr("Resume") } else { tr("Pause") };
                if Button::new(pause).variant(ButtonVariant::Secondary).show(ui).clicked() {
                    if copy.paused {
                        copy.handle.resume()
                    } else {
                        copy.handle.pause()
                    }
                }
                let limits = [
                    (0u32, tr("Full speed").to_owned()),
                    (1, tr("1 MB/s").to_owned()),
                    (5, tr("5 MB/s").to_owned()),
                    (10, tr("10 MB/s").to_owned()),
                    (25, tr("25 MB/s").to_owned()),
                    (50, tr("50 MB/s").to_owned()),
                ];
                let before = copy.limit_mb;
                egui::ComboBox::from_id_salt(("copy-limit", copy.id))
                    .width(96.0)
                    .selected_text(
                        limits
                            .iter()
                            .find(|(mb, _)| *mb == copy.limit_mb)
                            .map_or_else(|| format!("{} MB/s", copy.limit_mb), |(_, l)| l.clone()),
                    )
                    .show_ui(ui, |ui| {
                        for (mb, label) in &limits {
                            ui.selectable_value(&mut copy.limit_mb, *mb, label);
                        }
                    })
                    .response
                    .on_hover_text(tr("Speed limit: leave room for other work on the disk or network"));
                if copy.limit_mb != before {
                    copy.handle
                        .set_limit((copy.limit_mb > 0).then(|| u64::from(copy.limit_mb) * 1_000_000));
                }
                if Button::new(tr("Hide"))
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .on_hover_text(tr("Keep it running in the bottom-left corner"))
                    .clicked()
                {
                    copy.hidden = true;
                }
            } else {
                if Button::new(tr("Close"))
                    .variant(ButtonVariant::Primary)
                    .show(ui)
                    .clicked()
                {
                    copy.closed = true;
                }
                if copy.summary.as_ref().is_some_and(|s| s.failed > 0)
                    && Button::new(tr("Try Again"))
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .on_hover_text(tr("Copies again only what failed"))
                        .clicked()
                {
                    copy.asked = Asked::Again;
                }
                if copy.can_admin
                    && Button::new(tr("As Administrator"))
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .on_hover_text(tr("The system asks for permission, and does only those"))
                        .clicked()
                {
                    copy.asked = Asked::Admin;
                }
                if Button::new(tr("Open Folder"))
                    .variant(ButtonVariant::Secondary)
                    .show(ui)
                    .clicked()
                {
                    copy.open_folder_requested = true;
                    copy.closed = true;
                }
            }
        });
    });
}

/// "This file already exists": what each side is, and the choices in one row.
fn conflict_card(
    ui: &mut egui::Ui,
    icons: &mut crisol::Icons,
    thumbs: &mut crate::thumbs::Thumbs,
    copy: &mut CopyUi,
    conflict: &Conflict,
    t: &theme::Theme,
) {
    let radius = crisol::style::get(ui.ctx()).container();
    egui::Frame::new()
        .fill(t.warning.gamma_multiply(0.10))
        .stroke(Stroke::new(1.0, t.warning.gamma_multiply(0.5)))
        .corner_radius(radius)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                icons.paint(ui, "triangle-alert", r.center(), 16.0, t.warning);
                ui.label(
                    RichText::new(trf!("\"{name_of}\" already exists", name_of = name_of(&conflict.dst)))
                        .strong()
                        .color(t.text),
                );
            });
            let when = |m: Option<std::time::SystemTime>| {
                m.map(|m| format::relative(m, std::time::SystemTime::now()))
                    .unwrap_or_else(|| "?".into())
            };
            let (newer_src, newer_dst) = match (conflict.src_modified, conflict.dst_modified) {
                (Some(s), Some(d)) if s > d => (tr(" · newer"), ""),
                (Some(s), Some(d)) if s < d => ("", tr(" · newer")),
                _ => ("", ""),
            };
            ui.add_space(6.0);
            let sides = [
                (
                    tr("Incoming"),
                    &conflict.src,
                    conflict.src_size,
                    conflict.src_modified,
                    newer_src,
                ),
                (
                    tr("Existing"),
                    &conflict.dst,
                    conflict.dst_size,
                    conflict.dst_modified,
                    newer_dst,
                ),
            ];
            let same_size = conflict.src_size == conflict.dst_size;
            ui.columns(2, |columns| {
                for (ui, (label, path, size, modified, newer)) in columns.iter_mut().zip(sides) {
                    let small = crate::fonts::size(ui.ctx(), 11.5);
                    let picture = (ferret_core::preview::is_image(path) || ferret_core::media::has_thumbnail(path))
                        .then(|| thumbs.get(path))
                        .flatten();
                    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
                    ui.painter().rect_filled(rect, radius, t.hover);
                    match picture {
                        Some(picture) => {
                            let fits = egui::Image::new(&picture)
                                .calc_size(rect.shrink(4.0).size(), Some(picture.resolution_vec2()));
                            let place = egui::Rect::from_center_size(rect.center(), fits);
                            egui::Image::new(&picture).paint_at(ui, place);
                        }
                        None => {
                            icons.paint(ui, "file", rect.center(), 32.0, t.text_muted);
                        }
                    }
                    response.on_hover_text(path.display().to_string());
                    ui.label(
                        RichText::new(format!("{label}{newer}"))
                            .strong()
                            .color(t.text)
                            .size(small),
                    );
                    let bytes = if same_size {
                        trf!("{size} (same size)", size = format::size(size))
                    } else {
                        format::size(size)
                    };
                    ui.label(RichText::new(bytes).size(small).color(t.text_muted));
                    let exact = modified.map(format::absolute).unwrap_or_default();
                    ui.label(RichText::new(when(modified)).size(small).color(t.text_muted))
                        .on_hover_text(exact);
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (label, r, variant) in [
                    (tr("Replace"), Resolution::Overwrite, ButtonVariant::Primary),
                    (tr("Keep Both"), Resolution::Rename, ButtonVariant::Secondary),
                    (tr("Skip"), Resolution::Skip, ButtonVariant::Secondary),
                    (
                        tr("Replace if Newer"),
                        Resolution::OverwriteIfNewer,
                        ButtonVariant::Ghost,
                    ),
                ] {
                    if Button::new(label).variant(variant).size(Size::Sm).show(ui).clicked() {
                        copy.resolve(r);
                    }
                }
            });
            Checkbox::new(&mut copy.apply_all)
                .label(tr("Do this for every conflict"))
                .show(ui);
        });
}
