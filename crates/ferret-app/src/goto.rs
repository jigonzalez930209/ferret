//! Go Anywhere: a part of a name is enough. First what was visited, starred or is a place, and
//! then all that instant search knows. All of it is looked for away from the window.
use std::path::{Path, PathBuf};

use crisol::components::prelude::*;
use crisol::egui::{self, Key, RichText, Sense};
use crisol::theme;
use ferret_core::entry::{Entry, EntryKind};
use ferret_core::fold::{fold, similar};
use ferret_core::i18n::tr;
use ferret_core::live;
use ferret_core::reach;
use ferret_core::worker::{self, Cancel, Job};

use crate::app::App;
use crate::commands::Command;
use crate::tab::Location;
use crate::undo_ui::unix_now;

const MOST: usize = 40;

/// Why something is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum From {
    Visited,
    Place,
    Starred,
    Opened,
    Index,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    path: PathBuf,
    is_dir: bool,
    from: From,
}

#[derive(Default)]
pub struct Goto {
    pub open: bool,
    pub query: String,
    selected: usize,
    /// What the rows answer to.
    asked: Option<String>,
    job: Option<Job<Vec<Row>>>,
    rows: Vec<Row>,
}

impl Goto {
    /// What is offered now, the best first.
    pub fn paths(&self) -> Vec<&Path> {
        self.rows.iter().map(|r| &*r.path).collect()
    }

    pub fn waits(&self) -> bool {
        self.job.is_some()
    }
}

/// How far `path` is from what is asked: its name has to have one of the words, and the rest
/// may be in its folders.
fn far(words: &[String], path: &Path, mistakes: bool) -> Option<usize> {
    let name = fold(&path.file_name().unwrap_or(path.as_os_str()).to_string_lossy());
    let place = fold(&path.parent().unwrap_or(Path::new("")).to_string_lossy());
    let mut near = None;
    for word in words {
        let this = live::far(word, &name).or_else(|| (mistakes && similar(word, &name)).then_some(5000));
        match this {
            Some(this) => near = Some(near.map_or(this, |n: usize| n.min(this))),
            None if place.contains(word.as_str()) => {}
            None => return None,
        }
    }
    near
}

/// A path that was written whole.
fn written(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    let path = match text.strip_prefix('~') {
        Some(rest) => dirs::home_dir()?.join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(text),
    };
    path.is_absolute().then_some(path)
}

fn look(known: Vec<Row>, indexes: &[(PathBuf, PathBuf)], text: &str, cancel: &Cancel) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let mut add = |mut row: Row| {
        if rows.len() >= MOST || cancel.is_cancelled() || rows.iter().any(|r| r.path == row.path) {
            return;
        }
        // A server that is away is not offered, and does not make the others wait long.
        row.is_dir = reach::is_dir(&row.path);
        if row.is_dir || row.from != From::Visited && reach::exists(&row.path) {
            rows.push(row);
        }
    };
    if let Some(path) = written(text)
        && reach::exists(&path)
    {
        let is_dir = reach::is_dir(&path);
        add(Row {
            path,
            is_dir,
            from: From::Place,
        });
    }
    let words: Vec<String> = text.split_whitespace().map(fold).collect();
    if words.is_empty() {
        known.into_iter().filter(|r| r.is_dir).for_each(&mut add);
        return rows;
    }
    let hits = live::nearest(indexes, text, MOST, cancel);
    for mistakes in [false, true] {
        let mut right: Vec<(usize, &Row)> = known
            .iter()
            .filter_map(|r| Some((far(&words, &r.path, mistakes)? / 1000, r)))
            .collect();
        // Those that are equally near stay as they came: the most visited first.
        right.sort_by_key(|(far, _)| *far);
        right.into_iter().for_each(|(_, r)| add(r.clone()));
        // What is in the index is right before what was visited is almost right.
        for hit in hits.iter().filter(|h| (h.far >= 5000) == mistakes) {
            add(Row {
                path: hit.path.clone(),
                is_dir: hit.is_dir,
                from: From::Index,
            });
        }
    }
    rows
}

impl App {
    /// What is known without looking at the disk, the most used first.
    fn known_places(&self) -> Vec<Row> {
        let row = |path: PathBuf, is_dir, from| Row { path, is_dir, from };
        let visited = self.history.frequent_folders(unix_now(), usize::MAX);
        let places = self.user_places.iter().map(|p| p.path.clone());
        let pinned = self.settings.pinned_places.iter().cloned();
        let starred = self.settings.favorites.iter().cloned();
        let here = self.current_dir();
        let mut all: Vec<Row> = visited
            .into_iter()
            .filter(|p| Some(p) != here.as_ref())
            .map(|p| row(p, true, From::Visited))
            .collect();
        all.extend(places.chain(pinned).map(|p| row(p, true, From::Place)));
        // Files are starred too: which are is seen when they are looked for.
        all.extend(starred.map(|p| row(p, true, From::Starred)));
        let opened = self.history.recent_files().into_iter();
        all.extend(opened.map(|p| row(p, false, From::Opened)));
        all
    }

    pub(crate) fn open_goto(&mut self) {
        self.goto = Goto {
            open: true,
            ..Goto::default()
        };
    }

    fn ask_goto(&mut self) {
        if let Some(rows) = self.goto.job.as_ref().and_then(|job| job.drain().pop()) {
            self.goto.rows = rows;
            self.goto.job = None;
            self.goto.selected = 0;
        }
        if self.goto.asked.as_ref() == Some(&self.goto.query) {
            return;
        }
        let text = self.goto.query.clone();
        self.goto.asked = Some(text.clone());
        let known = self.known_places();
        let roots = self.settings.indexed_folders.clone();
        let indexes: Vec<_> = roots
            .into_iter()
            .filter_map(|root| Some((root.clone(), self.index_file(&root)?)))
            .collect();
        // The one before, if it has not ended, stops here.
        self.goto.job = Some(worker::spawn("goto", self.waker.clone(), move |out, cancel| {
            let rows = look(known, &indexes, &text, cancel);
            if !cancel.is_cancelled() {
                out.send(rows);
            }
        }));
    }

    pub(crate) fn ui_goto(&mut self, ctx: &egui::Context) -> Vec<Command> {
        if !self.goto.open {
            return Vec::new();
        }
        self.ask_goto();
        let count = self.goto.rows.len();
        let (up, down, enter, escape, tab) = ctx.input(|i| {
            let key = |k| i.key_pressed(k);
            (
                key(Key::ArrowUp),
                key(Key::ArrowDown),
                key(Key::Enter),
                key(Key::Escape),
                i.modifiers.command,
            )
        });
        if count > 0 {
            let at = self.goto.selected;
            self.goto.selected = match (up, down) {
                (true, _) => at.checked_sub(1).unwrap_or(count - 1),
                (_, true) => (at + 1) % count,
                _ => at.min(count - 1),
            };
        }
        // What is shown is not yet the answer to what is written.
        let mut chosen = (enter && !self.goto.waits()).then_some(self.goto.selected);
        if enter && self.goto.waits() {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("ferret-goto-enter"), true));
        } else if !self.goto.waits()
            && ctx
                .data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("ferret-goto-enter")))
                .is_some()
        {
            chosen = Some(self.goto.selected);
        }
        let t = theme::current(ctx);
        let light = !self.is_dark();
        let home = dirs::home_dir();
        let mut open = true;
        Dialog::new("ferret-goto", tr("Go Anywhere"), &mut open)
            .close(tr("Close"))
            .width(560.0)
            .show(ctx, |ui| {
                let edit = ui.add(
                    crate::fonts::field(&mut self.goto.query)
                        .desired_width(f32::INFINITY)
                        .hint_text(tr("Part of the name of a folder or a file")),
                );
                edit.request_focus();
                ui.add_space(6.0);
                let height = crate::sheet::room(ctx, 380.0);
                let list = egui::ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height);
                list.auto_shrink(false).show(ui, |ui| {
                    if self.goto.rows.is_empty() && !self.goto.waits() {
                        let text = if self.goto.query.trim().is_empty() {
                            tr("The folders you visit will be here, the most visited first.")
                        } else {
                            tr("Nothing with that name.")
                        };
                        ui.label(RichText::new(text).color(t.text_muted));
                        if self.settings.indexed_folders.is_empty() {
                            ui.label(
                                RichText::new(tr(
                                    "To find files too, add their folder to Instant search, in Settings.",
                                ))
                                .color(t.text_muted),
                            );
                        }
                    }
                    for (n, row) in self.goto.rows.iter().enumerate() {
                        let selected = n == self.goto.selected;
                        let size = egui::vec2(ui.available_width(), 40.0);
                        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                        let name = ferret_core::places::folder_name(&row.path);
                        let parent = row.path.parent().map(|p| short(p, home.as_deref())).unwrap_or_default();
                        crate::views::tell_item(&resp, selected, &format!("{name}, {parent}"));
                        if selected {
                            // The field keeps the keyboard, and this is what is said.
                            ui.ctx().accesskit_node_builder(edit.id, |field| {
                                field.set_active_descendant(resp.id.accesskit_id());
                            });
                            ui.painter().rect_filled(rect, 4.0, t.selection);
                            if up || down {
                                resp.scroll_to_me(None);
                            }
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 4.0, t.hover);
                        }
                        if ui.is_rect_visible(rect) {
                            let entry = bare(row, &name);
                            let at = egui::pos2(rect.left() + 20.0, rect.center().y);
                            if let Some((icon, tint)) =
                                crate::views::file_icon(&mut self.icons, ctx, &entry, light, 20.0)
                            {
                                let area = egui::Rect::from_center_size(at, egui::vec2(20.0, 20.0));
                                egui::Image::new(&icon).tint(tint).paint_at(ui, area);
                            }
                            let left = rect.left() + 40.0;
                            let room = rect.width() - 72.0;
                            let line = |text: &str, size: f32, color, y: f32| {
                                let font = crate::fonts::proportional(ctx, size);
                                let job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
                                let wrap = egui::text::TextWrapping::truncate_at_width(room);
                                let galley = ui.painter().layout_job(egui::text::LayoutJob { wrap, ..job });
                                let y = y - galley.size().y / 2.0;
                                ui.painter().galley(egui::pos2(left, y), galley, color);
                            };
                            line(&name, 13.0, t.text, rect.center().y - 8.0);
                            line(&parent, 11.0, t.text_muted, rect.center().y + 9.0);
                            let mark = match row.from {
                                From::Visited | From::Opened => "clock",
                                From::Place => "pin",
                                From::Starred => "star",
                                From::Index => "",
                            };
                            if !mark.is_empty() {
                                let at = egui::pos2(rect.right() - 18.0, rect.center().y);
                                self.icons.paint(ui, mark, at, 14.0, t.text_muted);
                            }
                        }
                        if resp.clicked() {
                            chosen = Some(n);
                        }
                    }
                });
                ui.add_space(4.0);
                let keys = tr("Enter goes there · Ctrl+Enter in a new tab");
                ui.label(RichText::new(keys).small().color(t.text_muted));
            });
        let mut out = Vec::new();
        if let Some(row) = chosen.and_then(|n| self.goto.rows.get(n)) {
            let path = row.path.clone();
            out.push(match (row.is_dir, tab) {
                (true, false) => Command::Go(Location::Dir(path)),
                (true, true) => Command::OpenInNewTab(path),
                (false, false) => Command::Reveal(path),
                (false, true) => Command::RevealInNewTab(path),
            });
            open = false;
        }
        if !open || escape {
            self.goto = Goto::default();
        }
        out
    }
}

/// `path` with the folder of the user as `~`.
fn short(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

/// Enough to know its icon, without asking the disk.
fn bare(row: &Row, name: &str) -> Entry {
    Entry {
        name: name.to_owned(),
        path: row.path.clone(),
        kind: if row.is_dir { EntryKind::Dir } else { EntryKind::File },
        is_symlink: false,
        hidden: false,
        cloud: None,
        size: 0,
        items: None,
        total: None,
        modified: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_visited_goes_first_among_those_equally_near() {
        let words = |t: &str| t.split_whitespace().map(fold).collect::<Vec<_>>();
        let far = |text: &str, path: &str| far(&words(text), Path::new(path), false).map(|f| f / 1000);
        assert_eq!(far("musica", "/home/u/Música"), Some(0));
        assert_eq!(far("mus", "/home/u/Música"), Some(1));
        assert_eq!(far("u mus", "/home/u/Música"), Some(1));
        assert_eq!(far("home", "/home/u/Música"), None, "only in its folders");
        assert_eq!(written("~"), dirs::home_dir());
        assert_eq!(written("some/thing"), None);
    }
}
