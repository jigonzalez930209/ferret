//! Folder names offered by the path bar: the folders next to a breadcrumb, and the
//! completions while a path is typed. Read on a worker, one folder at a time.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::{Path, PathBuf};

use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::entry::natural_cmp;
use ferret_core::worker::{self, Job};

use crate::app::App;
use crate::commands::Command;
use crate::tab::Location;

const SHOWN: usize = 12;

#[derive(Default)]
pub struct FolderNames {
    dir: Option<PathBuf>,
    names: Vec<String>,
    job: Option<Job<Vec<String>>>,
    /// The completion marked with the arrow keys.
    pub marked: usize,
}

impl FolderNames {
    /// The folders in `dir`, once they are read.
    fn of(&mut self, dir: &Path, waker: &worker::Waker) -> &[String] {
        if self.dir.as_deref() != Some(dir) {
            self.dir = Some(dir.to_path_buf());
            self.names.clear();
            let dir = dir.to_path_buf();
            self.job = Some(worker::spawn("folder-names", waker.clone(), move |out, _| {
                let mut names: Vec<String> = std::fs::read_dir(&dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|e| e.path().is_dir())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect();
                names.sort_by(|a, b| natural_cmp(a, b));
                out.send(names);
            }));
        }
        if let Some(job) = &self.job
            && let Some(names) = job.drain().pop()
        {
            self.names = names;
            self.job = None;
        }
        &self.names
    }

    /// Reads the folder again next time.
    pub fn forget(&mut self) {
        *self = Self::default();
    }
}

/// `~/x` with the home folder in place of `~`.
pub fn expand_home(text: &str) -> PathBuf {
    match text.strip_prefix('~') {
        Some(rest) => dirs::home_dir().map_or_else(
            || PathBuf::from(text),
            |h| h.join(rest.trim_start_matches(['/', std::path::MAIN_SEPARATOR])),
        ),
        None => PathBuf::from(text),
    }
}

/// The folder a typed path is in and the name being written.
fn split_typed(text: &str) -> Option<(PathBuf, &str)> {
    let at = text.rfind(['/', std::path::MAIN_SEPARATOR])?;
    let (dir, name) = text.split_at_checked(at + 1)?;
    Some((expand_home(dir), name))
}

impl App {
    /// Folders that continue the typed path, as full paths.
    pub(crate) fn completions(&mut self, text: &str) -> Vec<String> {
        let Some((dir, name)) = split_typed(text) else {
            return Vec::new();
        };
        let typed = text.len() - name.len();
        let prefix = name.to_lowercase();
        let waker = self.waker.clone();
        self.folder_names
            .of(&dir, &waker)
            .iter()
            .filter(|n| n.to_lowercase().starts_with(&prefix) && (!n.starts_with('.') || prefix.starts_with('.')))
            .take(SHOWN)
            .map(|n| {
                format!(
                    "{}{n}{}",
                    text.get(..typed).unwrap_or_default(),
                    std::path::MAIN_SEPARATOR
                )
            })
            .collect()
    }

    /// The path being typed, with completions under it: Tab or a click takes one, the
    /// arrows choose.
    pub(crate) fn path_field(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let Some(mut text) = self.path_edit.take() else { return };
        let options = self.completions(&text);
        let (tab, down, up) = ui.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
            )
        });
        if !options.is_empty() {
            let n = options.len();
            let marked = self.folder_names.marked.min(n - 1);
            self.folder_names.marked = match (down, up) {
                (true, _) => (marked + 1) % n,
                (_, true) => (marked + n - 1) % n,
                _ => marked,
            };
        }
        let id = ui.scope_id().with("ferret-path-field");
        let mut taken = tab.then(|| options.get(self.folder_names.marked).cloned()).flatten();
        let response = ui.add(
            crate::fonts::field(&mut text)
                .id(id)
                .lock_focus(true)
                .font(egui::TextStyle::Body.resolve(ui.style()))
                .desired_width(ui.available_width()),
        );
        if std::mem::take(&mut self.focus_path_edit) {
            response.request_focus();
        }
        let t = theme::current(ui.ctx());
        let mut over_list = false;
        if response.has_focus() || response.lost_focus() {
            let area = egui::Area::new(id.with("list"))
                .order(egui::Order::Foreground)
                .fixed_pos(response.rect.left_bottom() + egui::vec2(0.0, 4.0));
            if !options.is_empty() {
                let list = area.show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_min_width(response.rect.width().min(360.0));
                        for (i, option) in options.iter().enumerate() {
                            let name = Path::new(option)
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let marked = i == self.folder_names.marked;
                            let color = if marked { t.text } else { t.text_muted };
                            if ui.selectable_label(marked, RichText::new(name).color(color)).clicked() {
                                taken = Some(option.clone());
                            }
                        }
                    });
                });
                over_list = list.response.contains_pointer();
            }
        }
        if response.changed() {
            self.folder_names.marked = 0;
        }
        if let Some(path) = taken {
            text = path;
            self.folder_names.marked = 0;
            response.request_focus();
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let end = egui::text::CCursor::new(text.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ui.ctx(), id);
            self.path_edit = Some(text);
            return;
        }
        if response.lost_focus() && !over_list {
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                commands.push(Command::Go(Location::Dir(
                    // Without the "/" at the end: folder settings are kept by path.
                    expand_home(text.trim()).components().collect(),
                )));
            }
            self.folder_names.forget();
            return;
        }
        self.path_edit = Some(text);
    }

    /// The `/` after a breadcrumb: a menu with the folders inside it.
    pub(crate) fn crumb_menu(&mut self, ui: &mut egui::Ui, dir: &Path, next: Option<&Path>) -> Option<PathBuf> {
        let t = theme::current(ui.ctx());
        let slash = ui
            .add(
                egui::Label::new(RichText::new("/").color(t.text_muted))
                    .selectable(false)
                    .sense(egui::Sense::click()),
            )
            .on_hover_text(tr("Folders here"));
        slash.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                trf!("Folders in {path}", path = dir.display()),
            )
        });
        let mut chosen = None;
        if slash.clicked() {
            self.folder_names.forget();
        }
        let waker = self.waker.clone();
        let names = &mut self.folder_names;
        egui::Popup::menu(&slash).show(|ui| {
            ui.set_min_width(180.0);
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                let folders = names.of(dir, &waker);
                if folders.is_empty() {
                    ui.label(RichText::new(tr("No folders")).color(t.text_muted));
                }
                for name in folders.iter().filter(|n| !n.starts_with('.')) {
                    let path = dir.join(name);
                    if ui.selectable_label(next == Some(path.as_path()), name).clicked() {
                        chosen = Some(path);
                    }
                }
            });
        });
        chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_paths() {
        assert_eq!(split_typed("/usr/sh"), Some((PathBuf::from("/usr/"), "sh")));
        assert_eq!(split_typed("nothing"), None);
        if let Some(home) = dirs::home_dir() {
            assert_eq!(expand_home("~/a"), home.join("a"));
            assert_eq!(split_typed("~/a"), Some((home.join(""), "a")));
        }
    }
}
