//! The tree of folders in the sidebar. It opens by itself to where the tab is, and each folder
//! is read away from the window when it is opened.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crisol::egui::{self, Key, Sense, Vec2};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::watch::Change;
use ferret_core::worker::{self, Job};

use crate::app::App;
use crate::commands::Command;
use crate::dnd::{DropAction, PRIORITY_ITEM};
use crate::menu::Menu;
use crate::tab::Location;

/// More folders than these in one are not shown: the list is there for that.
const MOST: usize = 2000;
/// How far to the right each level goes.
const STEP: f32 = 14.0;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Child {
    path: PathBuf,
    /// Whether it has folders to show.
    more: bool,
}

#[derive(Default)]
pub struct Tree {
    open: BTreeSet<PathBuf>,
    children: HashMap<PathBuf, Vec<Child>>,
    jobs: HashMap<PathBuf, Job<Vec<Child>>>,
    /// To be read again.
    stale: BTreeSet<PathBuf>,
    /// Where the tab was when the tree was last opened to it.
    followed: Option<PathBuf>,
    /// To be brought in sight when it is there.
    show: Option<PathBuf>,
    hidden: bool,
}

/// One line of the tree, as it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    path: PathBuf,
    name: String,
    icon: &'static str,
    depth: usize,
    more: bool,
}

fn has_folders(dir: &Path, hidden: bool) -> bool {
    let Ok(read) = std::fs::read_dir(dir) else {
        return false;
    };
    // One with thousands of files and no folder is not worth reading whole.
    read.flatten().take(500).any(|e| {
        let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
        is_dir
            && (hidden
                || !e.file_name().as_encoded_bytes().starts_with(b".") && !ferret_core::hidden::by_user(&e.path()))
    })
}

fn read(dir: &Path, hidden: bool) -> Vec<Child> {
    let mut found: Vec<Child> = ferret_core::entry::list_dir(dir, hidden)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.is_dir())
        .map(|e| Child {
            path: e.path,
            more: true,
        })
        .collect();
    found.sort_by_cached_key(|c| ferret_core::fold::fold(&ferret_core::places::folder_name(&c.path)));
    found.truncate(MOST);
    for child in &mut found {
        child.more = has_folders(&child.path, hidden);
    }
    found
}

impl Tree {
    /// The folders that are open, whose changes matter.
    pub(crate) fn watched(&self) -> impl Iterator<Item = &PathBuf> {
        self.children.keys().filter(|dir| self.open.contains(*dir))
    }

    /// Something has changed there: it is read again, and shown as it was meanwhile.
    pub(crate) fn changed(&mut self, change: &Change) {
        if self.open.contains(&change.folder) {
            self.stale.insert(change.folder.clone());
        } else {
            self.children.remove(&change.folder);
        }
    }

    pub fn toggle(&mut self, dir: &Path) {
        if !self.open.remove(dir) {
            self.open.insert(dir.to_path_buf());
        }
    }

    pub fn is_open(&self, dir: &Path) -> bool {
        self.open.contains(dir)
    }

    /// Opens what is above `dir`, from the root it is in.
    fn go_to(&mut self, dir: &Path, roots: &[Row]) {
        self.followed = Some(dir.to_path_buf());
        let inside = roots.iter().filter(|r| dir.starts_with(&r.path));
        let Some(root) = inside.max_by_key(|r| r.path.components().count()) else {
            return;
        };
        self.show = Some(dir.to_path_buf());
        let above = dir.ancestors().skip(1).take_while(|a| a.starts_with(&root.path));
        self.open.extend(above.map(Path::to_path_buf));
    }
}

impl App {
    fn tree_roots(&self) -> Vec<Row> {
        let row = |path: PathBuf, name: String, icon| Row {
            path,
            name,
            icon,
            depth: 0,
            more: true,
        };
        let home = dirs::home_dir().map(|h| row(h, tr("Home").to_owned(), "house"));
        let drives = self.volumes.iter().filter(|v| !v.unmounted);
        let drives = drives.map(|v| row(v.mount.clone(), v.label.clone(), "hard-drive"));
        let mut roots: Vec<Row> = home.into_iter().chain(drives).collect();
        let mut seen = BTreeSet::new();
        roots.retain(|r| seen.insert(r.path.clone()));
        roots
    }

    /// The lines in sight. Asks for what has not been read.
    fn tree_rows(&mut self, roots: Vec<Row>) -> Vec<Row> {
        let hidden = self.settings.show_hidden;
        if self.tree.hidden != hidden {
            self.tree.hidden = hidden;
            self.tree.children.clear();
            self.tree.jobs.clear();
        }
        let tree = &mut self.tree;
        let done: BTreeMap<PathBuf, Vec<Child>> = tree
            .jobs
            .iter()
            .filter_map(|(dir, job)| Some((dir.clone(), job.drain().pop()?)))
            .collect();
        for (dir, children) in done {
            tree.jobs.remove(&dir);
            tree.children.insert(dir, children);
        }
        let mut rows = Vec::new();
        let mut waiting: Vec<Row> = roots.into_iter().rev().collect();
        while let Some(row) = waiting.pop() {
            let dir = row.path.clone();
            let depth = row.depth + 1;
            rows.push(row);
            // A drive inside a link to itself would go on forever.
            if !tree.open.contains(&dir) || depth > 60 {
                continue;
            }
            let read_it = tree.stale.contains(&dir) || !tree.children.contains_key(&dir);
            if read_it && !tree.jobs.contains_key(&dir) {
                tree.stale.remove(&dir);
                let at = dir.clone();
                let job = worker::spawn("tree", self.waker.clone(), move |out, _| {
                    out.send(read(&at, hidden));
                });
                tree.jobs.insert(dir.clone(), job);
            }
            let children = tree.children.get(&dir).into_iter().flatten().rev();
            waiting.extend(children.map(|child| Row {
                name: ferret_core::places::folder_name(&child.path),
                path: child.path.clone(),
                icon: "folder",
                depth,
                more: child.more,
            }));
        }
        rows
    }

    pub(crate) fn section_tree(
        &mut self,
        ui: &mut egui::Ui,
        current: Option<&PathBuf>,
        radius: egui::CornerRadius,
        commands: &mut Vec<Command>,
    ) {
        if !self.settings.sidebar_sections.tree {
            return;
        }
        let (_, open) = self.section_title(ui, "tree", tr("FOLDERS"), commands);
        if !open {
            return;
        }
        let roots = self.tree_roots();
        if let Some(dir) = current
            && self.tree.followed.as_ref() != Some(dir)
        {
            self.tree.go_to(dir, &roots);
        }
        for row in self.tree_rows(roots) {
            self.tree_row(ui, &row, current == Some(&row.path), radius, commands);
        }
    }

    fn tree_row(
        &mut self,
        ui: &mut egui::Ui,
        row: &Row,
        here: bool,
        radius: egui::CornerRadius,
        commands: &mut Vec<Command>,
    ) {
        let t = theme::current(ui.ctx());
        let height = crate::chrome::row_height(ui.ctx());
        let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width(), height));
        let id = id_of(&row.path);
        let resp = ui.interact(rect, id, Sense::click());
        let open = self.tree.is_open(&row.path);
        let left = rect.left() + 6.0 + row.depth as f32 * STEP;
        let arrow = egui::Rect::from_min_size(egui::pos2(left, rect.top()), Vec2::new(18.0, height));
        if here && self.tree.show.as_ref() == Some(&row.path) {
            self.tree.show = None;
            if !ui.is_rect_visible(rect) {
                resp.scroll_to_me(Some(egui::Align::Center));
            }
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, here, &row.name));
        if row.more {
            ui.ctx().accesskit_node_builder(id, |node| node.set_expanded(open));
        }
        self.dnd.register_rect(
            ui,
            rect,
            DropAction::MoveInto(row.path.clone()),
            PRIORITY_ITEM,
            radius,
            &row.name,
        );
        if ui.is_rect_visible(rect) {
            if here {
                ui.painter().rect_filled(rect, radius, t.selection);
            } else if resp.hovered() {
                ui.painter().rect_filled(rect, radius, t.hover);
            }
            let color = if here { t.text } else { t.text_muted };
            if row.more {
                let icon = if open { "chevron-down" } else { "chevron-right" };
                self.icons.paint(ui, icon, arrow.center(), 13.0, color);
            }
            let y = rect.center().y;
            let icon = if open && row.icon == "folder" {
                "folder-open"
            } else {
                row.icon
            };
            self.icons.paint(ui, icon, egui::pos2(left + 26.0, y), 15.0, color);
            if resp.has_focus() {
                crate::states::paint_focus_ring(ui, rect, radius);
            }
            let font = crate::fonts::proportional(ui.ctx(), 13.0);
            let room = (rect.right() - left - 46.0).max(20.0);
            let name = crate::fonts::one_line(ui, &row.name, font, t.text, room);
            let at = egui::pos2(left + 40.0, y - name.size().y / 2.0);
            ui.painter().galley(at, name, t.text);
        }
        self.sidebar_hot |= resp.hovered();
        let on_arrow = resp.interact_pointer_pos().is_some_and(|p| arrow.contains(p));
        if resp.clicked() && on_arrow && row.more {
            self.tree.toggle(&row.path);
        } else if resp.clicked() {
            commands.push(Command::Go(Location::Dir(row.path.clone())));
        } else if resp.middle_clicked() {
            commands.push(Command::OpenInNewTab(row.path.clone()));
        }
        if resp.double_clicked() && !on_arrow && row.more && !open {
            self.tree.toggle(&row.path);
        }
        if resp.has_focus() {
            let filter = egui::EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
            // Taken from here, or the one that gets the focus would act on it too.
            let (right, left) = ui.input_mut(|i| {
                let mut press = |key| i.consume_key(egui::Modifiers::NONE, key);
                (press(Key::ArrowRight), press(Key::ArrowLeft))
            });
            if right && row.more && !open || left && open {
                self.tree.toggle(&row.path);
            } else if right && open {
                let first = self.tree.children.get(&row.path).and_then(|c| c.first());
                if let Some(child) = first {
                    ui.memory_mut(|m| m.request_focus(id_of(&child.path)));
                }
            } else if left
                && row.depth > 0
                && let Some(parent) = row.path.parent()
            {
                ui.memory_mut(|m| m.request_focus(id_of(parent)));
            }
        }
        let path = &row.path;
        let mut menu = Menu::new()
            .item("folder-open", tr("Open"), "", Command::Go(Location::Dir(path.clone())))
            .item(
                "square-plus",
                tr("Open in New Tab"),
                "",
                Command::OpenInNewTab(path.clone()),
            )
            .item(
                "terminal",
                tr("Open in Terminal"),
                "",
                Command::OpenInTerminal(Some(path.clone())),
            )
            .separator();
        let pinned = self.settings.pinned_places.contains(path);
        let (icon, name) = if pinned {
            ("pin-off", tr("Unpin from Sidebar"))
        } else {
            ("pin", tr("Pin to Sidebar"))
        };
        menu = menu.item(icon, name, "", Command::TogglePinnedPlace(path.clone()));
        let icons = &mut self.icons;
        resp.context_menu(|ui| commands.extend(menu.show(ui, icons)));
    }
}

fn id_of(path: &Path) -> egui::Id {
    egui::Id::unique(("ferret-tree", path))
}
