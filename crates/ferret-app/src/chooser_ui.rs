//! Ferret as the Open and Save window of another program: the same window, with a bar below
//! that says what is asked. The answer goes to who opened it when the window closes.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crisol::components::PromptAction;
use crisol::components::prelude::*;
use crisol::egui::{self, Align, Key, Layout, Modifiers};
use crisol::theme;
use ferret_core::chooser::{Answer, Matcher, Request, What, uri_of};
use ferret_core::i18n::tr;
use ferret_core::{reach, trf};

use crate::app::App;
use crate::button::Button;
use crate::tab::{Location, Tab};

/// What the lists show while something is chosen.
#[derive(Debug, Default)]
pub struct Shown {
    folders: bool,
    matcher: Option<Matcher>,
}

impl Shown {
    pub fn takes(&self, entry: &ferret_core::entry::Entry) -> bool {
        entry.is_dir() || (!self.folders && self.matcher.as_ref().is_none_or(|m| m.takes(&entry.name)))
    }
}

/// Where the answer is left. Empty: the user did not want.
pub type Slot = Arc<Mutex<Option<Answer>>>;

pub struct Chooser {
    pub request: Request,
    pub name: String,
    filter: usize,
    choices: BTreeMap<String, String>,
    shown: Arc<Shown>,
    answer: Slot,
    /// It is there already: whether it is replaced is being asked.
    replace: Option<PathBuf>,
    /// The name has not had the keyboard yet.
    opens: bool,
    /// The file whose name was put in the field.
    named: Option<PathBuf>,
}

impl Chooser {
    fn new(request: Request, answer: Slot) -> Self {
        let choices = request
            .choices
            .iter()
            .map(|c| {
                // A yes or no that says nothing is a no.
                let empty = c.options.is_empty() && c.value.is_empty();
                (c.id.clone(), if empty { "false".into() } else { c.value.clone() })
            })
            .collect();
        let mut chooser = Self {
            name: request.name.clone(),
            filter: request.filter,
            choices,
            shown: Arc::default(),
            answer,
            replace: None,
            opens: true,
            named: None,
            request,
        };
        chooser.look();
        chooser
    }

    fn look(&mut self) {
        self.shown = Arc::new(Shown {
            folders: self.request.folders,
            matcher: self.request.filters.get(self.filter).map(Matcher::new),
        });
    }

    fn accept_label(&self) -> &str {
        match (&self.request.accept, self.request.what) {
            (Some(own), _) if !own.is_empty() => own,
            (_, What::Save | What::SaveMany) => tr("Save"),
            _ if self.request.folders => tr("Select"),
            _ => tr("Open"),
        }
    }
}

/// The folder where the last file was chosen.
const LAST: &str = "chooser-folder";

impl App {
    /// A window that chooses files for another program. Nothing of it is kept as the last session.
    pub fn to_choose(ctx: &egui::Context, request: Request, config_dir: Option<PathBuf>, answer: Slot) -> Self {
        let last = config_dir
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join(LAST)).ok())
            .map(PathBuf::from);
        let start = [request.folder.clone(), last, dirs::home_dir()]
            .into_iter()
            .flatten()
            .find(|f| reach::exists(f) && !reach::is_no_folder(f))
            .unwrap_or_else(|| PathBuf::from("/"));
        let mut app = Self::with_config_dir(ctx, Some(start), config_dir);
        app.other = None;
        app.more.clear();
        app.slot = 0;
        app.chooser = Some(Chooser::new(request, answer));
        app.sync_chooser();
        app
    }

    /// The lists show only what can be chosen, and a file that is clicked gives its name.
    pub(crate) fn sync_chooser(&mut self) {
        let Some(chooser) = &mut self.chooser else { return };
        for tab in &mut self.tabs {
            if tab.only.as_ref().is_none_or(|only| !Arc::ptr_eq(only, &chooser.shown)) {
                tab.only = Some(chooser.shown.clone());
                tab.refilter();
            }
        }
        if chooser.request.what != What::Save {
            return;
        }
        let i = self.active.min(self.tabs.len().saturating_sub(1));
        let picked = self
            .tabs
            .get(i)
            .and_then(|tab| match tab.selected_entries().as_slice() {
                [one] if !one.is_dir() => Some(one.path.clone()),
                _ => None,
            });
        if let Some(path) = &picked
            && chooser.named != picked
            && let Some(name) = path.file_name()
        {
            chooser.name = name.to_string_lossy().into_owned();
        }
        chooser.named = picked;
    }

    /// Escape leaves, when nothing else is waiting for it.
    pub(crate) fn chooser_keys(&mut self, ctx: &egui::Context) -> bool {
        let leaves = self.chooser.as_ref().is_some_and(|c| c.replace.is_none())
            && !egui::Popup::is_any_open(ctx)
            && !self.palette_open
            && self.dnd.drag_kind().is_none()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if leaves {
            self.answer(ctx, Vec::new());
        }
        leaves
    }

    /// The folder in front, when a file can really be there.
    fn chooser_folder(&self) -> Option<&Path> {
        self.tab().location.dir()
    }

    /// What would be given now to who asked.
    fn chosen(&self) -> Vec<PathBuf> {
        let Some(chooser) = &self.chooser else {
            return Vec::new();
        };
        // What is inside an archive or in a server has no path that others can open.
        if matches!(self.tab().location, Location::Archive(..) | Location::Server(..)) {
            return Vec::new();
        }
        let folders = chooser.request.folders;
        let selected = self.tab().selected_entries();
        let mut paths: Vec<PathBuf> = selected
            .iter()
            .filter(|e| e.is_dir() == folders)
            .map(|e| e.path.clone())
            .collect();
        if paths.is_empty() && folders {
            paths.extend(self.chooser_folder().map(Path::to_path_buf));
        }
        if paths.len() > 1 && (!chooser.request.multiple || chooser.request.what != What::Open) {
            return Vec::new();
        }
        paths
    }

    fn can_accept(&self) -> bool {
        match self.chooser.as_ref().map(|c| (c.request.what, c.name.trim())) {
            Some((What::Save, name)) => !name.is_empty() && self.chooser_folder().is_some(),
            Some(_) => !self.chosen().is_empty(),
            None => false,
        }
    }

    /// The button, Enter in the name, or a file that is opened.
    pub fn accept_choice(&mut self, ctx: &egui::Context) {
        if !self.can_accept() {
            return;
        }
        let Some(chooser) = &self.chooser else { return };
        match chooser.request.what {
            What::Open => {
                let paths = self.chosen();
                self.answer(ctx, paths);
            }
            What::SaveMany => {
                let Some(folder) = self.chosen().into_iter().next() else {
                    return;
                };
                let names = chooser.request.files.clone();
                let into = folder.clone();
                // Nothing that is there is written over.
                let paths = ferret_core::worker::soon(move || {
                    let safe = names.iter().filter_map(|n| Path::new(n).file_name());
                    safe.map(|n| ferret_core::ops::unique_path(&into, &n.to_string_lossy()))
                        .collect::<Vec<_>>()
                });
                match paths {
                    Some(paths) => self.answer(ctx, paths),
                    None => {
                        self.toasts.error(tr("The folder does not answer"));
                    }
                }
            }
            What::Save => self.accept_name(ctx),
        }
    }

    fn accept_name(&mut self, ctx: &egui::Context) {
        let (Some(folder), Some(chooser)) = (self.chooser_folder(), &self.chooser) else {
            return;
        };
        let name = chooser.name.trim();
        let path = match name
            .strip_prefix("~/")
            .and_then(|rest| Some(dirs::home_dir()?.join(rest)))
        {
            Some(path) => path,
            None => folder.join(name),
        };
        // A folder is where to go, and not a name.
        if reach::exists(&path) && !reach::is_no_folder(&path) {
            if let Some(chooser) = &mut self.chooser {
                chooser.name = chooser.request.name.clone();
            }
            self.navigate(Location::Dir(path));
            return;
        }
        let parent = path.parent().filter(|_| path.file_name().is_some());
        if !parent.is_some_and(|p| reach::exists(p) && !reach::is_no_folder(p)) {
            self.toasts.error(tr("There is no folder with that name"));
        } else if reach::exists(&path) {
            if let Some(chooser) = &mut self.chooser {
                chooser.replace = Some(path);
            }
        } else {
            self.answer(ctx, vec![path]);
        }
    }

    /// A file that is opened in the list. True when it was for who asked.
    pub(crate) fn choose_file(&mut self, path: &Path) -> bool {
        let Some(chooser) = &mut self.chooser else { return false };
        if chooser.request.what == What::Save
            && let Some(name) = path.file_name()
        {
            chooser.name = name.to_string_lossy().into_owned();
        }
        let ctx = self.ctx.clone();
        if chooser.request.what == What::Open && !chooser.request.folders {
            if !matches!(self.tab().location, Location::Archive(..) | Location::Server(..)) {
                self.answer(&ctx, vec![path.to_path_buf()]);
            } else {
                self.toasts.info(tr("Take it out to a folder first"));
            }
        } else {
            self.accept_choice(&ctx);
        }
        true
    }

    fn answer(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let Some(chooser) = &self.chooser else { return };
        if let (Some(folder), Some(dir), false) = (self.chooser_folder(), &self.config_dir, paths.is_empty())
            && let Err(e) = std::fs::write(dir.join(LAST), folder.to_string_lossy().as_bytes())
        {
            log::warn!("the folder is not remembered: {e}");
        }
        let answer = Answer {
            uris: paths.iter().map(|p| uri_of(p)).collect(),
            filter: (!chooser.request.filters.is_empty()).then_some(chooser.filter),
            choices: chooser.choices.clone(),
        };
        if let Ok(mut slot) = chooser.answer.lock() {
            *slot = Some(answer);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// The bar below the files.
    pub(crate) fn ui_chooser(&mut self, ui: &mut egui::Ui) {
        let ready = self.can_accept();
        let Some(mut chooser) = self.chooser.take() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        let (mut accepts, mut leaves, mut looks) = (false, false, false);
        let accept = chooser.accept_label().to_owned();
        let frame = egui::Frame::new()
            .fill(t.surface)
            .inner_margin(egui::Margin::symmetric(12, 10));
        egui::Panel::bottom(egui::Id::unique("ferret-chooser"))
            .resizable(false)
            .frame(frame)
            .show(ui, |ui| {
                if chooser.request.what == What::Save {
                    ui.horizontal(|ui| {
                        let label = ui.label(tr("Name"));
                        let field = crate::fonts::field(&mut chooser.name).desired_width(f32::INFINITY);
                        let field = field.show(ui);
                        let response = field.response.response.labelled_by(label.id);
                        if std::mem::take(&mut chooser.opens) {
                            // The name without its ending: it is what changes.
                            let stem = Path::new(&chooser.name).file_stem();
                            let stem = stem.map_or(0, |s| s.to_string_lossy().chars().count());
                            let mut state = field.state;
                            let all = egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(stem),
                            );
                            state.cursor.set_char_range(Some(all));
                            state.store(ui.ctx(), response.id);
                            response.request_focus();
                        }
                        accepts |= response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    });
                    ui.add_space(8.0);
                }
                if !chooser.request.choices.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for choice in &chooser.request.choices {
                            let Some(value) = chooser.choices.get_mut(&choice.id) else {
                                continue;
                            };
                            if choice.options.is_empty() {
                                let mut on = value == "true";
                                if ui.checkbox(&mut on, &choice.label).changed() {
                                    *value = on.to_string();
                                }
                                continue;
                            }
                            ui.label(&choice.label);
                            let mut at = choice.options.iter().position(|(id, _)| id == value).unwrap_or(0);
                            let names = choice.options.iter().map(|(_, name)| name.clone());
                            let names: Vec<(usize, String)> = names.enumerate().collect();
                            Select::new(&choice.label, &mut at, &names).show(ui);
                            if let Some((id, _)) = choice.options.get(at) {
                                value.clone_from(id);
                            }
                        }
                    });
                    ui.add_space(8.0);
                }
                ui.horizontal(|ui| {
                    if chooser.request.filters.len() > 1 {
                        let names = chooser.request.filters.iter().map(|f| f.name.clone());
                        let names: Vec<(usize, String)> = names.enumerate().collect();
                        looks = Select::new(tr("Kind of files"), &mut chooser.filter, &names)
                            .width(240.0)
                            .show(ui);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        accepts |= Button::new(&accept).enabled(ready).show(ui).clicked();
                        leaves = Button::new(tr("Cancel"))
                            .variant(ButtonVariant::Secondary)
                            .show(ui)
                            .clicked();
                    });
                });
            });
        if looks {
            chooser.look();
        }
        let replace = chooser.replace.clone();
        self.chooser = Some(chooser);
        if leaves {
            self.answer(&ctx, Vec::new());
        } else if accepts {
            self.accept_choice(&ctx);
        }
        if let Some(path) = replace {
            self.ask_replace(&ctx, path);
        }
    }

    fn ask_replace(&mut self, ctx: &egui::Context, path: PathBuf) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let message = trf!(
            "There is already a file \"{name}\" there. What it has now is lost.",
            name = name
        );
        let action = ConfirmDialog::new(tr("Replace it?"), &message)
            .confirm(tr("Replace"))
            .cancel(tr("Cancel"))
            .danger(true)
            .show(ctx);
        if action.is_some()
            && let Some(chooser) = &mut self.chooser
        {
            chooser.replace = None;
        }
        if action == Some(PromptAction::Submit) {
            self.answer(ctx, vec![path]);
        }
    }
}

/// Whether an entry is shown in this tab.
pub(crate) fn shows(tab: &Tab, entry: &ferret_core::entry::Entry) -> bool {
    tab.only.as_ref().is_none_or(|only| only.takes(entry))
}
