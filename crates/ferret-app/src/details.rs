//! Properties and details dialog: metadata, live recursive size, chmod, hashes.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::format;
use ferret_core::props::{self, HashAlgo, Properties, SizeProgress};
use ferret_core::worker::{self, Job, Waker};

use crate::app::App;

pub enum HashMsg {
    Progress(u64),
    Done(Result<String, String>),
}

pub struct HashRun {
    pub algo: HashAlgo,
    pub job: Option<Job<HashMsg>>,
    pub read: u64,
    pub result: Option<Result<String, String>>,
}

pub struct Details {
    pub path: PathBuf,
    pub waker: Waker,
    props_job: Option<Job<Result<Properties, String>>>,
    pub props: Option<Result<Properties, String>>,
    size_job: Option<Job<SizeProgress>>,
    pub size: Option<SizeProgress>,
    pub mode: u32,
    chmod_job: Option<Job<Result<u32, String>>>,
    pub chmod_error: Option<String>,
    pub hashes: Vec<HashRun>,
    /// A checksum to compare with those of the file.
    pub verify: String,
    /// When the clipboard was asked for, until it answers.
    clipboard_asked: Option<Instant>,
    /// The clipboard had no checksum to compare with.
    clipboard_empty: bool,
}

/// How long the clipboard may take to answer.
const CLIPBOARD_WAIT: Duration = Duration::from_secs(2);

impl Details {
    pub fn open(path: PathBuf, waker: Waker) -> Self {
        let p = path.clone();
        let props_job = worker::spawn("props", waker.clone(), move |out, _| {
            out.send(props::properties(&p).map_err(|e| e.to_string()));
        });
        Self {
            path,
            waker,
            props_job: Some(props_job),
            props: None,
            size_job: None,
            size: None,
            mode: 0,
            chmod_job: None,
            chmod_error: None,
            hashes: Vec::new(),
            verify: String::new(),
            clipboard_asked: None,
            clipboard_empty: false,
        }
    }

    fn ask_clipboard(&mut self, ctx: &egui::Context) {
        self.clipboard_asked = Some(Instant::now());
        self.clipboard_empty = false;
        self.verify.clear();
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        ctx.request_repaint_after(CLIPBOARD_WAIT);
    }

    /// Takes the answer of the clipboard, and starts what is needed to compare with it.
    fn poll_clipboard(&mut self, ctx: &egui::Context) {
        let Some(asked) = self.clipboard_asked else { return };
        let mut pasted = None;
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Paste(text) => {
                    pasted = Some(text.clone());
                    false
                }
                _ => true,
            });
        });
        if pasted.is_none() && asked.elapsed() < CLIPBOARD_WAIT {
            return;
        }
        self.clipboard_asked = None;
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Some(sum) = pasted.and_then(|text| props::checksum_in(&text, &name)) else {
            self.clipboard_empty = true;
            return;
        };
        self.verify = sum;
        // Both kinds look the same: the file is read for each one not known yet.
        for algo in [HashAlgo::Sha256, HashAlgo::Blake3] {
            let known = |h: &HashRun| h.algo == algo && (h.job.is_some() || matches!(h.result, Some(Ok(_))));
            if !self.hashes.iter().any(known) {
                self.start_hash(algo);
            }
        }
    }

    pub fn poll(&mut self) {
        if let Some(job) = &self.props_job
            && let Some(result) = job.drain().pop()
        {
            self.props_job = None;
            if let Ok(p) = &result {
                self.mode = p.mode;
                if p.is_dir {
                    let root = p.path.clone();
                    self.size_job = Some(worker::spawn("size", self.waker.clone(), move |out, cancel| {
                        props::walk_size(&[root], out, cancel);
                    }));
                }
            }
            self.props = Some(result);
        }
        if let Some(job) = &self.size_job {
            if let Some(p) = job.drain().pop() {
                self.size = Some(p);
            }
            if self.size.is_some_and(|s| s.done) {
                self.size_job = None;
            }
        }
        if let Some(job) = &self.chmod_job
            && let Some(result) = job.drain().pop()
        {
            self.chmod_job = None;
            match result {
                Ok(mode) => {
                    self.chmod_error = None;
                    if let Some(Ok(p)) = &mut self.props {
                        p.mode = mode;
                    }
                }
                Err(e) => self.chmod_error = Some(e),
            }
        }
        for run in &mut self.hashes {
            if let Some(job) = &run.job {
                for msg in job.drain() {
                    match msg {
                        HashMsg::Progress(n) => run.read = n,
                        HashMsg::Done(r) => run.result = Some(r),
                    }
                }
                if run.result.is_some() {
                    run.job = None;
                }
            }
        }
    }

    fn start_hash(&mut self, algo: HashAlgo) {
        self.hashes.retain(|h| h.algo != algo);
        let path = self.path.clone();
        let job = worker::spawn("hash", self.waker.clone(), move |out, cancel| {
            let mut last = 0u64;
            let result = props::hash_file(&path, algo, cancel, |n| {
                if n - last >= 8 << 20 {
                    last = n;
                    out.send(HashMsg::Progress(n));
                }
            });
            out.send(HashMsg::Done(result.map_err(|e| e.to_string())));
        });
        self.hashes.push(HashRun {
            algo,
            job: Some(job),
            read: 0,
            result: None,
        });
    }

    fn apply_mode(&mut self) {
        let path = self.path.clone();
        let mode = self.mode;
        self.chmod_job = Some(worker::spawn("chmod", self.waker.clone(), move |out, _| {
            out.send(props::set_mode(&path, mode).map(|()| mode).map_err(|e| e.to_string()));
        }));
    }
}

impl App {
    pub fn ui_details(&mut self, ctx: &egui::Context) {
        let Some(details) = &mut self.details else { return };
        details.poll_clipboard(ctx);
        let mut open = true;
        let title = tr("Properties and Details");
        let light = !self.theme.is_dark();
        let icons = &mut self.icons;
        Dialog::new("ferret-details", title, &mut open)
            .close(tr("Close"))
            .width(480.0)
            .show(ctx, |ui| {
let area = egui::ScrollArea::vertical().auto_shrink([false, true]);
let height = crate::sheet::room(ctx, 640.0);
area.max_height(height).min_scrolled_height(height).show(ui, |ui| {
                let t = theme::current(ui.ctx());
                let props = match &details.props {
                    None => {
                        ui.spinner();
                        return;
                    }
                    Some(Err(e)) => {
                        Banner::new(e).tone(Tone::Danger).show(ui, |_| {});
                        return;
                    }
                    Some(Ok(p)) => p.clone(),
                };
                ui.horizontal(|ui| {
                    let id = if props.is_dir {
                        icons.material.folder_icon(&props.name, false, false, light)
                    } else {
                        icons.material.file_icon(&props.path, light)
                    };
                    if let Some(tex) = icons.material.texture_sized(ui.ctx(), &id, light, 40.0) {
                        ui.image((tex.id(), egui::vec2(40.0, 40.0)));
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&props.name)
                                .strong()
                                .size(crate::fonts::size(ui.ctx(), 15.0)),
                        );
                        let summary = if props.is_dir {
                            tr("Folder").to_owned()
                        } else {
                            format!("{} · {}", props.kind, format::size(props.size))
                        };
                        ui.label(
                            RichText::new(summary)
                                .color(t.text_muted)
                                .size(crate::fonts::size(ui.ctx(), 12.0)),
                        );
                    });
                });
                ui.add_space(8.0);
                ui.separator();
                let mono_font = crate::fonts::monospace(ui.ctx(), 12.0);
                let mono = |s: String| RichText::new(s).font(mono_font.clone());
                egui::Grid::new("details-grid")
                    .num_columns(2)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        let key = |ui: &mut egui::Ui, k: &str| {
                            ui.label(
                                RichText::new(k)
                                    .color(t.text_muted)
                                    .size(crate::fonts::size(ui.ctx(), 12.0)),
                            );
                        };
                        key(ui, tr("Location"));
                        ui.add(
                            egui::Label::new(mono(
                                props.path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
                            ))
                            .wrap(),
                        );
                        ui.end_row();
                        key(ui, tr("Type"));
                        ui.label(mono(format!("{} · {}", props.kind, props.mime)));
                        ui.end_row();
                        if let Some(target) = &props.link_target {
                            key(ui, tr("Link target"));
                            ui.label(mono(target.display().to_string()));
                            ui.end_row();
                        }
                        key(ui, tr("Size"));
                        if props.is_dir {
                            match details.size {
                                Some(s) => {
                                    let label = trf!(
                                        "{size} ({bytes} bytes){x}",
                                        size = format::size(s.bytes),
                                        bytes = s.bytes,
                                        x = if s.done { "" } else { " …" }
                                    );
                                    ui.label(mono(label));
                                    ui.end_row();
                                    key(ui, tr("Contents"));
                                    let mut c = trf!("{files} files, {dirs} folders", files = s.files, dirs = s.dirs);
                                    if s.errors > 0 {
                                        c.push_str(&trf!(", {errors} unreadable", errors = s.errors));
                                    }
                                    ui.label(mono(c));
                                }
                                None => {
                                    ui.spinner();
                                }
                            }
                        } else {
                            ui.label(mono(trf!(
                                "{size} ({size2} bytes)",
                                size = format::size(props.size),
                                size2 = props.size
                            )));
                        }
                        ui.end_row();
                        for (k, v) in [
                            (tr("Created"), props.created),
                            (tr("Modified"), props.modified),
                            (tr("Accessed"), props.accessed),
                        ] {
                            key(ui, k);
                            ui.label(mono(v.map(format::absolute).unwrap_or_else(|| "—".into())));
                            ui.end_row();
                        }
                        // Windows has no numeric owner ids.
                        if ferret_core::platform::FULL_PERMISSIONS {
                            key(ui, tr("Owner"));
                            ui.label(mono(trf!("uid {uid} · gid {gid}", uid = props.uid, gid = props.gid)));
                            ui.end_row();
                        }
                    });
                ui.add_space(8.0);
                Label::new(tr("Permissions")).strong().show(ui);
                if !ferret_core::platform::FULL_PERMISSIONS {
                    // All there is on Windows is whether it can be written.
                    let mut read_only = details.mode & 0o222 == 0;
                    if ui.checkbox(&mut read_only, tr("Read only")).changed() {
                        details.mode = if read_only {
                            details.mode & !0o222
                        } else {
                            details.mode | 0o222
                        };
                    }
                } else {
                egui::Grid::new("perm-grid")
                    .num_columns(4)
                    .spacing([18.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("");
                        for h in [tr("Read"), tr("Write"), tr("Execute")] {
                            ui.label(
                                RichText::new(h)
                                    .color(t.text_muted)
                                    .size(crate::fonts::size(ui.ctx(), 12.0)),
                            );
                        }
                        ui.end_row();
                        for (who, shift) in [(tr("Owner"), 6u32), (tr("Group"), 3), (tr("Others"), 0)] {
                            ui.label(who);
                            for bit in [4u32, 2, 1] {
                                let mask = bit << shift;
                                let mut on = details.mode & mask != 0;
                                let what = match bit {
                                    4 => tr("Read"),
                                    2 => tr("Write"),
                                    _ => tr("Execute"),
                                };
                                let check = ui.checkbox(&mut on, "");
                                crate::states::name(ui, &check, &format!("{who}: {what}"));
                                if check.changed() {
                                    details.mode = if on { details.mode | mask } else { details.mode & !mask };
                                }
                            }
                            ui.end_row();
                        }
                    });
                }
                ui.horizontal(|ui| {
                    if ferret_core::platform::FULL_PERMISSIONS {
                        ui.label(mono(format!(
                            "{} ({:04o})",
                            format::mode_string(details.mode, props.is_dir, props.is_symlink),
                            details.mode
                        )));
                    }
                    let dirty = details.mode != props.mode;
                    if Button::new(tr("Apply"))
                        .variant(ButtonVariant::Primary)
                        .enabled(dirty && details.chmod_job.is_none())
                        .show(ui)
                        .clicked()
                    {
                        details.apply_mode();
                    }
                    if dirty
                        && Button::new(tr("Reset"))
                            .variant(ButtonVariant::Ghost)
                            .show(ui)
                            .clicked()
                    {
                        details.mode = props.mode;
                    }
                });
                if let Some(e) = &details.chmod_error {
                    ui.label(RichText::new(e).color(t.danger));
                }
                if !props.is_dir {
                    ui.add_space(8.0);
                    Label::new(tr("Checksums")).strong().show(ui);
                    let about = tr("They tell whether a download arrived whole: compare them with the ones on the page it came from.");
                    let about = RichText::new(about).color(t.text_muted).size(crate::fonts::size(ui.ctx(), 12.0));
                    ui.add(egui::Label::new(about).wrap());
                    for run in &details.hashes {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(run.algo.label())
                                    .color(t.text_muted)
                                    .size(crate::fonts::size(ui.ctx(), 12.0)),
                            );
                            match &run.result {
                                Some(Ok(hex)) => {
                                    let r = ui.add(
                                        egui::Label::new(mono(hex.clone()).size(crate::fonts::size(ui.ctx(), 11.0)))
                                            .wrap()
                                            .sense(egui::Sense::click()),
                                    );
                                    if r.on_hover_text(tr("Click to copy")).clicked() {
                                        ui.ctx().copy_text(hex.clone());
                                    }
                                }
                                Some(Err(e)) => {
                                    ui.label(RichText::new(e).color(t.danger));
                                }
                                None => {
                                    let f = if props.size > 0 {
                                        run.read as f32 / props.size as f32
                                    } else {
                                        0.0
                                    };
                                    ui.add(egui::ProgressBar::new(f).desired_width(200.0).show_percentage());
                                }
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        for algo in [HashAlgo::Sha256, HashAlgo::Blake3] {
                            let busy = details.hashes.iter().any(|h| h.algo == algo && h.job.is_some());
                            if Button::new(&trf!("Compute {what}", what = algo.label()))
                                .enabled(!busy)
                                .show(ui)
                                .clicked()
                            {
                                details.start_hash(algo);
                            }
                        }
                    });
                    if Button::new(tr("Compare with the copied one"))
                        .enabled(details.clipboard_asked.is_none())
                        .show(ui)
                        .on_hover_text(tr("Copy the checksum on the page of the download, then press this."))
                        .clicked()
                    {
                        details.ask_clipboard(ui.ctx());
                    }
                    if details.clipboard_empty {
                        let text = tr("What you copied has no SHA-256 or BLAKE3 checksum for this file.");
                        ui.add(egui::Label::new(RichText::new(text).color(t.warning)).wrap());
                    }
                    let known: Vec<String> = details
                        .hashes
                        .iter()
                        .filter_map(|h| h.result.as_ref()?.as_ref().ok().cloned())
                        .collect();
                    let running = details.hashes.iter().any(|h| h.job.is_some());
                    if !known.is_empty() || !details.verify.is_empty() {
                        ui.add(
                            crate::fonts::field(&mut details.verify)
                                .hint_text(tr("Paste a checksum to verify"))
                                .desired_width(ui.available_width().min(440.0)),
                        );
                        let wanted = details.verify.trim().to_ascii_lowercase();
                        if !wanted.is_empty() {
                            let (text, color) = if known.contains(&wanted) {
                                (tr("Match"), t.success)
                            } else if running || known.is_empty() {
                                (tr("Comparing…"), t.text_muted)
                            } else {
                                (tr("No match"), t.danger)
                            };
                            egui::Frame::new()
                                .fill(color.gamma_multiply(0.15))
                                .corner_radius(crisol::style::get(ui.ctx()).control())
                                .inner_margin(egui::Margin::symmetric(8, 3))
                                .show(ui, |ui| ui.label(RichText::new(text).strong().color(color)));
                        }
                    }
                }
            })});
        if !open {
            self.details = None;
        }
    }
}
