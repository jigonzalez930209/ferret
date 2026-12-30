//! Folders with instant search: which they are and keeping them up to date.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::index::{self, Options};
use ferret_core::search::{Request, SearchMsg};
use ferret_core::worker::{self, Job};

use crate::app::App;
use crate::tab::IndexedFolder;

/// How often the indexes are looked over while Ferret is open.
const EVERY: Duration = Duration::from_secs(15 * 60);

#[derive(Default)]
pub struct Indexing {
    job: Option<(PathBuf, Job<SearchMsg>)>,
    waiting: Vec<PathBuf>,
    last: Option<Instant>,
    /// To delete: on Windows, not while a search still has them open.
    forget: Vec<PathBuf>,
}

impl App {
    pub(crate) fn index_file(&self, root: &Path) -> Option<PathBuf> {
        let dir = if self.tips_on {
            index::default_dir()?
        } else {
            // Tests keep theirs with the rest of their files.
            self.config_dir.as_ref()?.join("index")
        };
        Some(index::file_for(&dir, root))
    }

    /// The indexed folder `dir` is in, if any.
    pub(crate) fn index_for(&self, dir: Option<&Path>) -> Option<IndexedFolder> {
        let dir = dir?;
        let roots = self.settings.indexed_folders.iter().filter(|r| dir.starts_with(r));
        let root = roots.max_by_key(|r| r.components().count())?.clone();
        Some(IndexedFolder {
            file: self.index_file(&root)?,
            options: Options {
                exclude: self.settings.index_exclude.clone(),
                max_names: self.settings.index_limit_k as usize * 1000,
                contents: self.settings.index_contents,
            },
            root,
        })
    }

    pub fn set_indexed(&mut self, folder: &Path, on: bool) {
        let folders = &mut self.settings.indexed_folders;
        folders.retain(|f| f != folder);
        if on {
            folders.push(folder.to_path_buf());
            self.indexing.waiting.push(folder.to_path_buf());
        } else if let Some(file) = self.index_file(folder) {
            self.indexing.job = None;
            ferret_core::live::forget(&file);
            self.indexing.forget.extend([index::facts_for(&file), file]);
            self.forget_files();
        }
        self.save_settings();
    }

    fn forget_files(&mut self) {
        self.indexing.forget.retain(|file| {
            let gone = std::fs::remove_file(file);
            gone.is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
        });
    }

    pub fn indexing_now(&self) -> bool {
        self.indexing.job.is_some() || !self.indexing.waiting.is_empty()
    }

    pub(crate) fn poll_index(&mut self) {
        if !self.indexing.forget.is_empty() {
            self.forget_files();
        }
        let due = self.indexing.last.is_none_or(|t| t.elapsed() > EVERY);
        if due && !self.settings.indexed_folders.is_empty() {
            self.indexing.last = Some(Instant::now());
            self.indexing.waiting.clone_from(&self.settings.indexed_folders);
        }
        if let Some((root, job)) = &self.indexing.job
            && job.drain().iter().any(|m| matches!(m, SearchMsg::Done))
        {
            let read = root.clone();
            self.indexing.job = None;
            self.follow_index(&read);
        }
        if self.indexing.job.is_some() {
            return;
        }
        let Some(root) = self.indexing.waiting.pop() else {
            return;
        };
        // A disconnected drive must not empty its index.
        let Some(folder) = self
            .index_for(Some(&root))
            .filter(|_| ferret_core::reach::is_dir(&root))
        else {
            return;
        };
        let job = worker::spawn("index", self.waker.clone(), move |out, cancel| {
            let request = Request {
                root: &folder.root,
                query: "",
                show_hidden: true,
                gitignore: false,
                limit: usize::MAX,
                label_of: Arc::new(|_| None),
            };
            index::search(&folder.root, &folder.file, &folder.options, &request, out, cancel);
        });
        self.indexing.job = Some((root, job));
    }

    /// From now on the system tells what changes there, when that is wanted.
    fn follow_index(&self, root: &Path) {
        if let Some(folder) = self
            .index_for(Some(root))
            .filter(|f| self.settings.index_live && f.root == root)
        {
            ferret_core::live::keep(&folder.root, &folder.file, &folder.options);
        }
    }

    /// In Settings: the folders, what is left out and the limit.
    pub(crate) fn index_section(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        crate::preferences::heading(ui, tr("Instant search"));
        ui.label(tr("Ferret remembers the names in these folders and answers at once."));
        let mut remove = None;
        for folder in &self.settings.indexed_folders {
            ui.horizontal(|ui| {
                ui.label(folder.display().to_string());
                let button = ui.small_button(tr("Remove"));
                button.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, trf!("Remove {path}", path = folder.display()))
                });
                if button.clicked() {
                    remove = Some(folder.clone());
                }
            });
        }
        if let Some(folder) = remove {
            self.set_indexed(&folder, false);
        }
        if let Some(dir) = self
            .current_dir()
            .filter(|d| !self.settings.indexed_folders.contains(d))
        {
            let name = trf!("Add {path}", path = dir.display());
            if ui.button(name).clicked() {
                self.set_indexed(&dir, true);
            }
        }
        if self.indexing_now() {
            ui.label(RichText::new(tr("Reading names…")).color(t.text_muted));
        }
        if self.settings.indexed_folders.is_empty() {
            return;
        }
        let id = egui::Id::unique("ferret-index-exclude");
        let mut text = ui
            .data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| self.settings.index_exclude.join(", "));
        ui.horizontal(|ui| {
            ui.label(tr("Do not remember"));
            let field = ui
                .add(crate::fonts::field(&mut text).desired_width(260.0))
                .on_hover_text(tr(
                    "Folder names, separated by commas. They are still searched, only slower.",
                ));
            if field.changed() {
                self.settings.index_exclude = text
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
                self.save_settings();
            }
        });
        ui.data_mut(|d| d.insert_temp(id, text));
        ui.horizontal(|ui| {
            ui.label(tr("At most"));
            let limit = egui::DragValue::new(&mut self.settings.index_limit_k)
                .range(10..=10_000)
                .suffix(tr(" thousand names"));
            if ui.add(limit).changed() {
                self.save_settings();
            }
        });
        let live = ui
            .checkbox(
                &mut self.settings.index_live,
                tr("Up to date at every moment, and not only every few minutes"),
            )
            .on_hover_text(tr(
                "The system tells Ferret what changes in these folders. On Linux there is a limit of folders: past it, each search looks at the disk.",
            ));
        if live.changed() {
            for root in &self.settings.indexed_folders {
                if self.settings.index_live {
                    self.follow_index(root);
                } else if let Some(file) = self.index_file(root) {
                    ferret_core::live::forget(&file);
                }
            }
            self.save_settings();
        }
        let inside = ui
            .checkbox(
                &mut self.settings.index_contents,
                tr("Also what is inside the files, to search with content: quickly"),
            )
            .on_hover_text(tr(
                "Ferret reads the texts, pictures and videos of these folders little by little. It does not keep the texts, only marks of what they have.",
            ));
        if inside.changed() {
            if self.settings.index_contents {
                self.indexing.forget.clear();
                self.indexing.waiting.clone_from(&self.settings.indexed_folders);
            } else {
                self.indexing.job = None;
                let files = self.settings.indexed_folders.iter().filter_map(|f| self.index_file(f));
                let facts: Vec<_> = files.map(|f| index::facts_for(&f)).collect();
                self.indexing.forget.extend(facts);
                self.forget_files();
            }
            self.save_settings();
        }
    }
}
