//! The terminal inside Ferret: a panel under the files, with a tab for each shell.
mod keys;
mod session;
mod view;

use std::path::PathBuf;

use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::search::RegexSearch;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::trf;

use self::session::{Session, Size};
use self::view::Asked;
use crate::app::App;

pub const HEIGHTS: std::ops::RangeInclusive<u16> = 90..=2000;

#[derive(Default)]
pub struct TerminalPanel {
    sessions: Vec<Session>,
    active: usize,
    pub open: bool,
    /// The screen takes the keys at the next picture.
    focus: bool,
    search: Option<String>,
    /// The last place found, to go on from it.
    found: Option<Point>,
}

impl TerminalPanel {
    pub fn tabs(&self) -> usize {
        self.sessions.len()
    }

    /// The text on the screen of the tab in front.
    pub fn screen_text(&self) -> String {
        self.sessions
            .get(self.active)
            .map(Session::screen_text)
            .unwrap_or_default()
    }

    /// The folder its shell is in, where the system tells.
    pub fn folder(&self) -> Option<PathBuf> {
        self.sessions.get(self.active)?.shell_folder()
    }
}

/// What a tab is called: what the program says, but for the `who@where: path` that shells
/// put of their own, which says less than the folder does.
fn named(title: Option<&str>, folder: &std::path::Path) -> String {
    let own = title.filter(|t| !t.split_once(':').is_some_and(|(who, _)| who.contains('@')));
    own.map_or_else(|| ferret_core::places::folder_name(folder), str::to_owned)
}

/// Whether the keys are for a shell.
pub fn has_keys(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.has_focus(view::id()))
}

impl App {
    pub(crate) fn toggle_terminal(&mut self) {
        if self.terminal.open {
            self.terminal.open = false;
            return;
        }
        self.terminal.open = true;
        self.terminal.focus = true;
        if self.terminal.sessions.is_empty() {
            self.new_terminal_tab();
        }
    }

    fn terminal_start(&self) -> PathBuf {
        self.current_dir().or_else(dirs::home_dir).unwrap_or_default()
    }

    pub(crate) fn new_terminal_tab(&mut self) {
        let size = Size { columns: 80, lines: 24 };
        match Session::open(&self.terminal_start(), size, self.waker.clone()) {
            Ok(session) => {
                self.terminal.sessions.push(session);
                self.terminal.active = self.terminal.sessions.len() - 1;
                self.terminal.open = true;
                self.terminal.focus = true;
            }
            Err(e) => {
                self.terminal.open = false;
                self.toasts.error(trf!("Cannot open terminal: {e}", e = e));
            }
        }
    }

    fn close_terminal_tab(&mut self, at: usize) {
        if at >= self.terminal.sessions.len() {
            return;
        }
        self.terminal.sessions.remove(at);
        if self.terminal.active >= at && self.terminal.active > 0 {
            self.terminal.active -= 1;
        }
        self.terminal.focus = true;
        if self.terminal.sessions.is_empty() {
            self.terminal.open = false;
        }
    }

    /// What the shells ask for, those that ended, and the folder they follow.
    pub(crate) fn poll_terminal(&mut self, ctx: &egui::Context) {
        for session in &mut self.terminal.sessions {
            if let Some(text) = session.poll() {
                ctx.copy_text(text);
            }
        }
        while let Some(at) = self.terminal.sessions.iter().position(|s| s.closed) {
            self.close_terminal_tab(at);
        }
        if !self.terminal.open || !self.settings.terminal_follow {
            return;
        }
        let Some(dir) = self.current_dir() else { return };
        if let Some(session) = self.terminal.sessions.get_mut(self.terminal.active)
            && session.folder != dir
            && session.at_rest()
        {
            session.change_folder(&dir);
        }
    }

    /// Looks for the words upwards from the last place found, and selects what it finds.
    fn find_in_terminal(&mut self, older: bool) {
        let Some(words) = self.terminal.search.clone().filter(|w| !w.is_empty()) else {
            return;
        };
        let Some(session) = self.terminal.sessions.get(self.terminal.active) else {
            return;
        };
        // As written, not as a pattern.
        let escaped: String = words
            .chars()
            .flat_map(|c| {
                let special = "\\.+*?()|[]{}^$#&-~".contains(c);
                special.then_some('\\').into_iter().chain(std::iter::once(c))
            })
            .collect();
        let Ok(mut regex) = RegexSearch::new(&escaped) else {
            return;
        };
        let mut term = session.term.lock();
        let bottom = Point::new(
            Line(i32::from(session.size.lines) - 1),
            Column(usize::from(session.size.columns).saturating_sub(1)),
        );
        let (way, side) = if older {
            (Direction::Left, Side::Right)
        } else {
            (Direction::Right, Side::Left)
        };
        let origin = match self.terminal.found {
            Some(at) if older => at.sub(&*term, alacritty_terminal::index::Boundary::None, 1),
            Some(at) => at.add(&*term, alacritty_terminal::index::Boundary::None, 1),
            None => bottom,
        };
        if let Some(found) = term.search_next(&mut regex, origin, way, side, None) {
            let (start, end) = (*found.start(), *found.end());
            let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
            selection.update(end, Side::Right);
            term.selection = Some(selection);
            term.scroll_to_point(start);
            self.terminal.found = Some(start);
        }
    }

    pub(crate) fn terminal_panel(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        let mut choose = None;
        let mut close = None;
        let mut new = false;
        let mut hide = false;
        let mut show_folder = false;
        let mut follow = self.settings.terminal_follow;
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            egui::ScrollArea::horizontal()
                .id_salt("ferret-terminal-tabs")
                .max_width((ui.available_width() - 230.0).max(80.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (i, session) in self.terminal.sessions.iter().enumerate() {
                            let folder = session.shell_folder().unwrap_or_else(|| session.folder.clone());
                            let name = named(session.title.as_deref(), &folder);
                            let short: String = name.chars().take(28).collect();
                            let title = format!("{}: {short}", i + 1);
                            let on = i == self.terminal.active;
                            let text = RichText::new(&title).color(if on { t.text } else { t.text_muted });
                            let tab = ui.selectable_label(on, text).on_hover_text(folder.to_string_lossy());
                            if tab.clicked() {
                                choose = Some(i);
                            }
                            if tab.middle_clicked() || (on && crisol::close_glyph(ui, 12.0, tr("Close this terminal")))
                            {
                                close = Some(i);
                            }
                        }
                    });
                });
            let plus = IconButton::new("plus", tr("New terminal (Ctrl+Shift+T)"));
            new = plus.size(IconButtonSize::Small).show(ui, &mut self.icons).clicked();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                hide = crisol::close_glyph(ui, 14.0, tr("Hide the terminal (F4)"));
                let search = IconButton::new("search", tr("Search the terminal (Ctrl+Shift+F)"));
                if search.size(IconButtonSize::Small).show(ui, &mut self.icons).clicked() {
                    self.terminal.search = match self.terminal.search {
                        Some(_) => None,
                        None => Some(String::new()),
                    };
                }
                let go = IconButton::new("folder-open", tr("Show the folder of the terminal"));
                show_folder = go.size(IconButtonSize::Small).show(ui, &mut self.icons).clicked();
                if self.terminal.sessions.first().is_some_and(Session::can_follow) {
                    ui.checkbox(&mut follow, tr("Follow the folder")).on_hover_text(tr(
                        "Takes the shell to the folder in front, while it waits for a command",
                    ));
                }
            });
        });
        let mut find = None;
        let mut shut = false;
        if let Some(words) = &mut self.terminal.search {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                let field = ui.add(
                    crate::fonts::field(words)
                        .hint_text(tr("Search the terminal"))
                        .desired_width(260.0),
                );
                crate::states::name(ui, &field, tr("Search the terminal"));
                if field.changed() {
                    self.terminal.found = None;
                    find = Some(true);
                }
                let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if entered {
                    // Enter goes back in time, with Shift forward.
                    find = Some(!ui.input(|i| i.modifiers.shift));
                    field.request_focus();
                } else if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    shut = true;
                } else if !field.has_focus() && ui.memory(|m| m.focused().is_none()) {
                    field.request_focus();
                }
            });
        }
        if shut {
            // It closed the search: the shell is not to read it too.
            ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            self.terminal.search = None;
            self.terminal.focus = true;
        }
        if let Some(older) = find {
            self.find_in_terminal(older);
        }
        let dark = self.is_dark();
        let font = f32::from(self.settings.terminal_font.clamp(8, 32));
        let asked = match self.terminal.sessions.get_mut(self.terminal.active) {
            Some(session) => {
                if std::mem::take(&mut self.terminal.focus) {
                    ui.memory_mut(|m| m.request_focus(view::id()));
                }
                view::show(ui, session, font, dark)
            }
            None => Vec::new(),
        };
        for what in asked {
            match what {
                Asked::Find => {
                    self.terminal.search.get_or_insert_default();
                    ui.memory_mut(|m| m.surrender_focus(view::id()));
                }
                Asked::NewTab => new = true,
                Asked::CloseTab => close = Some(self.terminal.active),
                Asked::Bigger(by) => {
                    let now = self.settings.terminal_font.saturating_add_signed(by);
                    self.settings.terminal_font = now.clamp(8, 32);
                    self.save_settings();
                }
                Asked::PasteSelected => {
                    let words: Vec<String> = self
                        .tab()
                        .selected_paths()
                        .iter()
                        .filter_map(|p| session::word(p))
                        .collect();
                    if let Some(session) = self.terminal.sessions.get_mut(self.terminal.active) {
                        session.write(words.join(" ").into_bytes());
                        self.terminal.focus = true;
                    }
                }
            }
        }
        if let Some(i) = choose {
            self.terminal.active = i;
            self.terminal.focus = true;
            self.terminal.found = None;
        }
        if follow != self.settings.terminal_follow {
            self.settings.terminal_follow = follow;
            self.save_settings();
        }
        if show_folder && let Some(dir) = self.terminal.folder() {
            self.navigate(crate::tab::Location::Dir(dir));
            // It is where the shell is already: it is not to be taken back.
        }
        if let Some(i) = close {
            self.close_terminal_tab(i);
        }
        if new {
            self.new_terminal_tab();
        }
        if hide {
            self.terminal.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::named;
    use std::path::Path;

    #[test]
    fn a_tab_says_the_folder_or_the_program() {
        let at = Path::new("/tmp/proj");
        assert_eq!(named(Some("ana@pc: ~/proj"), at), "proj");
        assert_eq!(named(None, at), "proj");
        assert_eq!(named(Some("vim: notes.txt"), at), "vim: notes.txt");
    }
}
