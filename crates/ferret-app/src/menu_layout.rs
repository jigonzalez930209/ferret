//! What the menu of the files has, chosen by whoever uses it: the order, what goes under
//! "More…" and what is hidden. What is hidden is still found by typing its name.
use std::path::PathBuf;

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::entry::{Entry as File, EntryKind};
use ferret_core::i18n::tr;
use ferret_core::settings::MenuLayout;
use ferret_core::trf;

use crate::app::{App, SettingsPage};
use crate::button::Button;
use crate::menu::{Entry, Menu, command_id};

/// A line, in a saved order.
const LINE: &str = "-";

fn id_of(entry: &Entry) -> String {
    match entry {
        Entry::Item { command, .. } => command_id(command),
        // Entries are put together when the menu is painted, after it is arranged.
        Entry::Separator | Entry::Group { .. } => LINE.to_owned(),
    }
}

/// `list` with what only `other` has, each after what it has before it there.
fn with_missing<T: Clone>(mut list: Vec<T>, other: &[T], id: impl Fn(&T) -> String) -> Vec<T> {
    let mut before: Option<String> = None;
    for item in other {
        let this = id(item);
        if this == LINE {
            continue;
        }
        if !list.iter().any(|i| id(i) == this) {
            let at = before.as_ref().and_then(|b| list.iter().rposition(|i| id(i) == *b));
            list.insert(at.map_or(0, |at| at + 1), item.clone());
        }
        before = Some(this);
    }
    list
}

/// Without lines at the ends, nor two together.
pub(crate) fn tidy(entries: Vec<Entry>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::with_capacity(entries.len());
    for entry in entries {
        if entry != Entry::Separator || out.last().is_some_and(|l| *l != Entry::Separator) {
            out.push(entry);
        }
    }
    if out.last() == Some(&Entry::Separator) {
        out.pop();
    }
    out
}

/// The entries in the order of `layout`. New ones go where they would be without it.
fn ordered(entries: Vec<Entry>, layout: &MenuLayout) -> Vec<Entry> {
    if layout.order.is_empty() {
        return entries;
    }
    let mut out = Vec::new();
    for id in &layout.order {
        if id == LINE {
            out.push(Entry::Separator);
        } else {
            // Several can have one name, such as a template each.
            out.extend(entries.iter().filter(|e| id_of(e) == *id).cloned());
        }
    }
    with_missing(out, &entries, id_of)
}

impl Menu {
    /// As its user wants it. What is `pinned` is always in sight.
    pub fn arranged(mut self, layout: &MenuLayout, pinned: &[String]) -> Self {
        let mut rest = Vec::new();
        let mut hidden = Vec::new();
        let mut shown = Vec::new();
        for entry in ordered(std::mem::take(&mut self.entries), layout) {
            let id = id_of(&entry);
            if pinned.contains(&id) || entry == Entry::Separator {
                shown.push(entry);
            } else if layout.hidden.contains(&id) {
                hidden.push(entry);
            } else if layout.more.contains(&id) {
                rest.push(entry);
            } else {
                shown.push(entry);
            }
        }
        self.entries = tidy(shown);
        self.more = rest;
        self.hidden = hidden;
        self.own = true;
        self
    }
}

/// One row of the editor.
struct Row {
    id: String,
    icon: &'static str,
    label: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Shown,
    More,
    Hidden,
}

impl App {
    /// All that the menu can have, with its lines, in the order of now.
    fn menu_rows(&self) -> Vec<Row> {
        let sample = |name: &str, kind| File {
            name: name.into(),
            path: PathBuf::from("/").join(name),
            kind,
            is_symlink: true,
            size: 0,
            items: None,
            total: None,
            modified: None,
            hidden: false,
            cloud: None,
        };
        let menus = [
            self.item_menu_def(&sample("a.png", EntryKind::File)),
            self.item_menu_def(&sample("a.zip", EntryKind::File)),
            self.item_menu_def(&sample("a", EntryKind::Dir)),
        ];
        let all = menus
            .into_iter()
            .map(|m| m.entries)
            .reduce(|all, next| with_missing(all, &next, id_of))
            .unwrap_or_default();
        tidy(ordered(all, &self.settings.menu_layout))
            .into_iter()
            .map(|entry| {
                let id = id_of(&entry);
                match entry {
                    Entry::Item { icon, label, .. } => Row { id, icon, label },
                    Entry::Separator | Entry::Group { .. } => Row {
                        id,
                        icon: "",
                        label: String::new(),
                    },
                }
            })
            .collect()
    }

    pub(crate) fn arrange_menu(&mut self, ctx: &egui::Context) {
        self.settings.advanced_settings = true;
        self.find_setting(ctx, SettingsPage::General, tr("Right-click menu"));
    }

    pub(crate) fn menu_editor(&mut self, ui: &mut egui::Ui) -> bool {
        crate::preferences::heading(ui, tr("Right-click menu"));
        ui.label(
            RichText::new(tr("What is hidden is still found by typing its name in the menu."))
                .color(theme::current(ui.ctx()).text_muted),
        );
        // Of the folder in front: a server or an archive has another menu.
        if self.current_dir().is_none() {
            ui.label(tr("Open a folder of this computer to change it."));
            return false;
        }
        let rows = self.menu_rows();
        let places = [
            (Place::Shown, tr("In sight").to_owned()),
            (Place::More, tr("Under “More…”").to_owned()),
            (Place::Hidden, tr("Hidden").to_owned()),
        ];
        let mut moved = None;
        let mut changed = false;
        let mut seen = std::collections::HashSet::new();
        for (i, row) in rows.iter().enumerate() {
            if row.id == LINE {
                ui.separator();
                continue;
            }
            // One row for all those that have the same name.
            if !seen.insert(&row.id) {
                continue;
            }
            ui.horizontal(|ui| {
                for (icon, tip, to) in [
                    (
                        "arrow-up",
                        trf!("Move {name} earlier", name = row.label),
                        i.checked_sub(1),
                    ),
                    (
                        "arrow-down",
                        trf!("Move {name} later", name = row.label),
                        (i + 1 < rows.len()).then_some(i + 1),
                    ),
                ] {
                    if IconButton::new(icon, &tip)
                        .size(IconButtonSize::Small)
                        .enabled(to.is_some())
                        .show(ui, &mut self.icons)
                        .clicked()
                    {
                        moved = to.map(|to| (i, to));
                    }
                }
                let layout = &mut self.settings.menu_layout;
                let mut place = if layout.hidden.contains(&row.id) {
                    Place::Hidden
                } else if layout.more.contains(&row.id) {
                    Place::More
                } else {
                    Place::Shown
                };
                let name = trf!("Where {name} is", name = row.label);
                if Select::new(&name, &mut place, &places).width(150.0).show(ui) {
                    layout.hidden.remove(&row.id);
                    layout.more.remove(&row.id);
                    match place {
                        Place::Shown => false,
                        Place::More => layout.more.insert(row.id.clone()),
                        Place::Hidden => layout.hidden.insert(row.id.clone()),
                    };
                    changed = true;
                }
                let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                let muted = theme::current(ui.ctx()).text_muted;
                self.icons.paint(ui, row.icon, rect.center(), 14.0, muted);
                // A long name is cut: the window keeps its width.
                ui.add(egui::Label::new(&row.label).truncate())
                    .on_hover_text(&row.label);
            });
        }
        if let Some((from, to)) = moved {
            let mut order: Vec<String> = rows.into_iter().map(|r| r.id).collect();
            order.swap(from, to);
            self.settings.menu_layout.order = order;
            changed = true;
        }
        ui.add_space(4.0);
        let own = self.settings.menu_layout != MenuLayout::default();
        if own
            && Button::new(tr("Menu as It Came"))
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
        {
            self.settings.menu_layout = MenuLayout::default();
            changed = true;
        }
        ui.add_space(6.0);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Command;

    fn menu() -> Menu {
        Menu::new()
            .item("copy", "Copy", "", Command::Copy)
            .item("cut", "Cut", "", Command::Cut)
            .separator()
            .item("zap", "Rename", "", Command::Rename)
            .item("x", "Trash", "", Command::Trash)
    }

    fn ids(entries: &[Entry]) -> Vec<String> {
        entries.iter().map(id_of).collect()
    }

    #[test]
    fn it_is_as_its_user_wants() {
        let mut layout = MenuLayout::default();
        assert_eq!(
            ids(&menu().arranged(&layout, &[]).entries),
            ["Copy", "Cut", "-", "Rename", "Trash"]
        );
        layout.hidden.insert("Cut".into());
        layout.more.extend(["Rename".into(), "Trash".into()]);
        let m = menu().arranged(&layout, &[]);
        assert_eq!(
            (ids(&m.entries), ids(&m.more), ids(&m.hidden)),
            (
                vec!["Copy".to_owned()],
                vec!["Rename".into(), "Trash".into()],
                vec!["Cut".into()]
            )
        );
        // What is pinned is in sight whatever is said here.
        let m = menu().arranged(&layout, &["Cut".into()]);
        assert_eq!(ids(&m.entries), ["Copy", "Cut"]);
        // An order from before `Trash` was made: it goes after `Rename`, as it comes.
        let layout = MenuLayout {
            order: ["Rename", "-", "Gone", "-", "Cut", "Copy"].map(String::from).to_vec(),
            ..Default::default()
        };
        assert_eq!(
            ids(&menu().arranged(&layout, &[]).entries),
            ["Rename", "Trash", "-", "Cut", "Copy"]
        );
    }
}
