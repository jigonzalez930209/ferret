//! Archives in the app: open and preview entries, Extract Here / To, Compress…, Test,
//! passwords. Long jobs run on workers and show a progress card in the bottom-left
//! corner (next to hidden copies).
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText, Sense, Stroke, pos2, vec2};
use crisol::theme;
use ferret_core::archive::{self, ArchiveError, CompressOptions, Format, Limits};
use ferret_core::format;
use ferret_core::worker::{self, Job};

use crate::app::{App, Prompt, PromptKind};
use crate::tab::Location;

/// What to do with an archive (kept to retry after a password is entered).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveAction {
    /// Extract all of it (`only = None`) or some entries into `dest`.
    Extract {
        archive: PathBuf,
        only: Option<Vec<String>>,
        dest: PathBuf,
    },
    /// Extract some entries straight into `dest`, without the folders above them.
    Take {
        archive: PathBuf,
        entries: Vec<String>,
        dest: PathBuf,
    },
    /// Add files to the folder `inner` of the archive.
    Add {
        archive: PathBuf,
        inner: String,
        sources: Vec<PathBuf>,
    },
    Test(PathBuf),
    /// Open one entry with the default app.
    OpenEntry {
        archive: PathBuf,
        inner: String,
    },
    /// Pack files into this new archive.
    Compress(PathBuf),
    /// Not an archive: work on a server, which has the same card.
    Server(crate::server_ui::ServerWork),
}

impl ArchiveAction {
    fn archive(&self) -> &Path {
        match self {
            Self::Extract { archive, .. }
            | Self::Take { archive, .. }
            | Self::Add { archive, .. }
            | Self::Test(archive)
            | Self::OpenEntry { archive, .. }
            | Self::Compress(archive) => archive,
            Self::Server(_) => Path::new(""),
        }
    }
}

pub enum ArchiveMsg {
    Progress(u64, u64),
    Done(Result<String, ArchiveError>),
    /// A file to open once ready (OpenEntry).
    Opened(Result<PathBuf, ArchiveError>),
}

pub struct ArchiveJob {
    pub id: u64,
    pub title: String,
    pub action: ArchiveAction,
    pub job: Job<ArchiveMsg>,
    pub done: u64,
    pub total: u64,
}

/// The "Compress…" dialog.
pub struct CompressDialog {
    pub sources: Vec<PathBuf>,
    pub dir: PathBuf,
    pub name: String,
    pub format: Format,
    pub level: u32,
    pub exclude: String,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct ArchiveState {
    pub jobs: Vec<ArchiveJob>,
    /// Passwords typed this session, per archive.
    pub passwords: HashMap<PathBuf, String>,
    /// The action waiting for a password.
    pub pending: Option<ArchiveAction>,
    pub compress: Option<CompressDialog>,
    next_id: u64,
}

impl App {
    /// Selected archive files in the current folder.
    pub fn selected_archives(&self) -> Vec<PathBuf> {
        self.tab()
            .selected_paths()
            .into_iter()
            .filter(|p| p.is_file() && archive::detect(p).is_some())
            .collect()
    }

    /// Entries selected inside the archive being browsed.
    fn selected_inner(&self) -> Option<(PathBuf, Vec<String>)> {
        let (archive, _) = self.tab().location.archive()?;
        let archive = archive.to_path_buf();
        let inner: Vec<String> = self
            .tab()
            .selected_paths()
            .iter()
            .filter_map(|p| crate::tab::archive_inner(&archive, p))
            .collect();
        Some((archive, inner))
    }

    /// Extracts entries dragged out of an archive. False when `paths` are real files.
    pub fn take_from_archive(&mut self, paths: &[PathBuf], dest: &Path) -> bool {
        let mut by_archive: std::collections::BTreeMap<PathBuf, Vec<String>> = Default::default();
        for path in paths {
            if let Some((archive, inner)) = crate::tab::split_archive(path) {
                by_archive.entry(archive).or_default().push(inner);
            }
        }
        for (archive, entries) in &by_archive {
            self.run_archive(ArchiveAction::Take {
                archive: archive.clone(),
                entries: entries.clone(),
                dest: dest.to_path_buf(),
            });
        }
        !by_archive.is_empty()
    }

    /// Extract Here: archives in a folder, or the selection inside an archive.
    pub fn extract_here(&mut self) {
        if let Some((archive, inner)) = self.selected_inner() {
            let parent = archive.parent().map(Path::to_path_buf).unwrap_or_default();
            let dest = ferret_core::ops::unique_path(&parent, &archive::stem_of(&archive));
            let only = (!inner.is_empty()).then_some(inner);
            self.run_archive(ArchiveAction::Extract { archive, only, dest });
            return;
        }
        for archive in self.selected_archives() {
            let dest = match crate::tab::archive_listing(
                &archive,
                self.archives.passwords.get(&archive).map(String::as_str),
            ) {
                Ok(list) => archive::extract_here_target(&archive, &list),
                Err(_) => archive
                    .parent()
                    .map(|p| ferret_core::ops::unique_path(p, &archive::stem_of(&archive)))
                    .unwrap_or_default(),
            };
            self.run_archive(ArchiveAction::Extract {
                archive,
                only: None,
                dest,
            });
        }
    }

    /// Extract To…: asks for the folder.
    pub fn extract_to_prompt(&mut self) {
        let archive = self
            .tab()
            .location
            .archive()
            .map(|(a, _)| a.to_path_buf())
            .or_else(|| self.selected_archives().into_iter().next());
        let Some(archive) = archive else { return };
        let suggestion = archive
            .parent()
            .map(|p| p.join(archive::stem_of(&archive)))
            .unwrap_or_default();
        self.prompt = Some(Prompt {
            kind: PromptKind::ExtractTo,
            text: suggestion.to_string_lossy().into_owned(),
            error: None,
        });
    }

    pub fn submit_extract_to(&mut self, text: &str) {
        let dest = PathBuf::from(text.trim());
        if dest.as_os_str().is_empty() {
            return;
        }
        if let Some((archive, inner)) = self.selected_inner() {
            let only = (!inner.is_empty()).then_some(inner);
            self.run_archive(ArchiveAction::Extract { archive, only, dest });
        } else {
            for archive in self.selected_archives() {
                self.run_archive(ArchiveAction::Extract {
                    archive,
                    only: None,
                    dest: dest.clone(),
                });
            }
        }
    }

    pub fn test_archives(&mut self) {
        for archive in self.selected_archives() {
            self.run_archive(ArchiveAction::Test(archive));
        }
    }

    /// Opens an entry of the archive being browsed with the default app.
    pub fn open_archive_entry(&mut self, archive: PathBuf, inner: String) {
        self.run_archive(ArchiveAction::OpenEntry { archive, inner });
    }

    pub fn submit_archive_password(&mut self, password: String) {
        if let Some(action) = self.archives.pending.take() {
            self.archives
                .passwords
                .insert(action.archive().to_path_buf(), password.clone());
            if let Location::Archive(a, _) = &self.tab().location
                && a == action.archive()
            {
                self.tab_mut().archive_password = Some(password);
            }
            self.run_archive(action);
        }
    }

    pub fn run_archive(&mut self, action: ArchiveAction) {
        self.last_archive_action = Some(action.clone());
        let opens =
            !matches!(&action, ArchiveAction::Server(w) if !matches!(w, crate::server_ui::ServerWork::Open { .. }));
        if self.suppress_window_spawn && opens {
            return;
        }
        let password = self.archives.passwords.get(action.archive()).cloned();
        let name = action
            .archive()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = match &action {
            ArchiveAction::Extract { .. } => trf!("Extracting {name}", name = name),
            ArchiveAction::Take { .. } => trf!("Extracting from {name}", name = name),
            ArchiveAction::Add { .. } => trf!("Adding to {name}", name = name),
            ArchiveAction::Test(_) => trf!("Testing {name}", name = name),
            ArchiveAction::OpenEntry { inner, .. } => trf!(
                "Opening {unwrap_or}",
                unwrap_or = inner.rsplit('/').next().unwrap_or(inner)
            ),
            ArchiveAction::Compress(_) => return,
            ArchiveAction::Server(work) => work.title(),
        };
        let work = action.clone();
        let job = worker::spawn("archive", self.waker.clone(), move |out, cancel| {
            let mut last = std::time::Instant::now();
            let mut progress = |d: u64, t: u64| {
                if last.elapsed() >= std::time::Duration::from_millis(80) || d == t {
                    last = std::time::Instant::now();
                    out.send(ArchiveMsg::Progress(d, t));
                }
            };
            let pw = password.as_deref();
            match work {
                ArchiveAction::Extract { archive, only, dest } => {
                    let r = archive::extract(
                        &archive,
                        &dest,
                        only.as_deref(),
                        pw,
                        Limits::default(),
                        cancel,
                        &mut progress,
                    )
                    .map(|rep| {
                        let skipped = if rep.skipped.is_empty() {
                            String::new()
                        } else {
                            trf!(" · {n} unsafe entries skipped", n = rep.skipped.len())
                        };
                        trf!(
                            "Extracted {items} ({size}) to {path}{skipped}",
                            items = format::items(rep.files),
                            size = format::size(rep.bytes),
                            path = dest.display(),
                            skipped = skipped
                        )
                    });
                    out.send(ArchiveMsg::Done(r));
                }
                ArchiveAction::Take { archive, entries, dest } => {
                    let r = archive::take(&archive, &entries, &dest, pw, cancel, &mut progress).map(|rep| {
                        trf!(
                            "Extracted {items} to {path}",
                            items = format::items(rep.files),
                            path = dest.display()
                        )
                    });
                    out.send(ArchiveMsg::Done(r));
                }
                ArchiveAction::Add {
                    archive,
                    inner,
                    sources,
                } => {
                    let r = archive::add(&archive, &inner, &sources, cancel, &mut progress).map(|n| {
                        trf!(
                            "Added {items} to {path}",
                            items = format::items(n),
                            path = archive.display()
                        )
                    });
                    out.send(ArchiveMsg::Done(r));
                }
                ArchiveAction::Test(archive) => {
                    let r = archive::test(&archive, pw, cancel).map(|rep| {
                        if rep.bad.is_empty() {
                            trf!(
                                "Archive OK: {items} checked ({size})",
                                items = format::items(rep.ok),
                                size = format::size(rep.bytes)
                            )
                        } else {
                            let first = rep.bad.first().map(|(n, e)| format!(" — {n}: {e}")).unwrap_or_default();
                            trf!(
                                "{n} damaged, {ok} OK{first}",
                                n = rep.bad.len(),
                                ok = rep.ok,
                                first = first
                            )
                        }
                    });
                    out.send(ArchiveMsg::Done(r));
                }
                ArchiveAction::OpenEntry { archive, inner } => {
                    out.send(ArchiveMsg::Opened(archive::materialize(&archive, &inner, pw)));
                }
                ArchiveAction::Compress(_) => {}
                ArchiveAction::Server(work) => {
                    let done = work.run(cancel, &mut progress);
                    out.send(done);
                }
            }
        });
        self.archives.next_id += 1;
        self.archives.jobs.push(ArchiveJob {
            id: self.archives.next_id,
            title,
            action,
            job,
            done: 0,
            total: 0,
        });
    }

    /// Applies finished archive jobs; called every frame.
    pub fn poll_archives(&mut self) {
        enum Outcome {
            Text(Result<String, ArchiveError>),
            Open(Result<PathBuf, ArchiveError>),
        }
        let mut finished = Vec::new();
        for (i, j) in self.archives.jobs.iter_mut().enumerate() {
            for msg in j.job.drain() {
                match msg {
                    ArchiveMsg::Progress(d, t) => (j.done, j.total) = (d, t),
                    ArchiveMsg::Done(r) => finished.push((i, Outcome::Text(r))),
                    ArchiveMsg::Opened(r) => finished.push((i, Outcome::Open(r))),
                }
            }
        }
        let mut refresh = false;
        for (i, outcome) in finished.into_iter().rev() {
            let job = self.archives.jobs.remove(i);
            let error = match outcome {
                Outcome::Open(Ok(path)) => {
                    if matches!(job.action, ArchiveAction::Server(_)) {
                        self.toasts
                            .info(tr("This is a copy: what you change in it does not go to the server."));
                    }
                    if let Err(e) = open::that_detached(&path) {
                        self.toasts
                            .error(trf!("Cannot open {path}: {e}", path = path.display(), e = e));
                    }
                    continue;
                }
                Outcome::Text(Ok(text)) => {
                    if matches!(job.action, ArchiveAction::Test(_)) && text.contains("damaged") {
                        self.toasts.warning(text);
                    } else {
                        self.toasts.success(text);
                    }
                    refresh |= !matches!(job.action, ArchiveAction::Test(_));
                    continue;
                }
                Outcome::Open(Err(e)) | Outcome::Text(Err(e)) => e,
            };
            match error {
                ArchiveError::PasswordRequired | ArchiveError::WrongPassword => {
                    let wrong = self.archives.passwords.remove(job.action.archive()).is_some();
                    self.archives.pending = Some(job.action);
                    self.prompt = Some(Prompt {
                        kind: PromptKind::ArchivePassword,
                        text: String::new(),
                        error: wrong.then(|| tr("Wrong password, try again").to_owned()),
                    });
                }
                ArchiveError::Cancelled => {
                    self.toasts.info(trf!("{title} cancelled", title = job.title));
                }
                e => {
                    self.toasts.error(format!("{}: {e}", job.title));
                }
            }
        }
        if refresh {
            self.reload_all();
        }
    }

    /// Opens the Compress dialog for the selection.
    pub fn open_compress(&mut self) {
        let sources = self.tab().selected_paths();
        let Some(dir) = self.current_dir() else { return };
        if sources.is_empty() {
            return;
        }
        let name = match sources.as_slice() {
            [one] => one
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "archive".into()),
            _ => dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "archive".into()),
        };
        self.archives.compress = Some(CompressDialog {
            sources,
            dir,
            name,
            format: Format::Zip,
            level: 6,
            exclude: String::new(),
            error: None,
        });
    }

    pub fn ui_compress(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.archives.compress else {
            return;
        };
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        let t = theme::current(ctx);
        crate::floating::show(
            ctx,
            egui::Id::unique("ferret-compress"),
            tr("Compress"),
            &mut open,
            |w| {
                w.resizable(false)
                    .default_width(420.0)
                    .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
            },
            |ui| {
                ui.label(
                    RichText::new(trf!(
                        "{x} into a new archive in {path}",
                        x = format::items(dialog.sources.len() as u64),
                        path = dialog.dir.display()
                    ))
                    .color(t.text_muted),
                );
                ui.add_space(8.0);
                ui.label(tr("Name"));
                ui.horizontal(|ui| {
                    let r = ui.add(crate::fonts::field(&mut dialog.name).desired_width(260.0));
                    crate::states::name(ui, &r, tr("Name"));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    ui.label(RichText::new(format!(".{}", dialog.format.extension())).color(t.text_muted));
                });
                ui.add_space(6.0);
                ui.label(tr("Format"));
                ui.horizontal(|ui| {
                    for f in Format::WRITABLE {
                        ui.selectable_value(&mut dialog.format, f, f.label());
                    }
                });
                ui.add_space(6.0);
                ui.label(tr("Compression"));
                ui.add_enabled_ui(dialog.format != Format::Tar, |ui| {
                    ui.horizontal(|ui| {
                        for (level, label) in [(0, tr("None")), (1, tr("Fast")), (6, tr("Normal")), (9, tr("Smallest"))]
                        {
                            ui.selectable_value(&mut dialog.level, level, label);
                        }
                    });
                });
                ui.add_space(6.0);
                let out = tr("Leave out (comma separated, e.g. *.log, node_modules)");
                ui.label(out);
                let field = ui.add(crate::fonts::field(&mut dialog.exclude).desired_width(f32::INFINITY));
                crate::states::name(ui, &field, out);
                if let Some(e) = &dialog.error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(e).color(t.danger));
                }
                ui.add_space(10.0);
                // In a row of its own: alone, it takes all the height left and leaves a band below.
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Button::new(tr("Compress"))
                            .variant(ButtonVariant::Primary)
                            .show(ui)
                            .clicked()
                        {
                            submit = true;
                        }
                        if Button::new(tr("Cancel"))
                            .variant(ButtonVariant::Ghost)
                            .show(ui)
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            },
        );
        if !open || cancel {
            self.archives.compress = None;
            return;
        }
        if submit {
            self.submit_compress();
        }
    }

    pub fn submit_compress(&mut self) {
        let Some(dialog) = &mut self.archives.compress else {
            return;
        };
        let name = dialog.name.trim();
        if name.is_empty() || name.contains(['/', '\\']) {
            dialog.error = Some(tr("Give the archive a name (no slashes)").into());
            return;
        }
        let out = dialog.dir.join(format!("{name}.{}", dialog.format.extension()));
        if out.exists() {
            dialog.error = Some(trf!("{path} already exists", path = out.display()));
            return;
        }
        let options = CompressOptions {
            format: dialog.format,
            level: dialog.level,
            exclude: dialog
                .exclude
                .split(',')
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect(),
        };
        let sources = dialog.sources.clone();
        self.archives.compress = None;
        self.last_compress = Some(out.clone());
        if self.suppress_window_spawn {
            return;
        }
        let shown = out
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let target = out.clone();
        let job = worker::spawn("compress", self.waker.clone(), move |o, cancel| {
            let mut last = std::time::Instant::now();
            let r = archive::compress(&sources, &target, &options, cancel, &mut |d, t| {
                if last.elapsed() >= std::time::Duration::from_millis(80) {
                    last = std::time::Instant::now();
                    o.send(ArchiveMsg::Progress(d, t));
                }
            })
            .map(|n| {
                trf!(
                    "Created {path} ({items})",
                    path = target.display(),
                    items = format::items(n)
                )
            });
            o.send(ArchiveMsg::Done(r));
        });
        self.archives.next_id += 1;
        self.archives.jobs.push(ArchiveJob {
            id: self.archives.next_id,
            title: trf!("Compressing {shown}", shown = shown),
            action: ArchiveAction::Compress(out),
            job,
            done: 0,
            total: 0,
        });
    }

    /// Progress cards for running archive jobs, stacked in the bottom-left corner above
    /// any hidden copies.
    pub fn ui_archive_jobs(&mut self, ctx: &egui::Context) {
        let t = theme::current(ctx);
        let hidden_copies = self.copies.iter().filter(|c| c.hidden && !c.closed).count();
        let mut stop = None;
        for (slot, j) in self.archives.jobs.iter().enumerate() {
            const W: f32 = 268.0;
            const H: f32 = 52.0;
            let offset = vec2(10.0, -34.0 - (hidden_copies as f32) * 70.0 - slot as f32 * (H + 8.0));
            egui::Area::new(egui::Id::unique(("ferret-archive-job", j.id)))
                .anchor(egui::Align2::LEFT_BOTTOM, offset)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(W, H), Sense::hover());
                    let radius = crisol::style::get(ctx).container();
                    crate::mypc::paint_card_shadow(ui.painter(), rect, radius, t.background.r() < 128);
                    ui.painter().rect(
                        rect,
                        radius,
                        t.surface_raised,
                        Stroke::new(1.0, t.border),
                        egui::StrokeKind::Inside,
                    );
                    let frac = if j.total > 0 {
                        j.done as f32 / j.total as f32
                    } else {
                        0.0
                    };
                    let title =
                        crate::fonts::one_line(ui, &j.title, crate::fonts::proportional(ctx, 12.0), t.text, W - 90.0);
                    ui.painter().galley(rect.left_top() + vec2(12.0, 9.0), title, t.text);
                    ui.painter().text(
                        pos2(rect.right() - 34.0, rect.top() + 10.0),
                        egui::Align2::RIGHT_TOP,
                        if j.total > 0 {
                            format!("{:.0}%", frac * 100.0)
                        } else {
                            "…".into()
                        },
                        crate::fonts::proportional(ctx, 11.5),
                        t.accent,
                    );
                    let bar = egui::Rect::from_min_size(rect.left_top() + vec2(12.0, 32.0), vec2(W - 24.0, 5.0));
                    ui.painter().rect_filled(bar, 3.0, t.border);
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(bar.min, vec2(bar.width() * frac, bar.height())),
                        3.0,
                        t.accent,
                    );
                    let close =
                        egui::Rect::from_center_size(pos2(rect.right() - 16.0, rect.top() + 17.0), vec2(20.0, 20.0));
                    let r = ui.interact(close, egui::Id::unique(("ferret-archive-stop", j.id)), Sense::click());
                    self.icons.paint(
                        ui,
                        "x",
                        close.center(),
                        13.0,
                        if r.hovered() { t.danger } else { t.text_muted },
                    );
                    if r.on_hover_text(tr("Cancel")).clicked() {
                        stop = Some(j.id);
                    }
                });
        }
        if let Some(id) = stop {
            // Dropping the job cancels the worker; partial files are removed by it.
            self.archives.jobs.retain(|j| j.id != id);
            self.toasts.info(tr("Cancelled"));
        }
        if !self.archives.jobs.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}
