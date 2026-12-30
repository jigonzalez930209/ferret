//! Letters typed on the file list: jump to a name, start a filter, two-key shortcuts
//! (`g h`) or the movements of Vim, as the user prefers.
use crisol::egui;
use ferret_core::i18n::tr;
use ferret_core::settings::{Typing, ViewMode};

use crate::app::App;
use crate::commands::Command;
use crate::tab::Location;

/// Letters further apart than this start again.
const PAUSE: f64 = 1.0;

/// The two-key shortcuts: keys, name, command. Upper case needs Shift.
pub fn chords() -> Vec<(&'static str, &'static str, Command)> {
    let go = |dir: Option<std::path::PathBuf>| dir.map(|d| Command::Go(Location::Dir(d)));
    let mut all = vec![
        ("gh", tr("Go to Home"), Command::Home),
        ("gp", tr("Go to My PC"), Command::Go(Location::MyPc)),
        ("gr", tr("Go to Recent"), Command::Go(Location::Recent)),
        ("gs", tr("Go to Starred"), Command::Go(Location::Starred)),
        ("gu", tr("Go to the parent folder"), Command::Up),
        ("vl", tr("View as list"), Command::SetView(ViewMode::List)),
        ("vg", tr("View as grid"), Command::SetView(ViewMode::Grid)),
        ("vp", tr("View as photos"), Command::SetView(ViewMode::Photos)),
        ("vc", tr("View as columns"), Command::SetView(ViewMode::Columns)),
        ("nf", tr("New folder"), Command::NewFolder),
        ("nt", tr("New tab"), Command::NewTab),
    ];
    for (keys, name, dir) in [
        ("gd", tr("Go to Downloads"), dirs::download_dir()),
        ("go", tr("Go to Documents"), dirs::document_dir()),
    ] {
        all.extend(go(dir).map(|c| (keys, name, c)));
    }
    // Where it is not a folder, its list.
    let trash = go(ferret_core::trash::folder());
    let trash = trash.unwrap_or(Command::Cleanup(crate::cleanup_ui::CleanupTab::Trash));
    all.push(("gt", tr("Go to the trash"), trash));
    all
}

/// Added to [`chords`] with the Vim keys.
fn vim_chords() -> Vec<(&'static str, &'static str, Command)> {
    vec![
        ("yy", tr("Copy"), Command::Copy),
        ("dd", tr("Cut"), Command::Cut),
        ("pp", tr("Paste"), Command::Paste),
    ]
}

/// What the shortcut sheet lists: keys and name.
pub fn sheet(vim: bool) -> Vec<(String, &'static str)> {
    let mut all: Vec<(String, &'static str)> = Vec::new();
    if vim {
        for (keys, name) in [
            ("h / l", tr("Parent folder / open")),
            ("j / k", tr("Down / up")),
            ("gg / G", tr("First / last")),
            ("/", tr("Search")),
            ("u", tr("Undo")),
        ] {
            all.push((keys.to_owned(), name));
        }
    }
    let spaced = |keys: &str| keys.chars().map(String::from).collect::<Vec<_>>().join(" ");
    all.extend(chords().iter().map(|(k, name, _)| (spaced(k), *name)));
    if vim {
        all.extend(vim_chords().iter().map(|(k, name, _)| (spaced(k), *name)));
    }
    all
}

impl App {
    /// Handles the text typed this frame; true when it was used.
    pub(crate) fn typing(&mut self, ctx: &egui::Context) -> bool {
        let (text, now) = ctx.input(|i| {
            let text: String = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(t) => Some(t.as_str()),
                    _ => None,
                })
                .collect();
            (text, i.time)
        });
        if now - self.typed.1 > PAUSE {
            self.typed.0.clear();
        }
        if text.is_empty() {
            return false;
        }
        if text == "?" {
            self.handle(ctx, Command::CheatSheet);
            return true;
        }
        let used = match self.settings.typing {
            Typing::Select => self.type_select(&text),
            Typing::Filter => self.type_filter(&text),
            Typing::Shortcuts => self.type_chord(ctx, &text, false),
            Typing::Vim => self.type_chord(ctx, &text, true),
        };
        if used {
            self.typed.1 = now;
            // The same press must not run a shortcut too (a digit sets a label).
            ctx.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, egui::Event::Key { pressed: true, .. }))
            });
        }
        used
    }

    /// Selects the next item whose name starts with what was typed.
    fn type_select(&mut self, text: &str) -> bool {
        let starting = self.typed.0.is_empty();
        // Digits and Space are shortcuts until a name is being typed.
        if starting && !text.chars().all(char::is_alphabetic) {
            return false;
        }
        let mut prefix = self.typed.0.clone();
        prefix.push_str(&text.to_lowercase());
        let tab = self.tab();
        let count = tab.visible.len();
        let find = |prefix: &str, from: usize| {
            (0..count).map(|i| (from + i) % count).find(|&row| {
                tab.visible_entry(row)
                    .is_some_and(|e| e.name.to_lowercase().starts_with(prefix))
            })
        };
        let cursor = tab.cursor.unwrap_or(0);
        let mut row = find(&prefix, if starting { cursor + 1 } else { cursor });
        if row.is_none() {
            // The same letter again: the next name with it.
            let mut chars = prefix.chars();
            if let Some(first) = chars.next()
                && chars.all(|c| c == first)
            {
                row = find(&first.to_string(), cursor + 1);
            }
        }
        if row.is_none() && !text.chars().all(char::is_alphabetic) {
            return false;
        }
        self.typed.0 = prefix;
        if let Some(row) = row {
            let tab = self.tab_mut();
            tab.click(row, false, false);
            tab.scroll_to_cursor = true;
        }
        true
    }

    fn type_filter(&mut self, text: &str) -> bool {
        if !text.chars().all(char::is_alphabetic) || self.current_dir().is_none() {
            return false;
        }
        let tab = self.tab_mut();
        tab.filter.push_str(text);
        tab.refilter();
        self.focus_filter = true;
        true
    }

    fn type_chord(&mut self, ctx: &egui::Context, text: &str, vim: bool) -> bool {
        if !text.chars().all(char::is_alphabetic) && !(vim && text == "/") {
            return false;
        }
        if vim && self.typed.0.is_empty() {
            let command = match text {
                "h" => Some(Command::Up),
                "l" => Some(Command::OpenSelection),
                "/" => Some(Command::Find),
                "u" => Some(Command::Undo),
                _ => None,
            };
            if let Some(command) = command {
                self.handle(ctx, command);
                return true;
            }
            let step = match text {
                "j" => Some(1),
                "k" => Some(-1),
                "G" => Some(isize::MAX / 2),
                _ => None,
            };
            if let Some(step) = step {
                self.tab_mut().move_cursor(step, false);
                return true;
            }
        }
        let mut keys = self.typed.0.clone();
        keys.push_str(text);
        if vim && keys == "gg" {
            self.typed.0.clear();
            self.tab_mut().move_cursor(-isize::MAX / 2, false);
            return true;
        }
        let mut all = chords();
        if vim {
            all.extend(vim_chords());
        }
        if let Some((.., command)) = all.iter().find(|(k, ..)| *k == keys) {
            self.typed.0.clear();
            self.handle(ctx, command.clone());
        } else if all.iter().any(|(k, ..)| k.starts_with(text)) {
            // Also after a mistake: the last key can start another shortcut.
            self.typed.0 = text.to_owned();
        } else {
            self.typed.0.clear();
        }
        true
    }
}
