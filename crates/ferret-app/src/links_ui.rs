//! New files from a template, links, and what a drag with the right button asks.
use std::path::{Path, PathBuf};

use crisol::egui;
use ferret_core::i18n::tr;
use ferret_core::links::{self, Kind};
use ferret_core::undo::Step;
use ferret_core::{templates, trf};

use crate::app::{App, OpDone, Prompt, PromptKind};
use crate::commands::Command;
use crate::menu::Menu;

/// Files let go with the right button, until it is said what to do with them.
pub(crate) struct Dropped {
    paths: Vec<PathBuf>,
    dest: PathBuf,
    at: egui::Pos2,
    /// The picture in which it came: the button that ends the drag must not close the menu.
    frame: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropAs {
    Copy,
    Move,
    Link,
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn failed(error: impl std::fmt::Display) -> OpDone {
    OpDone {
        result: Err(error.to_string()),
        select: None,
        rename: false,
        undo: None,
    }
}

/// The templates in a menu; the others are in their folder.
const IN_MENU: usize = 8;

impl App {
    /// A row for each template, and one for the folder that has them.
    pub(crate) fn template_items(&self, mut menu: Menu) -> Menu {
        if self.current_dir().is_none() {
            return menu;
        }
        let all = templates::known();
        for template in all.iter().take(IN_MENU) {
            let stem = template.file_stem().map(|s| s.to_string_lossy().into_owned());
            menu = menu.item(
                "file-plus",
                trf!("New: {name}…", name = stem.unwrap_or_default()),
                "",
                Command::NewFromTemplate(template.clone()),
            );
        }
        if all.is_empty() {
            return menu;
        }
        menu.item("folder-open", tr("Folder of Templates"), "", Command::OpenTemplates)
    }

    pub(crate) fn new_from_template(&mut self, template: PathBuf) {
        if self.current_dir().is_some() {
            self.prompt = Some(Prompt {
                kind: PromptKind::NewFromTemplate,
                text: name(&template),
                error: None,
            });
            self.template = Some(template);
        }
    }

    pub(crate) fn make_from_template(&mut self, dir: PathBuf, text: String) {
        let Some(template) = self.template.take() else { return };
        self.run_op(move || match templates::make(&template, &dir, &text) {
            Ok(path) => OpDone {
                result: Ok(String::new()),
                undo: Some(Step::Create {
                    paths: vec![path.clone()],
                }),
                select: Some(path),
                rename: false,
            },
            Err(e) => failed(e),
        });
    }

    pub(crate) fn use_as_template(&mut self) {
        let paths = self.tab().selected_paths();
        if paths.is_empty() {
            return;
        }
        self.run_op(move || {
            for path in &paths {
                if let Err(e) = templates::add(path) {
                    return failed(e);
                }
            }
            OpDone {
                result: Ok(tr("It is now in the New menu of every folder.").into()),
                select: None,
                rename: false,
                undo: None,
            }
        });
    }

    pub(crate) fn open_templates(&mut self) {
        let Some(folder) = templates::folder() else { return };
        let made = folder.clone();
        // It is made the first time somebody wants to see it.
        let there = ferret_core::worker::soon(move || std::fs::create_dir_all(&made));
        match there {
            Some(Err(e)) => {
                self.toasts.error(e.to_string());
            }
            _ => self.navigate(crate::tab::Location::Dir(folder)),
        }
    }

    pub(crate) fn make_links(&mut self, targets: Vec<PathBuf>, dir: PathBuf, kind: Kind) {
        if targets.is_empty() {
            return;
        }
        self.run_op(move || {
            let mut made = Vec::new();
            let mut error = None;
            for target in &targets {
                match links::make(target, &dir, kind) {
                    Ok(link) => made.push(link),
                    Err(e) => {
                        error = Some(e.to_string());
                        break;
                    }
                }
            }
            OpDone {
                select: made.last().cloned(),
                rename: false,
                undo: (!made.is_empty()).then_some(Step::Create { paths: made }),
                result: error.map_or_else(|| Ok(String::new()), Err),
            }
        });
    }

    /// The links to what was copied, in this folder.
    pub(crate) fn paste_link(&mut self) {
        self.look_at_clipboard();
        if let (Some(clip), Some(dir)) = (&self.clipboard, self.current_dir()) {
            self.make_links(clip.paths.clone(), dir, Kind::Symbolic);
        }
    }

    pub(crate) fn link_selection(&mut self, kind: Kind) {
        if let Some(dir) = self.current_dir() {
            self.make_links(self.tab().selected_paths(), dir, kind);
        }
    }

    /// Goes to what a link points to.
    pub(crate) fn follow_link(&mut self, link: PathBuf) {
        let asked = link.clone();
        let found = ferret_core::worker::soon(move || {
            let target = links::target(&asked)?;
            let there = std::fs::symlink_metadata(&target).is_ok();
            Some((target, there))
        });
        match found.flatten() {
            Some((target, true)) if ferret_core::reach::is_dir(&target) => {
                self.navigate(crate::tab::Location::Dir(target));
            }
            Some((target, true)) => self.go_to_item(target),
            Some((target, false)) => self.say_broken(&link, &target),
            None => {
                let text = trf!("It is not known where {name} goes", name = name(&link));
                self.toasts.error(text);
            }
        }
    }

    fn say_broken(&mut self, link: &Path, target: &Path) {
        self.toasts.error(trf!(
            "{name} goes to something that is not there: {target}",
            name = name(link),
            target = target.display()
        ));
    }

    /// Says so when what is opened is a link that goes nowhere.
    pub(crate) fn is_broken(&mut self, path: &Path) -> bool {
        let broken =
            |e: &ferret_core::entry::Entry| e.path == path && e.kind == ferret_core::entry::EntryKind::BrokenLink;
        if !self.tab().entries.iter().any(broken) {
            return false;
        }
        match std::fs::read_link(path) {
            Ok(target) => self.say_broken(path, &target),
            Err(e) => {
                self.toasts.error(e.to_string());
            }
        }
        true
    }

    pub(crate) fn ask_drop(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, dest: PathBuf) {
        let at = ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default();
        self.dropped = Some(Dropped {
            paths,
            dest,
            at,
            frame: ctx.cumulative_frame_nr(),
        });
    }

    pub(crate) fn ui_dropped(&mut self, ctx: &egui::Context) -> Option<Command> {
        let dropped = self.dropped.as_ref()?;
        // A place that is not of this computer cannot have the link.
        let links = ferret_core::net_client::split(&dropped.dest).is_none()
            && !dropped
                .paths
                .iter()
                .any(|p| ferret_core::net_client::split(p).is_some());
        let menu = Menu::new()
            .item("copy", tr("Copy Here"), "", Command::DropAs(DropAs::Copy))
            .item("folder-input", tr("Move Here"), "", Command::DropAs(DropAs::Move))
            .item("link", tr("Link Here"), "", Command::DropAs(DropAs::Link))
            .enabled(links)
            .separator()
            .item("x", tr("Cancel"), "Esc", Command::ForgetDrop);
        let new = ctx.cumulative_frame_nr() <= dropped.frame + 1;
        let mut open = true;
        let mut command = None;
        let icons = &mut self.icons;
        egui::Popup::new(
            egui::Id::unique("ferret-dropped"),
            ctx.clone(),
            egui::PopupAnchor::Position(dropped.at),
            egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("ferret-dropped-layer")),
        )
        .kind(egui::PopupKind::Menu)
        .open_bool(&mut open)
        .show(|ui| command = menu.show(ui, icons));
        if !open && !new && command.is_none() {
            self.dropped = None;
        }
        command
    }

    pub(crate) fn drop_as(&mut self, what: DropAs) {
        let Some(Dropped { paths, dest, .. }) = self.dropped.take() else {
            return;
        };
        if what == DropAs::Link {
            return self.make_links(paths, dest, Kind::Symbolic);
        }
        self.execute_drop(crate::dnd::CompletedDrop {
            action: crate::dnd::DropAction::MoveInto(dest),
            paths,
            copy: what == DropAs::Copy,
        });
    }
}
