//! "Other Programs" in the right-click menu: what 7-Zip, editors or cloud drives add to the
//! menu of Windows. It is asked when the menu opens, and it comes a moment later.
use std::path::PathBuf;

use crisol::egui;
use ferret_core::entry::Entry as File;
use ferret_core::i18n::tr;
use ferret_core::shell_menu::{Item, Question, Session};

use crate::app::App;
use crate::commands::Command;
use crate::menu::{Entry, Menu};

const ICON: &str = "app-window";

pub(crate) struct Asked {
    paths: Vec<PathBuf>,
    background: bool,
    /// None when it could not be asked.
    session: Option<Session>,
}

impl App {
    /// Asks for the files of the open menu, once.
    pub(crate) fn ask_other_programs(&mut self, ctx: &egui::Context, entry: &File) {
        let mut paths = self.tab().selected_paths();
        if !paths.contains(&entry.path) {
            paths = vec![entry.path.clone()];
        }
        // Windows makes one menu for files of one folder.
        paths.retain(|p| p.parent() == entry.path.parent());
        self.ask_windows(ctx, paths, false);
    }

    /// The same for the menu of the empty space of the folder in sight.
    pub(crate) fn ask_other_programs_here(&mut self, ctx: &egui::Context) {
        if let Some(folder) = self.tab().location.dir().map(PathBuf::from) {
            self.ask_windows(ctx, vec![folder], true);
        }
    }

    fn ask_windows(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, background: bool) {
        let Some(program) = &self.other_programs_program else {
            return;
        };
        let place = &self.tab().location;
        if !self.settings.other_programs_menu || place.server().is_some() || place.archive().is_some() {
            return;
        }
        let asked = self.other_programs.as_ref();
        if asked.is_some_and(|a| a.paths == paths && a.background == background) {
            return;
        }
        let waker = ctx.clone();
        let question = Question { paths, background };
        let session = Session::open(program, &question, move || waker.request_repaint())
            .inspect_err(|e| log::warn!("menu of Windows: {e}"))
            .ok();
        self.other_programs = Some(Asked {
            paths: question.paths,
            background,
            session,
        });
    }

    /// `menu` with them at the end, in sight under one entry and found by typing.
    pub(crate) fn with_other_programs(&mut self, mut menu: Menu) -> Menu {
        let Some(session) = self.other_programs.as_mut().and_then(|a| a.session.as_mut()) else {
            return menu;
        };
        let title = tr("Other Programs");
        let Some(items) = session.entries() else {
            return menu
                .separator()
                .item(ICON, tr("Looking for other programs…"), "", Command::MenuMore)
                .enabled(false);
        };
        if items.is_empty() {
            return menu;
        }
        found(items, "", &mut menu.hidden);
        menu = menu.separator();
        menu.entries.push(Entry::Group {
            icon: ICON,
            label: title.to_owned(),
            entries: entries(items),
        });
        menu
    }

    pub(crate) fn run_other_program(&mut self, id: u32) {
        let Some(session) = self.other_programs.take().and_then(|a| a.session) else {
            return;
        };
        if let Err(e) = session.run(id) {
            self.toasts.warning(e.to_string());
        }
    }

    /// Once no menu is open, the process that held it goes.
    pub(crate) fn forget_other_programs(&mut self, ctx: &egui::Context) {
        if self.other_programs.is_some() && !egui::Popup::is_any_open(ctx) {
            self.other_programs = None;
        }
    }
}

fn entry(item: &Item, label: String) -> Entry {
    Entry::Item {
        icon: ICON,
        label,
        key: "",
        enabled: item.enabled,
        danger: false,
        checked: None,
        command: Command::ShellItem(item.id),
    }
}

/// As Windows has them, with its menus at the side.
fn entries(items: &[Item]) -> Vec<Entry> {
    items
        .iter()
        .map(|item| {
            if item.line {
                Entry::Separator
            } else if item.children.is_empty() {
                entry(item, item.label.clone())
            } else {
                Entry::Group {
                    icon: ICON,
                    label: item.label.clone(),
                    entries: entries(&item.children),
                }
            }
        })
        .collect()
}

/// One after another with the menus they are in, for the search of the menu.
fn found(items: &[Item], under: &str, out: &mut Vec<Entry>) {
    for item in items.iter().filter(|i| !i.line) {
        let label = if under.is_empty() {
            item.label.clone()
        } else {
            format!("{under}: {}", item.label)
        };
        if item.children.is_empty() {
            out.push(entry(item, label));
        } else {
            found(&item.children, &label, out);
        }
    }
}
