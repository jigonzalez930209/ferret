//! The usage report inside the Map view: what kinds of files take the space, the
//! largest files, files not used for months, and what grew since the last report,
//! with export to CSV / JSON.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText, Sense, pos2, vec2};
use crisol::theme;
use ferret_core::format;
use ferret_core::settings::ViewMode;
use ferret_core::usage::{self, Change, Exclusions, FileInfo, FileKind, Report, ScanOptions};
use ferret_core::worker::{self, Job};

use crate::app::{App, OpDone};
use crate::commands::Command;
use crate::tab::Location;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReportTab {
    #[default]
    Types,
    Largest,
    Old,
    Changes,
}

pub enum UsageMsg {
    Progress(u64, u64),
    Done(Option<Report>),
}

#[derive(Default)]
pub struct UsageState {
    /// The report panel replaces the map.
    pub open: bool,
    pub job: Option<Job<UsageMsg>>,
    pub progress: (u64, u64),
    pub report: Option<Report>,
    /// What changed since the previous report of the same folder.
    pub changes: Option<(u64, Vec<Change>)>,
    pub tab: ReportTab,
    /// Kinds switched off in the legend.
    pub hidden: BTreeSet<FileKind>,
}

/// A color per kind, stable across reports.
pub fn kind_color(k: FileKind, dark: bool) -> Color32 {
    let i = FileKind::ALL.iter().position(|x| *x == k).unwrap_or(0);
    crate::map::file_color(i * 3 + 1, dark)
}

impl App {
    fn snapshot_dir(&self) -> Option<PathBuf> {
        self.config_dir.as_ref().map(|d| d.join("usage-snapshots"))
    }

    fn scan_options(&self) -> ScanOptions {
        ScanOptions {
            exclusions: Exclusions {
                patterns: self.settings.scan_exclude.clone(),
                one_filesystem: self.settings.scan_one_filesystem,
            },
            top: 20,
            old_after: Duration::from_secs(u64::from(self.settings.old_files_months.max(1)) * 30 * 24 * 3600),
            old_min: u64::from(self.settings.old_files_min_mb) << 20,
        }
    }

    /// Starts a report of `root` (the current folder).
    pub fn start_usage_scan(&mut self, root: PathBuf) {
        let opts = self.scan_options();
        self.usage.progress = (0, 0);
        self.usage.job = Some(worker::spawn("usage", self.waker.clone(), move |out, cancel| {
            let progress = |f: u64, b: u64| {
                out.send(UsageMsg::Progress(f, b));
            };
            out.send(UsageMsg::Done(usage::scan(&root, &opts, cancel, &progress)));
        }));
    }

    pub fn poll_usage(&mut self) {
        let Some(job) = &self.usage.job else { return };
        for msg in job.drain() {
            match msg {
                UsageMsg::Progress(f, b) => self.usage.progress = (f, b),
                UsageMsg::Done(report) => {
                    self.usage.job = None;
                    let Some(report) = report else { return };
                    if let Some(dir) = self.snapshot_dir() {
                        self.usage.changes = usage::load_snapshot(&dir, &report.root)
                            .map(|before| (before.scanned_at, usage::compare(&before, &report)));
                        if let Err(e) = usage::save_snapshot(&dir, &report) {
                            log::warn!("usage snapshot not saved: {e}");
                        }
                    }
                    self.usage.report = Some(report);
                    return;
                }
            }
        }
    }

    /// Writes the report next to the user's downloads; returns the file.
    pub fn export_usage(&mut self, json: bool) -> Option<PathBuf> {
        let report = self.usage.report.as_ref()?;
        let dir = if self.suppress_window_spawn {
            self.config_dir.clone()?
        } else {
            dirs::download_dir().or_else(dirs::home_dir)?
        };
        let name = report
            .root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "root".into());
        let date = jiff::tz::TimeZone::system()
            .to_datetime(jiff::Timestamp::now())
            .date()
            .to_string();
        let path = dir.join(format!(
            "ferret-usage-{name}-{date}.{}",
            if json { "json" } else { "csv" }
        ));
        let text = if json {
            usage::to_json(report)
        } else {
            usage::to_csv(report)
        };
        match std::fs::write(&path, text) {
            Ok(()) => {
                self.toasts
                    .success(trf!("Report saved to {path}", path = path.display()));
                Some(path)
            }
            Err(e) => {
                self.toasts.error(trf!("Cannot save the report: {e}", e = e));
                None
            }
        }
    }

    /// Shows `path` selected in its folder (List view).
    fn reveal(&mut self, path: &Path, commands: &mut Vec<Command>) {
        let Some(parent) = path.parent() else { return };
        self.usage.open = false;
        self.tab_mut().select_after_load = Some(path.to_path_buf());
        // Out of the map: the folder is shown as it was left.
        if self.tab().view == ViewMode::Map {
            self.tab_mut().view = ViewMode::List;
        }
        commands.push(Command::Go(Location::Dir(parent.to_path_buf())));
    }

    fn trash_from_report(&mut self, path: PathBuf) {
        if let Some(r) = &mut self.usage.report {
            r.largest.retain(|f| f.path != path);
            r.old.retain(|f| f.path != path);
        }
        let paths = vec![path];
        self.run_op(move || OpDone {
            result: ferret_core::trash::put(&paths)
                .map(|()| tr("Moved to the trash").to_owned())
                .map_err(|e| e.to_string()),
            select: None,
            rename: false,
            undo: None,
        });
    }

    /// The report panel, drawn in `rect` of the Map view.
    pub fn ui_usage_report(&mut self, ui: &mut egui::Ui, dir: &Path, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        let dark = self.is_dark();
        let stale = self.usage.report.as_ref().is_some_and(|r| r.root != dir);
        if (self.usage.report.is_none() || stale) && self.usage.job.is_none() {
            self.usage.report = None;
            self.usage.changes = None;
            self.start_usage_scan(dir.to_path_buf());
        }
        ui.horizontal(|ui| {
            if let Some(job) = &self.usage.job {
                ui.spinner();
                let (f, b) = self.usage.progress;
                ui.label(trf!("Scanning… {f} files · {size}", f = f, size = format::size(b)));
                if Button::new(tr("Stop"))
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    job.cancel.cancel();
                }
                ui.ctx().request_repaint_after(Duration::from_millis(150));
            } else if let Some(r) = &self.usage.report {
                let mut summary = trf!(
                    "{size} in {files} files and {dirs} folders",
                    size = format::size(r.bytes),
                    files = r.files,
                    dirs = r.dirs
                );
                if r.excluded > 0 {
                    summary.push_str(&trf!(" · {excluded} excluded", excluded = r.excluded));
                }
                if r.errors > 0 {
                    summary.push_str(&trf!(" · {errors} unreadable", errors = r.errors));
                }
                ui.label(RichText::new(summary).color(t.text_muted));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ready = self.usage.report.is_some() && self.usage.job.is_none();
                if ready
                    && Button::new(tr("Export JSON"))
                        .size(Size::Sm)
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                {
                    self.export_usage(true);
                }
                if ready
                    && Button::new(tr("Export CSV"))
                        .size(Size::Sm)
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                {
                    self.export_usage(false);
                }
                if self.usage.job.is_none()
                    && Button::new(tr("Scan again"))
                        .size(Size::Sm)
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .clicked()
                {
                    self.start_usage_scan(dir.to_path_buf());
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (tab, label) in [
                (ReportTab::Types, tr("Types")),
                (ReportTab::Largest, tr("Largest files")),
                (ReportTab::Old, tr("Old files")),
                (ReportTab::Changes, tr("Changes")),
            ] {
                ui.selectable_value(&mut self.usage.tab, tab, label);
            }
        });
        ui.separator();
        let Some(report) = self.usage.report.clone() else {
            return;
        };
        let hidden = self.usage.hidden.clone();
        let shown = |f: &&FileInfo| !hidden.contains(&usage::kind_of(&f.path));
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.usage.tab {
                ReportTab::Types => self.types_tab(ui, &report, dark),
                ReportTab::Largest => {
                    let rows: Vec<FileInfo> = report.largest.iter().filter(shown).cloned().collect();
                    self.files_table(ui, &report.root, &rows, false, commands);
                }
                ReportTab::Old => {
                    ui.label(
                        RichText::new(trf!("At least {old_files_min_mb} MB and not used for {old_files_months} months. Adjust in Settings -> General -> Disk usage.", old_files_min_mb = self.settings.old_files_min_mb, old_files_months = self.settings.old_files_months))
                        .color(t.text_muted)
                        .size(crate::fonts::size(ui.ctx(), 11.5)),
                    );
                    let rows: Vec<FileInfo> = report.old.iter().filter(shown).cloned().collect();
                    if rows.is_empty() {
                        ui.label(tr("No old files here."));
                    }
                    self.files_table(ui, &report.root, &rows, true, commands);
                }
                ReportTab::Changes => match &self.usage.changes {
                    None => {
                        ui.label(tr("This is the first report of this folder. Scan again later to see what grew."));
                    }
                    Some((at, changes)) => {
                        ui.label(
                            RichText::new(trf!("Compared with the report of {format_secs}", format_secs = format_secs(*at)))
                                .color(t.text_muted),
                        );
                        if changes.is_empty() {
                            ui.label(tr("Nothing changed size."));
                        }
                        egui::Grid::new("usage-changes")
                            .num_columns(4)
                            .spacing([16.0, 4.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for c in changes {
                                    ui.label(&c.name);
                                    ui.label(c.before.map(format::size).unwrap_or_else(|| "new".into()));
                                    ui.label(c.after.map(format::size).unwrap_or_else(|| "removed".into()));
                                    let d = c.delta();
                                    let (sign, color) = if d >= 0 { ("+", t.warning) } else { ("-", t.success) };
                                    ui.label(
                                        RichText::new(format!("{sign}{}", format::size(d.unsigned_abs())))
                                            .color(color)
                                            .strong(),
                                    );
                                    ui.end_row();
                                }
                            });
                    }
                },
            });
    }

    fn types_tab(&mut self, ui: &mut egui::Ui, report: &Report, dark: bool) {
        let t = theme::current(ui.ctx());
        let visible: u64 = report
            .kinds
            .iter()
            .filter(|(k, _)| !self.usage.hidden.contains(k))
            .map(|(_, v)| v.bytes)
            .sum();
        // Stacked bar of the kinds that are switched on.
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        ui.painter().rect_filled(bar, 6, t.hover);
        let mut x = bar.left();
        for (k, v) in &report.kinds {
            if self.usage.hidden.contains(k) || visible == 0 {
                continue;
            }
            let w = bar.width() * v.bytes as f32 / visible as f32;
            let seg = egui::Rect::from_min_size(pos2(x, bar.top()), vec2(w, bar.height()));
            ui.painter().rect_filled(seg, 0, kind_color(*k, dark));
            x += w;
        }
        ui.add_space(8.0);
        let mut sorted: Vec<(&FileKind, &usage::KindTotal)> = report.kinds.iter().collect();
        sorted.sort_by_key(|(_, v)| std::cmp::Reverse(v.bytes));
        egui::Grid::new("usage-kinds")
            .num_columns(4)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                for (k, v) in sorted {
                    let mut on = !self.usage.hidden.contains(k);
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                        ui.painter().rect_filled(dot, 3, kind_color(*k, dark));
                        if ui.checkbox(&mut on, k.label()).changed() {
                            if on {
                                self.usage.hidden.remove(k);
                            } else {
                                self.usage.hidden.insert(*k);
                            }
                        }
                    });
                    ui.label(format::size(v.bytes));
                    ui.label(
                        RichText::new(format::items(v.files).replace("items", "files").replace("item", "file"))
                            .color(t.text_muted),
                    );
                    let pct = if on && visible > 0 {
                        format!("{:.1} %", v.bytes as f64 * 100.0 / visible as f64)
                    } else {
                        String::new()
                    };
                    ui.label(RichText::new(pct).color(t.text_muted));
                    ui.end_row();
                }
            });
        ui.add_space(4.0);
        ui.label(
            RichText::new(tr("Untick a kind to leave it out of the bar and the file lists."))
                .color(t.text_muted)
                .size(crate::fonts::size(ui.ctx(), 11.0)),
        );
    }

    fn files_table(
        &mut self,
        ui: &mut egui::Ui,
        root: &Path,
        rows: &[FileInfo],
        old: bool,
        commands: &mut Vec<Command>,
    ) {
        let t = theme::current(ui.ctx());
        let mut reveal = None;
        let mut trash = None;
        egui::Grid::new(("usage-files", old))
            .num_columns(4)
            .spacing([14.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                for f in rows {
                    let rel = f
                        .path
                        .strip_prefix(root)
                        .unwrap_or(&f.path)
                        .to_string_lossy()
                        .into_owned();
                    ui.label(rel).on_hover_text(f.path.display().to_string());
                    ui.label(RichText::new(format::size(f.size)).strong());
                    let when = if old {
                        trf!("used {x}", x = format_secs(f.accessed.max(f.modified)))
                    } else {
                        format_secs(f.modified)
                    };
                    ui.label(RichText::new(when).color(t.text_muted));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if IconButton::new("folder-open", tr("Reveal"))
                            .size(IconButtonSize::Small)
                            .show(ui, &mut self.icons)
                            .clicked()
                        {
                            reveal = Some(f.path.clone());
                        }
                        if IconButton::new("trash-2", tr("Trash"))
                            .size(IconButtonSize::Small)
                            .color(t.danger)
                            .show(ui, &mut self.icons)
                            .clicked()
                        {
                            trash = Some(f.path.clone());
                        }
                    });
                    ui.end_row();
                }
            });
        if let Some(p) = reveal {
            self.reveal(&p, commands);
        }
        if let Some(p) = trash {
            self.trash_from_report(p);
        }
    }
}

fn format_secs(secs: u64) -> String {
    let t = std::time::UNIX_EPOCH + Duration::from_secs(secs);
    format::absolute(t)
}
