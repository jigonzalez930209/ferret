//! The Clean Up window: duplicate files, similar pictures, build outputs and caches,
//! empty folders and broken links, and the trash. Everything removed goes to the
//! trash first, with a summary of the space won back.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::cleanup::{self, Leftovers, Suggestion};
use ferret_core::dupes::{self, FindOptions, Group, KeepRule, Resolve, Stage};
use ferret_core::format;
use ferret_core::settings::ViewMode;
use ferret_core::usage::Exclusions;
use ferret_core::worker::{self, Job};

use crate::app::App;
use crate::commands::Command;
use crate::tab::Location;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CleanupTab {
    #[default]
    Duplicates,
    Similar,
    Suggestions,
    Leftovers,
    Trash,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RuleChoice {
    #[default]
    Newest,
    Oldest,
    ShortestPath,
    InFolder,
}

pub enum CleanMsg {
    Stage(Stage),
    Groups(Option<Vec<Group>>),
    Similar(Option<Vec<Vec<PathBuf>>>),
    Suggestions(Vec<Suggestion>),
    Leftovers(Leftovers),
    Trash(Result<Vec<ferret_core::trash::Entry>, String>),
    /// An action finished: summary, or error.
    Done(Result<String, String>),
}

pub struct CleanupState {
    pub open: bool,
    pub tab: CleanupTab,
    /// The folder searched.
    pub root: PathBuf,
    pub job: Option<Job<CleanMsg>>,
    pub stage: Option<Stage>,
    pub groups: Option<Vec<Group>>,
    /// Kept copy per group (index into its files).
    pub keep: Vec<usize>,
    /// The group whose copies are shown side by side.
    pub compare: Option<crate::cleanup_compare::Compare>,
    pub rule: RuleChoice,
    pub keep_folder: String,
    pub resolve: Resolve,
    pub min_kb: u64,
    pub similar: Option<Vec<Vec<PathBuf>>>,
    pub suggestions: Option<Vec<Suggestion>>,
    pub home_caches: bool,
    pub checked: BTreeSet<PathBuf>,
    pub leftovers: Option<Leftovers>,
    pub trash: Option<Result<Vec<ferret_core::trash::Entry>, String>>,
    pub trash_days: u32,
    /// Empty what was deleted before `trash_date`, not what is `trash_days` old.
    pub trash_by_date: bool,
    /// `YYYY-MM-DD`, as the dates of the list are written.
    pub trash_date: String,
}

impl Default for CleanupState {
    fn default() -> Self {
        Self {
            open: false,
            tab: CleanupTab::Duplicates,
            root: PathBuf::new(),
            job: None,
            stage: None,
            groups: None,
            keep: Vec::new(),
            compare: None,
            rule: RuleChoice::Newest,
            keep_folder: String::new(),
            resolve: Resolve::Trash,
            min_kb: 1,
            similar: None,
            suggestions: None,
            home_caches: true,
            checked: BTreeSet::new(),
            leftovers: None,
            trash: None,
            trash_days: 30,
            trash_by_date: false,
            trash_date: String::new(),
        }
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn when(secs: i64) -> String {
    format::absolute(std::time::UNIX_EPOCH + Duration::from_secs(secs.max(0) as u64))
}

impl App {
    /// Opens the window on `tab` for the current folder (the home folder elsewhere).
    pub fn open_cleanup(&mut self, tab: CleanupTab) {
        let root = self
            .current_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("/"));
        let c = &mut self.cleanup;
        if c.root != root {
            c.groups = None;
            c.similar = None;
            c.suggestions = None;
            c.leftovers = None;
            c.checked.clear();
        }
        c.root = root;
        c.open = true;
        c.tab = tab;
        if tab == CleanupTab::Trash {
            self.load_trash();
        }
        self.settings.last_cleanup = now_secs().max(0) as u64;
        self.save_settings();
    }

    fn rule(&self) -> KeepRule {
        match self.cleanup.rule {
            RuleChoice::Newest => KeepRule::Newest,
            RuleChoice::Oldest => KeepRule::Oldest,
            RuleChoice::ShortestPath => KeepRule::ShortestPath,
            RuleChoice::InFolder => KeepRule::InFolder(PathBuf::from(self.cleanup.keep_folder.trim())),
        }
    }

    fn apply_rule(&mut self) {
        let rule = self.rule();
        if let Some(groups) = &self.cleanup.groups {
            self.cleanup.keep = groups.iter().map(|g| dupes::keep_index(g, &rule)).collect();
        }
    }

    fn spawn_clean(&mut self, f: impl FnOnce(&worker::Emitter<CleanMsg>, &worker::Cancel) + Send + 'static) {
        self.cleanup.stage = None;
        self.cleanup.job = Some(worker::spawn("cleanup", self.waker.clone(), f));
    }

    pub fn find_duplicates(&mut self) {
        let roots = vec![self.cleanup.root.clone()];
        let opts = FindOptions {
            min_size: self.cleanup.min_kb.max(1) * 1024,
            hidden: self.settings.show_hidden,
            exclusions: Exclusions {
                patterns: self.settings.scan_exclude.clone(),
                one_filesystem: true,
            },
        };
        self.cleanup.groups = None;
        self.cleanup.compare = None;
        self.spawn_clean(move |out, cancel| {
            let progress = |s: Stage| {
                out.send(CleanMsg::Stage(s));
            };
            out.send(CleanMsg::Groups(dupes::find(&roots, &opts, cancel, &progress)));
        });
    }

    pub fn find_similar(&mut self) {
        let root = self.cleanup.root.clone();
        let hidden = self.settings.show_hidden;
        self.cleanup.similar = None;
        self.spawn_clean(move |out, cancel| {
            let mut pictures = Vec::new();
            let mut stack = vec![root];
            while let Some(dir) = stack.pop() {
                if cancel.is_cancelled() {
                    break;
                }
                for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                    let name = e.file_name();
                    if !hidden && name.to_string_lossy().starts_with('.') {
                        continue;
                    }
                    match e.file_type() {
                        Ok(t) if t.is_dir() => stack.push(e.path()),
                        Ok(t) if t.is_file() && ferret_core::preview::is_image(&e.path()) => pictures.push(e.path()),
                        _ => {}
                    }
                }
                if pictures.len() > 5000 {
                    break;
                }
            }
            out.send(CleanMsg::Similar(dupes::similar_images(&pictures, 6, cancel)));
        });
    }

    pub fn find_suggestions(&mut self) {
        let root = self.cleanup.root.clone();
        let home = self.cleanup.home_caches;
        self.cleanup.suggestions = None;
        self.spawn_clean(move |out, cancel| {
            out.send(CleanMsg::Suggestions(cleanup::suggestions(&root, home, cancel)));
        });
    }

    pub fn find_leftovers(&mut self) {
        let root = self.cleanup.root.clone();
        let hidden = self.settings.show_hidden;
        self.cleanup.leftovers = None;
        self.spawn_clean(move |out, cancel| {
            out.send(CleanMsg::Leftovers(cleanup::leftovers(&root, hidden, cancel)));
        });
    }

    pub fn load_trash(&mut self) {
        self.spawn_clean(|out, _| {
            out.send(CleanMsg::Trash(ferret_core::trash::list()));
        });
    }

    /// Moves `paths` to the trash on a worker and reports the space they took.
    pub fn trash_with_summary(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.spawn_clean(move |out, cancel| {
            let bytes = cleanup::bytes_of(&paths, cancel);
            let r = ferret_core::trash::put(&paths)
                .map(|()| {
                    trf!(
                        "Moved {x} ({size}) to the trash",
                        x = format::items(paths.len() as u64),
                        size = format::size(bytes)
                    )
                })
                .map_err(|e| e.to_string());
            out.send(CleanMsg::Done(r));
        });
    }

    /// Removes every copy that is not kept: to the trash, or replaced by links.
    pub fn resolve_duplicates(&mut self) {
        let Some(groups) = self.cleanup.groups.clone() else {
            return;
        };
        let keep = self.cleanup.keep.clone();
        let how = self.cleanup.resolve;
        let mut pairs = Vec::new();
        for (g, &k) in groups.iter().zip(&keep) {
            let Some(kept) = g.files.get(k) else { continue };
            for (i, f) in g.files.iter().enumerate() {
                if i != k {
                    pairs.push((kept.path.clone(), f.path.clone(), g.size));
                }
            }
        }
        if how == Resolve::Trash {
            let paths = pairs.into_iter().map(|(_, d, _)| d).collect();
            self.trash_with_summary(paths);
        } else {
            self.spawn_clean(move |out, _| {
                let (mut ok, mut freed, mut failed) = (0usize, 0u64, Vec::new());
                for (kept, dup, size) in pairs {
                    match dupes::replace(&kept, &dup, how) {
                        Ok(()) => {
                            ok += 1;
                            freed += size;
                        }
                        Err(e) => failed.push(format!("{}: {e}", dup.display())),
                    }
                }
                let r = if failed.is_empty() {
                    Ok(trf!(
                        "Linked {ok} duplicates, {size} won back",
                        ok = ok,
                        size = format::size(freed)
                    ))
                } else {
                    Err(trf!(
                        "{ok} linked, {n} failed: {join}",
                        ok = ok,
                        n = failed.len(),
                        join = failed.join("; ")
                    ))
                };
                out.send(CleanMsg::Done(r));
            });
        }
        self.cleanup.groups = None;
        self.cleanup.compare = None;
    }

    pub fn poll_cleanup(&mut self) {
        if let Some(compare) = &mut self.cleanup.compare {
            compare.poll();
        }
        let Some(job) = &self.cleanup.job else { return };
        let mut finished = false;
        // What was just emptied or restored is listed again.
        let mut list_trash = false;
        for msg in job.drain() {
            let c = &mut self.cleanup;
            match msg {
                CleanMsg::Stage(s) => c.stage = Some(s),
                CleanMsg::Groups(g) => {
                    finished = true;
                    c.groups = Some(g.unwrap_or_default());
                    self.apply_rule();
                }
                CleanMsg::Similar(s) => {
                    finished = true;
                    c.similar = Some(s.unwrap_or_default());
                }
                CleanMsg::Suggestions(s) => {
                    finished = true;
                    // Nothing goes to the trash that was not chosen one by one.
                    c.checked.clear();
                    c.suggestions = Some(s);
                }
                CleanMsg::Leftovers(l) => {
                    finished = true;
                    c.leftovers = Some(l);
                }
                CleanMsg::Trash(t) => {
                    finished = true;
                    c.trash = Some(t);
                }
                CleanMsg::Done(r) => {
                    finished = true;
                    match r {
                        Ok(s) => self.toasts.success(s),
                        Err(e) => self.toasts.error(e),
                    };
                    self.sizes.forget();
                    self.reload_all();
                    // Lists that may now be out of date.
                    let c = &mut self.cleanup;
                    c.suggestions = None;
                    c.leftovers = None;
                    if c.tab == CleanupTab::Trash || c.trash.is_some() {
                        c.trash = None;
                        list_trash = c.open && c.tab == CleanupTab::Trash;
                    }
                }
            }
        }
        if finished {
            self.cleanup.job = None;
            self.cleanup.stage = None;
        }
        if list_trash {
            self.load_trash();
        }
    }

    /// A reminder toast when cleanups are due (Settings: every N days, 0 = off).
    pub fn cleanup_reminder(&mut self) {
        let days = u64::from(self.settings.cleanup_reminder_days);
        if days == 0 || !self.settings.cleanup_tools || self.suppress_window_spawn {
            return;
        }
        let now = now_secs().max(0) as u64;
        if self.settings.last_cleanup == 0 {
            self.settings.last_cleanup = now;
            self.save_settings();
        } else if now.saturating_sub(self.settings.last_cleanup) > days * 86_400 {
            self.toasts.info(trf!(
                "It has been over {days} days since the last cleanup. Open \"Clean Up\" from the File menu.",
                days = days
            ));
            self.settings.last_cleanup = now;
            self.save_settings();
        }
    }

    pub fn ui_cleanup(&mut self, ctx: &egui::Context) -> Vec<Command> {
        let mut commands = Vec::new();
        if !self.cleanup.open {
            return commands;
        }
        let mut open = true;
        // Without the tools, the window is only the trash.
        let tools = self.settings.cleanup_tools || self.cleanup.tab != CleanupTab::Trash;
        crate::floating::show(
            ctx,
            egui::Id::unique("ferret-cleanup"),
            if tools { tr("Clean Up") } else { tr("Trash") },
            &mut open,
            |w| w.default_size([820.0, 560.0]).resizable(true),
            |ui| {
                let t = theme::current(ui.ctx());
                if tools {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr("In")).color(t.text_muted));
                        path_label(ui, &self.cleanup.root, t.text);
                    });
                    ui.horizontal_wrapped(|ui| {
                        let tabs = [
                            (CleanupTab::Duplicates, tr("Duplicates")),
                            (CleanupTab::Similar, tr("Similar pictures")),
                            (CleanupTab::Suggestions, tr("Build files & caches")),
                            (CleanupTab::Leftovers, tr("Empty & broken")),
                            (CleanupTab::Trash, tr("Trash")),
                        ];
                        for (tab, label) in tabs {
                            if ui.selectable_value(&mut self.cleanup.tab, tab, label).clicked()
                                && tab == CleanupTab::Trash
                            {
                                self.load_trash();
                            }
                        }
                    });
                    ui.separator();
                }
                if let Some(job) = &self.cleanup.job {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        let text = match self.cleanup.stage {
                            Some(Stage::Hashing(done, total)) => {
                                trf!(
                                    "Comparing contents… {size} of {size2}",
                                    size = format::size(done),
                                    size2 = format::size(total)
                                )
                            }
                            _ => tr("Working…").to_owned(),
                        };
                        ui.label(text);
                        if Button::new(tr("Stop"))
                            .size(Size::Sm)
                            .variant(ButtonVariant::Ghost)
                            .show(ui)
                            .clicked()
                        {
                            job.cancel.cancel();
                        }
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(150));
                    return;
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.cleanup.tab {
                        CleanupTab::Duplicates => self.dupes_tab(ui, &mut commands),
                        CleanupTab::Similar => self.similar_tab(ui, &mut commands),
                        CleanupTab::Suggestions => self.suggestions_tab(ui),
                        CleanupTab::Leftovers => self.leftovers_tab(ui),
                        CleanupTab::Trash => self.trash_tab(ui),
                    });
            },
        );
        if !open {
            self.cleanup.open = false;
            if let Some(job) = &self.cleanup.job {
                job.cancel.cancel();
            }
        }
        commands
    }

    fn show_in_folder(&mut self, path: &Path, commands: &mut Vec<Command>) {
        if let Some(parent) = path.parent() {
            self.tab_mut().select_after_load = Some(path.to_path_buf());
            // Out of the map: the folder is shown as it was left.
            if self.tab().view == ViewMode::Map {
                self.tab_mut().view = ViewMode::List;
            }
            commands.push(Command::Go(Location::Dir(parent.to_path_buf())));
        }
    }

    fn dupes_tab(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        ui.horizontal(|ui| {
            ui.label(tr("Files of at least"));
            ui.add(
                egui::DragValue::new(&mut self.cleanup.min_kb)
                    .range(1..=10_000_000)
                    .suffix(" KB"),
            );
            if Button::new(if self.cleanup.groups.is_some() {
                tr("Search again")
            } else {
                tr("Find duplicates")
            })
            .size(Size::Sm)
            .variant(ButtonVariant::Primary)
            .show(ui)
            .clicked()
            {
                self.find_duplicates();
            }
        });
        let Some(groups) = self.cleanup.groups.clone() else {
            ui.label(
                RichText::new(tr(
                    "Compares sizes, then the start and end of files, then their whole content (BLAKE3).",
                ))
                .color(t.text_muted),
            );
            return;
        };
        if groups.is_empty() {
            ui.label(tr("No duplicate files found."));
            return;
        }
        let waste: u64 = groups.iter().map(Group::reclaimable).sum();
        ui.label(
            RichText::new(trf!(
                "{n} groups · {size} can be won back",
                n = groups.len(),
                size = format::size(waste)
            ))
            .strong(),
        );
        ui.horizontal_wrapped(|ui| {
            let before = (self.cleanup.rule, self.cleanup.keep_folder.clone());
            ui.label(tr("Keep:"));
            ui.selectable_value(&mut self.cleanup.rule, RuleChoice::Newest, tr("Newest"));
            ui.selectable_value(&mut self.cleanup.rule, RuleChoice::Oldest, tr("Oldest"));
            ui.selectable_value(&mut self.cleanup.rule, RuleChoice::ShortestPath, tr("Shortest path"));
            ui.selectable_value(&mut self.cleanup.rule, RuleChoice::InFolder, tr("In folder:"));
            if self.cleanup.rule == RuleChoice::InFolder {
                ui.add(
                    crate::fonts::field(&mut self.cleanup.keep_folder)
                        .hint_text("/path/to/keep")
                        .desired_width(200.0),
                );
            }
            if before != (self.cleanup.rule, self.cleanup.keep_folder.clone()) {
                self.apply_rule();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("The other copies:"));
            ui.selectable_value(&mut self.cleanup.resolve, Resolve::Trash, tr("Move to trash"));
            ui.selectable_value(
                &mut self.cleanup.resolve,
                Resolve::HardLink,
                tr("Replace with hard links"),
            );
            ui.selectable_value(&mut self.cleanup.resolve, Resolve::Reflink, tr("Replace with clones"));
            let label = match self.cleanup.resolve {
                Resolve::Trash => tr("Clean up duplicates"),
                _ => tr("Replace duplicates"),
            };
            if Button::new(label)
                .size(Size::Sm)
                .variant(ButtonVariant::Primary)
                .show(ui)
                .clicked()
            {
                self.resolve_duplicates();
            }
        });
        ui.add_space(6.0);
        let mut show = None;
        for (gi, g) in groups.iter().enumerate().take(500) {
            egui::Frame::new()
                .fill(t.surface)
                .corner_radius(crisol::style::get(ui.ctx()).container())
                .inner_margin(6)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(trf!(
                                "{size} × {n} copies",
                                size = format::size(g.size),
                                n = g.files.len()
                            ))
                            .color(t.text_muted),
                        );
                        self.compare_button(ui, g);
                    });
                    if self.cleanup.compare.as_ref().is_some_and(|c| c.is_of(g)) {
                        self.compare_copies(ui, gi, g, &mut show);
                        return;
                    }
                    for (fi, f) in g.files.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let kept = self.cleanup.keep.get(gi) == Some(&fi);
                            if ui.radio(kept, "").on_hover_text(tr("Keep this copy")).clicked()
                                && let Some(k) = self.cleanup.keep.get_mut(gi)
                            {
                                *k = fi;
                            }
                            let color = if kept { t.success } else { t.text };
                            let mut name = f.path.display().to_string();
                            if !f.links.is_empty() {
                                name.push_str(&trf!("  (+{n} hard links)", n = f.links.len()));
                            }
                            // The button and the date first, at the right: the path takes the rest.
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if IconButton::new("folder-open", tr("Show in folder"))
                                    .size(IconButtonSize::Small)
                                    .show(ui, &mut self.icons)
                                    .clicked()
                                {
                                    show = Some(f.path.clone());
                                }
                                ui.label(RichText::new(when(f.modified as i64)).color(t.text_muted));
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.add(egui::Label::new(RichText::new(name).color(color)).truncate());
                                });
                            });
                        });
                    }
                });
            ui.add_space(4.0);
        }
        if let Some(p) = show {
            self.show_in_folder(&p, commands);
        }
    }

    fn similar_tab(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        if Button::new(tr("Find similar pictures"))
            .size(Size::Sm)
            .variant(ButtonVariant::Primary)
            .show(ui)
            .clicked()
        {
            self.find_similar();
        }
        let Some(groups) = self.cleanup.similar.clone() else {
            ui.label(
                RichText::new(tr(
                    "Finds pictures that look alike (resized, re-saved or lightly edited copies).",
                ))
                .color(t.text_muted),
            );
            return;
        };
        if groups.is_empty() {
            ui.label(tr("No similar pictures found."));
        }
        let mut show = None;
        let mut trash = None;
        for g in &groups {
            egui::Frame::new()
                .fill(t.surface)
                .corner_radius(crisol::style::get(ui.ctx()).container())
                .inner_margin(6)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        for p in g {
                            ui.vertical(|ui| {
                                ui.set_width(140.0);
                                if let Some(tex) = self.thumbs.get(p) {
                                    let size = tex.resolution_vec2();
                                    let scale = (130.0 / size.x).min(90.0 / size.y);
                                    ui.image((tex.id(), size * scale));
                                } else {
                                    ui.add_space(90.0);
                                }
                                let name = p
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                ui.label(RichText::new(name).size(crate::fonts::size(ui.ctx(), 11.0)))
                                    .on_hover_text(p.display().to_string());
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    if IconButton::new("folder-open", tr("Show in folder"))
                                        .size(IconButtonSize::Small)
                                        .show(ui, &mut self.icons)
                                        .clicked()
                                    {
                                        show = Some(p.clone());
                                    }
                                    if IconButton::new("trash-2", tr("Move to trash"))
                                        .size(IconButtonSize::Small)
                                        .color(t.danger)
                                        .show(ui, &mut self.icons)
                                        .clicked()
                                    {
                                        trash = Some(p.clone());
                                    }
                                });
                            });
                        }
                    });
                });
            ui.add_space(4.0);
        }
        if let Some(p) = show {
            self.show_in_folder(&p, commands);
        }
        if let Some(p) = trash {
            if let Some(groups) = &mut self.cleanup.similar {
                for g in groups.iter_mut() {
                    g.retain(|x| *x != p);
                }
                groups.retain(|g| g.len() > 1);
            }
            self.trash_with_summary(vec![p]);
        }
    }

    fn suggestions_tab(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            Switch::new(&mut self.cleanup.home_caches)
                .label(tr("Include package caches in the home folder"))
                .show(ui);
            if Button::new(tr("Find"))
                .size(Size::Sm)
                .variant(ButtonVariant::Primary)
                .show(ui)
                .clicked()
            {
                self.find_suggestions();
            }
        });
        let Some(list) = self.cleanup.suggestions.clone() else {
            ui.label(
                RichText::new(tr(
                    "Looks for build outputs (target/, node_modules/, __pycache__…) and download caches that \
                     are rebuilt or downloaded again when needed.",
                ))
                .color(t.text_muted),
            );
            return;
        };
        if list.is_empty() {
            ui.label(tr("Nothing to clean here."));
            return;
        }
        let picked: u64 = list
            .iter()
            .filter(|s| self.cleanup.checked.contains(&s.path))
            .map(|s| s.bytes)
            .sum();
        egui::Grid::new("cleanup-suggestions")
            .num_columns(3)
            .max_col_width((ui.available_width() - 260.0).max(160.0))
            .spacing([14.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                for s in &list {
                    let mut on = self.cleanup.checked.contains(&s.path);
                    if ui.checkbox(&mut on, s.path.display().to_string()).changed() {
                        if on {
                            self.cleanup.checked.insert(s.path.clone());
                        } else {
                            self.cleanup.checked.remove(&s.path);
                        }
                    }
                    ui.label(RichText::new(format::size(s.bytes)).strong());
                    ui.label(RichText::new(tr(s.what)).color(t.text_muted));
                    ui.end_row();
                }
            });
        ui.add_space(6.0);
        if Button::new(&trf!("Move {size} to the trash", size = format::size(picked)))
            .variant(ButtonVariant::Primary)
            .enabled(!self.cleanup.checked.is_empty())
            .show(ui)
            .clicked()
        {
            let paths: Vec<PathBuf> = self.cleanup.checked.iter().cloned().collect();
            self.trash_with_summary(paths);
        }
        ui.label(
            RichText::new(tr(
                "The space comes back when the trash is emptied (see the Trash tab).",
            ))
            .color(t.text_muted)
            .size(crate::fonts::size(ui.ctx(), 11.5)),
        );
    }

    fn leftovers_tab(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        if Button::new(tr("Find empty folders and broken links"))
            .size(Size::Sm)
            .variant(ButtonVariant::Primary)
            .show(ui)
            .clicked()
        {
            self.find_leftovers();
        }
        let Some(left) = self.cleanup.leftovers.clone() else {
            return;
        };
        if left.empty_dirs.is_empty() && left.broken_links.is_empty() {
            ui.label(tr("No empty folders or broken links."));
            return;
        }
        for (title, list) in [
            (tr("Empty folders"), &left.empty_dirs),
            (tr("Broken links"), &left.broken_links),
        ] {
            if list.is_empty() {
                continue;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{title} ({})", list.len())).strong());
                if Button::new(tr("Move all to the trash"))
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    self.trash_with_summary(list.clone());
                }
            });
            for p in list.iter().take(1000) {
                path_label(ui, p, t.text_muted);
            }
        }
    }

    /// What the button of the trash empties.
    fn old_trash(&self, items: &[ferret_core::trash::Entry]) -> Vec<ferret_core::trash::Entry> {
        let c = &self.cleanup;
        if !c.trash_by_date {
            return ferret_core::trash::older_than(items, c.trash_days, now_secs());
        }
        let day = c.trash_date.trim();
        // Half a date empties nothing.
        if day.len() != 10 || ferret_core::query::parse_date(day).is_none() {
            return Vec::new();
        }
        let before = |e: &&ferret_core::trash::Entry| when(e.deleted).get(..10).is_some_and(|d| d < day);
        items.iter().filter(before).cloned().collect()
    }

    fn trash_tab(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        if !ferret_core::trash::CAN_LIST {
            ui.label(tr("Listing and restoring the trash is not available on this system."));
            return;
        }
        let items = match &self.cleanup.trash {
            None => {
                ui.label(tr("Loading…"));
                return;
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).color(t.danger));
                return;
            }
            Some(Ok(items)) => items.clone(),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(trf!("{x} in the trash.", x = format::items(items.len() as u64)));
            ui.label(tr("Empty what was deleted"));
            ui.selectable_value(&mut self.cleanup.trash_by_date, false, tr("More than some days ago"));
            ui.selectable_value(&mut self.cleanup.trash_by_date, true, tr("Before a date"));
            if self.cleanup.trash_by_date {
                ui.add(
                    egui::TextEdit::singleline(&mut self.cleanup.trash_date)
                        .hint_text(tr("YYYY-MM-DD"))
                        .desired_width(crate::fonts::size(ui.ctx(), 90.0)),
                );
            } else {
                ui.add(
                    egui::DragValue::new(&mut self.cleanup.trash_days)
                        .range(0..=3650)
                        .suffix(tr(" days")),
                );
            }
            let old = self.old_trash(&items);
            if Button::new(&trf!("Delete {x} for good", x = format::items(old.len() as u64)))
                .size(Size::Sm)
                .variant(ButtonVariant::Destructive)
                .show(ui)
                .clicked()
                && !old.is_empty()
            {
                self.spawn_clean(move |out, _| {
                    let n = old.len();
                    out.send(CleanMsg::Done(ferret_core::trash::purge(&old).map(|()| {
                        trf!("Deleted {items} from the trash", items = format::items(n as u64))
                    })));
                });
            }
        });
        ui.add_space(6.0);
        let mut restore = None;
        let mut purge = None;
        // The date and the buttons have their place, and the name and the folder share the rest.
        // The date is text: it grows with it.
        let fixed = crate::fonts::size(ui.ctx(), 190.0);
        let half = ((ui.available_width() - 3.0 * 14.0 - fixed) / 2.0).max(80.0);
        egui::Grid::new("trash-items")
            .num_columns(4)
            .max_col_width(half.max(crate::fonts::size(ui.ctx(), 130.0)))
            .spacing([14.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                for item in items.iter().take(2000) {
                    ui.scope(|ui| {
                        ui.set_max_width(half);
                        ui.add(egui::Label::new(&item.name).truncate())
                            .on_hover_text(item.original.display().to_string());
                    });
                    ui.scope(|ui| {
                        ui.set_max_width(half);
                        path_label(ui, item.original.parent().unwrap_or(Path::new("")), t.text_muted);
                    });
                    ui.label(RichText::new(when(item.deleted)).color(t.text_muted));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if IconButton::new("rotate-ccw", tr("Restore"))
                            .size(IconButtonSize::Small)
                            .show(ui, &mut self.icons)
                            .clicked()
                        {
                            restore = Some(item.clone());
                        }
                        if IconButton::new("trash-2", tr("Delete permanently"))
                            .size(IconButtonSize::Small)
                            .color(t.danger)
                            .show(ui, &mut self.icons)
                            .clicked()
                        {
                            purge = Some(item.clone());
                        }
                    });
                    ui.end_row();
                }
            });
        if let Some(item) = restore {
            self.spawn_clean(move |out, _| {
                let name = item.name.clone();
                out.send(CleanMsg::Done(
                    ferret_core::trash::restore(&[item]).map(|()| trf!("Restored {name}", name = name)),
                ));
            });
        }
        if let Some(item) = purge {
            self.spawn_clean(move |out, _| {
                let name = item.name.clone();
                out.send(CleanMsg::Done(
                    ferret_core::trash::purge(&[item]).map(|()| trf!("Deleted {name} for good", name = name)),
                ));
            });
        }
    }
}

/// A path that never makes the window wider: the rest of it is seen with the pointer over it.
fn path_label(ui: &mut egui::Ui, path: &Path, color: egui::Color32) {
    let text = path.display().to_string();
    ui.add(egui::Label::new(RichText::new(&text).color(color)).truncate())
        .on_hover_text(text);
}
