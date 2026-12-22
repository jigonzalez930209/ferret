//! The welcome, the guide, what is new, the shortcut sheet, feedback and one-time hints.
use ferret_core::i18n::{self, later, tr};
use ferret_core::trf;
use std::fmt::Write as _;

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::presets::Preset;

use crate::app::App;
use crate::button::Button;
use crate::commands::{self, Command, Scope};

pub const WHATS_NEW: usize = 0;

/// The pages of the documentation that matter inside the app.
pub const PAGES: [(&str, &str); 12] = [
    (later("What's new"), include_str!("../../../CHANGELOG.md")),
    (later("First steps"), include_str!("../../../docs/guide/first-steps.md")),
    (later("The window"), include_str!("../../../docs/guide/interface.md")),
    (
        later("Moving around"),
        include_str!("../../../docs/explorer/navigation.md"),
    ),
    (later("Views"), include_str!("../../../docs/explorer/views.md")),
    (
        later("Working with files"),
        include_str!("../../../docs/explorer/files.md"),
    ),
    (later("Copying"), include_str!("../../../docs/explorer/copier.md")),
    (later("Search"), include_str!("../../../docs/explorer/search.md")),
    (later("Previews"), include_str!("../../../docs/explorer/preview.md")),
    (later("Themes"), include_str!("../../../docs/customize/themes.md")),
    (later("Shortcuts"), include_str!("../../../docs/customize/shortcuts.md")),
    (later("Settings"), include_str!("../../../docs/customize/settings.md")),
];

/// The same pages in Spanish, after the changelog, which is only in English.
const SPANISH: [&str; PAGES.len() - 1] = [
    include_str!("../../../docs/es/guide/first-steps.md"),
    include_str!("../../../docs/es/guide/interface.md"),
    include_str!("../../../docs/es/explorer/navigation.md"),
    include_str!("../../../docs/es/explorer/views.md"),
    include_str!("../../../docs/es/explorer/files.md"),
    include_str!("../../../docs/es/explorer/copier.md"),
    include_str!("../../../docs/es/explorer/search.md"),
    include_str!("../../../docs/es/explorer/preview.md"),
    include_str!("../../../docs/es/customize/themes.md"),
    include_str!("../../../docs/es/customize/shortcuts.md"),
    include_str!("../../../docs/es/customize/settings.md"),
];

/// The text of a page in the language of the interface.
fn page_text(page: usize) -> Option<&'static str> {
    let english = PAGES.get(page).map(|(_, body)| *body);
    match i18n::current() {
        i18n::Language::English => english,
        i18n::Language::Spanish => page.checked_sub(1).and_then(|n| SPANISH.get(n).copied()).or(english),
    }
}

#[derive(Default)]
pub struct Guide {
    pub query: String,
    pub page: Option<usize>,
}

/// Pages holding every word of `query`.
pub fn find_pages(query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    PAGES
        .iter()
        .enumerate()
        .filter(|(i, (title, _))| {
            let body = page_text(*i).unwrap_or_default();
            let text = format!("{title}\n{}\n{body}", tr(title)).to_lowercase();
            words.iter().all(|w| text.contains(w))
        })
        .map(|(i, _)| i)
        .collect()
}

/// The first versions of the changelog, not the whole history.
fn recent_changes(text: &str) -> &str {
    let mut starts = text.match_indices("\n## [").map(|(i, _)| i);
    let from = starts.next().unwrap_or(0);
    let to = starts.nth(2).unwrap_or(text.len());
    text.get(from..to).unwrap_or(text)
}

/// Prose with headings, lists, tables and code, as plain widgets.
fn markdown(ui: &mut egui::Ui, text: &str) {
    let t = theme::current(ui.ctx());
    let mut code = false;
    let mut front = text.starts_with("---");
    for (n, line) in text.lines().enumerate() {
        if front {
            front = n == 0 || line != "---";
            continue;
        }
        if line.starts_with("```") {
            code = !code;
            continue;
        }
        let plain = strip_marks(line);
        if code || line.starts_with('|') {
            if !line.contains("---") {
                let row = if code {
                    line.to_owned()
                } else {
                    plain.trim_matches('|').replace('|', "  ·  ")
                };
                ui.label(
                    RichText::new(row)
                        .font(crate::fonts::monospace(ui.ctx(), 11.5))
                        .color(t.text_muted),
                );
            }
        } else if let Some(title) = plain.strip_prefix('#') {
            let level = title.chars().take_while(|c| *c == '#').count();
            let size = [18.0, 15.0, 13.5].get(level).copied().unwrap_or(13.0);
            ui.add_space(8.0);
            ui.label(
                RichText::new(title.trim_start_matches('#').trim())
                    .size(crate::fonts::size(ui.ctx(), size))
                    .strong(),
            );
        } else if let Some(item) = plain.trim_start().strip_prefix("- ") {
            ui.horizontal_top(|ui| {
                ui.add_space(8.0 + 6.0 * (plain.len() - plain.trim_start().len()) as f32);
                ui.label(RichText::new("•").color(t.text_muted));
                ui.add(egui::Label::new(item).wrap());
            });
        } else if plain.trim().is_empty() {
            ui.add_space(4.0);
        } else if !plain.starts_with(":::") && !plain.starts_with("![") {
            ui.add(egui::Label::new(plain).wrap());
        }
    }
}

/// `**bold**`, `` `code` `` and `[text](link)` as their text.
fn strip_marks(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find('[') {
        let (before, link) = rest.split_at(at);
        out.push_str(before);
        let parts = link
            .find("](")
            .and_then(|m| Some((link.get(1..m)?, link.get(m + 2..)?)))
            .and_then(|(text, tail)| Some((text, tail.split_once(')')?.1)));
        match parts {
            Some((text, tail)) if !text.contains('[') => {
                out.push_str(text);
                rest = tail;
            }
            _ => {
                out.push('[');
                rest = link.get(1..).unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "")
        .replace("<kbd>", "")
        .replace("</kbd>", "")
        .replace('`', "")
}

/// A GitHub issue with the title and text already written.
pub fn feedback_url(text: &str) -> String {
    let title: String = text.lines().next().unwrap_or_default().chars().take(80).collect();
    // Browsers and GitHub cut very long addresses.
    let text: String = text.chars().take(4000).collect();
    let body = format!(
        "{text}\n\n---\nFerret {} · {} {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    format!(
        "https://github.com/jigonzalez930209/ferret/issues/new?title={}&body={}",
        escape(&title),
        escape(&body)
    )
}

fn escape(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

impl App {
    /// What a person sees on opening Ferret: the welcome the first time, a note after an
    /// update, and the offer to report a crash.
    pub fn greet(&mut self) {
        self.tips_on = true;
        self.announce_plugin_updates();
        let version = env!("CARGO_PKG_VERSION");
        if !self.settings.welcomed {
            self.welcome_step = Some(0);
        } else if self.settings.last_version != version {
            let id = self.toasts.add(
                Toast::new(ToastKind::Info, trf!("Ferret is now {version}", version = version))
                    .action(tr("What's New"))
                    .duration(12.0),
            );
            self.toast_actions.push((id, Command::WhatsNew));
        }
        if self.settings.last_version != version {
            self.settings.last_version = version.to_owned();
            self.save_settings();
        }
        if self
            .config_dir
            .as_ref()
            .is_some_and(|d| crate::diagnostics::take_crash(d).is_some())
        {
            let id = self.toasts.add(
                Toast::new(ToastKind::Warning, tr("Ferret closed unexpectedly last time"))
                    .description(tr("The report stays on this computer unless you send it."))
                    .action(tr("See Report"))
                    .persistent(),
            );
            self.toast_actions.push((id, Command::Diagnostics));
        }
    }

    /// A hint shown once, the first time it is useful.
    pub(crate) fn tip(&mut self, id: &str, text: &str) {
        if self.tips_on && self.settings.show_tips && self.settings.seen_tips.insert(id.to_owned()) {
            self.toasts
                .add(Toast::new(ToastKind::Info, text).description(tr("Tip")).duration(8.0));
            self.save_settings();
        }
    }

    /// Shows the hint that fits what is going on, if it was never shown.
    pub(crate) fn hints(&mut self) {
        if !self.tips_on || !self.settings.show_tips || self.welcome_step.is_some() || !self.toasts.is_empty() {
            return;
        }
        if self.other.is_some() {
            self.tip(
                "split",
                tr("F8 goes to the other folder, Ctrl+U swaps them and F5 copies across"),
            );
        } else if self.dnd.is_dragging_folder() {
            self.tip("star", tr("Drop a folder on Starred or Places to keep it at hand"));
        } else if !self.journal.undo.is_empty() {
            self.tip(
                "undo",
                tr("Ctrl+Z takes back moves, copies, renames and deletions, even tomorrow"),
            );
        } else if self.tab().selected.len() == 1 && !self.settings.show_preview {
            self.tip(
                "preview",
                tr("Press Space to see what is inside a file without opening it"),
            );
        } else if self.tabs.len() > 2 {
            self.tip(
                "tabs",
                tr("Right-click a tab to give it a color, pin it or send it to the other side"),
            );
        }
    }

    pub(crate) fn ui_help(&mut self, ctx: &egui::Context) {
        self.hints();
        self.ui_welcome(ctx);
        self.ui_guide(ctx);
        self.ui_cheat_sheet(ctx);
        self.ui_feedback(ctx);
        self.ui_diagnostics(ctx);
    }

    fn ui_welcome(&mut self, ctx: &egui::Context) {
        let Some(step) = self.welcome_step else { return };
        let t = theme::current(ctx);
        let mut open = true;
        let mut next = Some(step);
        let titles = [
            tr("Welcome to Ferret"),
            tr("What are you used to?"),
            tr("Size and places"),
            tr("Good to know"),
        ];
        let title = titles.get(step).copied().unwrap_or_default();
        Dialog::new("ferret-welcome", title, &mut open)
            .width(520.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(trf!("Step {x} of {n}", x = step + 1, n = titles.len()))
                        .color(t.text_muted)
                        .size(crate::fonts::size(ui.ctx(), 11.5)),
                );
                ui.add_space(6.0);
                match step {
                    0 => self.welcome_look(ui),
                    1 => self.welcome_habits(ui),
                    2 => self.welcome_size(ui),
                    _ => {
                        for (keys, what) in [
                            ("Space", tr("shows what is inside the selected file")),
                            ("Ctrl+Z", tr("takes back a move, copy, rename or deletion")),
                            ("Ctrl+K", tr("finds any command by its name")),
                            ("F3", tr("splits the window into two folders")),
                            ("?", tr("lists every shortcut")),
                        ] {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(keys)
                                        .font(crate::fonts::monospace(ui.ctx(), 12.5))
                                        .strong(),
                                );
                                ui.label(what);
                            });
                        }
                        ui.add_space(4.0);
                        ui.label(tr("Help › Guide explains the rest. This tour is there too."));
                    }
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let last = step + 1 == titles.len();
                    if Button::new(if last { tr("Start") } else { tr("Next") })
                        .show(ui)
                        .clicked()
                    {
                        next = (!last).then_some(step + 1);
                    }
                    if step > 0
                        && Button::new(tr("Back"))
                            .variant(ButtonVariant::Secondary)
                            .show(ui)
                            .clicked()
                    {
                        next = Some(step - 1);
                    }
                    if !last && Button::new(tr("Skip")).variant(ButtonVariant::Ghost).show(ui).clicked() {
                        next = None;
                    }
                });
            });
        if !open {
            next = None;
        }
        if next.is_none() {
            self.settings.welcomed = true;
            self.save_settings();
        }
        self.welcome_step = next;
    }

    fn welcome_look(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.label(tr("Choose how it looks. Everything can be changed later in Settings."));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let follow = self.theme.follow_system();
            if ui.selectable_label(follow, tr("Like the system")).clicked() {
                self.theme.set_follow_system(&ctx, true);
                self.save_settings();
            }
            for (id, name) in [
                (crisol::ThemeId::GithubLight, tr("Light")),
                (crisol::ThemeId::GithubDark, tr("Dark")),
            ] {
                let on = !follow && self.theme.requested() == id && !self.settings.theme.starts_with("custom:");
                if ui.selectable_label(on, name).clicked() {
                    self.theme.set_follow_system(&ctx, false);
                    self.set_builtin_theme(&ctx, id);
                }
            }
        });
        ui.add_space(6.0);
        let themes = self.custom_themes.clone();
        egui::ScrollArea::vertical().max_height(210.0).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for theme in &themes {
                    let active = self.settings.theme.strip_prefix("custom:") == Some(theme.id.as_str());
                    let tokens = crate::themes::to_crisol(theme);
                    let mode = if theme.file.dark { tr("Dark") } else { tr("Light") };
                    if crate::settings_ui::theme_card(ui, &tokens, &theme.file.name, mode, active).clicked() {
                        self.theme.set_follow_system(&ctx, false);
                        self.set_custom_theme(&ctx, &theme.id);
                    }
                }
            });
        });
    }

    /// Text, row height with a sample, and the folders to keep at hand.
    fn welcome_size(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Text"));
            for (percent, name) in [(100, tr("Normal")), (125, tr("Large")), (150, tr("Very large"))] {
                if ui.selectable_label(self.settings.text_size == percent, name).clicked() {
                    self.set_text_size(&ctx, percent);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Rows"));
            for (id, name) in [
                ("compact", tr("Compact")),
                ("default", tr("Cozy")),
                ("comfortable", tr("Spacious")),
            ] {
                if ui.selectable_label(self.settings.density == id, name).clicked() {
                    self.settings.density = id.into();
                    self.apply_appearance(&ctx);
                    self.save_settings();
                }
            }
        });
        ui.add_space(6.0);
        let row = (crate::chrome::ROW_HEIGHT * crate::chrome::density_factor(&ctx)).round();
        egui::Frame::new().fill(t.surface).corner_radius(6).show(ui, |ui| {
            for (i, (icon, name, size)) in [
                ("folder", tr("Holidays"), tr("12 items")),
                ("file-image", "beach.jpg", "2.1 MB"),
                ("file-text", "list.txt", "1 KB"),
            ]
            .into_iter()
            .enumerate()
            {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row), egui::Sense::hover());
                if i == 1 {
                    ui.painter().rect_filled(rect.shrink(2.0), 5.0, t.selection);
                }
                let y = rect.center().y;
                self.icons
                    .paint(ui, icon, egui::pos2(rect.left() + 18.0, y), 16.0, t.accent);
                let font = crate::fonts::proportional(ui.ctx(), 13.0);
                let left = egui::pos2(rect.left() + 34.0, y);
                ui.painter()
                    .text(left, egui::Align2::LEFT_CENTER, name, font.clone(), t.text);
                let right = egui::pos2(rect.right() - 12.0, y);
                ui.painter()
                    .text(right, egui::Align2::RIGHT_CENTER, size, font, t.text_muted);
            }
        });
        ui.add_space(8.0);
        ui.label(tr("Folders to keep starred in the sidebar:"));
        ui.horizontal_wrapped(|ui| {
            for place in ferret_core::places::user_places() {
                let mut on = self.settings.favorites.contains(&place.path);
                if ui.checkbox(&mut on, &place.label).changed() {
                    if on {
                        self.settings.favorites.push(place.path.clone());
                    } else {
                        self.settings.favorites.retain(|p| *p != place.path);
                    }
                    self.save_settings();
                }
            }
        });
    }

    fn welcome_habits(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.label(tr("Ferret can start out like the file manager you know:"));
        ui.add_space(6.0);
        for preset in Preset::ALL {
            let on = preset.diff(&self.settings).is_empty();
            let row = ui.selectable_label(on, format!("{}  —  {}", preset.label(), preset.blurb()));
            if row.clicked() {
                preset.apply(&mut self.settings);
                self.apply_appearance(&ctx);
                self.save_settings();
                self.reload_all();
            }
        }
        ui.add_space(6.0);
        let mut single = self.settings.single_click;
        if ui
            .checkbox(&mut single, tr("Open files and folders with one click"))
            .changed()
        {
            self.settings.single_click = single;
            self.save_settings();
        }
    }

    fn ui_guide(&mut self, ctx: &egui::Context) {
        let Some(mut guide) = self.guide_open.take() else {
            return;
        };
        let mut open = true;
        Dialog::new("ferret-guide", tr("Guide"), &mut open)
            .width(820.0)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(190.0);
                        ui.add(
                            crate::fonts::field(&mut guide.query)
                                .hint_text(tr("Search the guide"))
                                .desired_width(180.0),
                        );
                        ui.add_space(4.0);
                        let found = find_pages(&guide.query);
                        if found.is_empty() {
                            ui.label(tr("Nothing found"));
                        }
                        let shown = guide.page.unwrap_or(1);
                        if !guide.query.is_empty() && !found.contains(&shown) {
                            guide.page = found.first().copied();
                        }
                        for i in found {
                            if let Some((title, _)) = PAGES.get(i)
                                && ui.selectable_label(guide.page.unwrap_or(1) == i, tr(title)).clicked()
                            {
                                guide.page = Some(i);
                            }
                        }
                    });
                    ui.separator();
                    let page = guide.page.unwrap_or(1);
                    egui::ScrollArea::vertical()
                        .id_salt(("ferret-guide-page", page))
                        .max_height(520.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if let Some(body) = page_text(page) {
                                let body = if page == WHATS_NEW { recent_changes(body) } else { body };
                                ui.vertical(|ui| markdown(ui, body));
                            }
                        });
                });
            });
        if open {
            self.guide_open = Some(guide);
        }
    }

    /// The shortcuts in use now, with the user's own keys.
    fn ui_cheat_sheet(&mut self, ctx: &egui::Context) {
        if !self.cheat_sheet_open {
            return;
        }
        let t = theme::current(ctx);
        let mut open = true;
        let mut customize = false;
        let typing = self.settings.typing;
        let overrides = self.settings.keybindings.clone();
        Dialog::new("ferret-cheat-sheet", tr("Keyboard Shortcuts"), &mut open)
            .width(860.0)
            .show(ctx, |ui| {
                let mono = crate::fonts::monospace(ui.ctx(), 12.0);
                egui::ScrollArea::vertical().max_height(540.0).show(ui, |ui| {
                    ui.columns(2, |cols| {
                        for (col, scope, title) in
                            [(0, Scope::Global, tr("Anywhere")), (1, Scope::List, tr("On the files"))]
                        {
                            let Some(ui) = cols.get_mut(col) else { continue };
                            ui.label(RichText::new(title).strong());
                            for b in commands::bindings().iter().filter(|b| b.scope == scope && !b.alias) {
                                let (mods, key) = commands::effective(b, &overrides);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(commands::format_shortcut(mods, key))
                                            .font(mono.clone())
                                            .color(t.accent),
                                    );
                                    ui.label(b.label);
                                });
                            }
                        }
                        let Some(ui) = cols.get_mut(1) else { return };
                        ui.add_space(8.0);
                        use ferret_core::settings::Typing;
                        let title = match typing {
                            Typing::Select => tr("Typing a name selects it"),
                            Typing::Filter => tr("Typing filters the folder"),
                            Typing::Shortcuts | Typing::Vim => tr("One key after the other"),
                        };
                        ui.label(RichText::new(title).strong());
                        if matches!(typing, Typing::Shortcuts | Typing::Vim) {
                            for (keys, name) in crate::typing::sheet(typing == Typing::Vim) {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(keys).font(mono.clone()).color(t.accent));
                                    ui.label(name);
                                });
                            }
                        }
                    });
                });
                ui.add_space(6.0);
                customize = Button::new(tr("Change Shortcuts…"))
                    .variant(ButtonVariant::Secondary)
                    .show(ui)
                    .clicked();
            });
        if customize {
            self.settings_page = crate::app::SettingsPage::Shortcuts;
            self.settings_open = true;
        }
        self.cheat_sheet_open = open && !customize;
    }

    fn ui_feedback(&mut self, ctx: &egui::Context) {
        let Some(mut text) = self.feedback.take() else { return };
        let mut open = true;
        let mut send = false;
        Dialog::new("ferret-feedback", tr("Send Feedback"), &mut open)
            .width(520.0)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Opens a GitHub issue in your browser with this text and your version of Ferret and system. \
                     Nothing is sent until you publish it there, and issues are public.",
                ));
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .hint_text(tr("What happened, or what would you like?"))
                        .desired_rows(8)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);
                send = Button::new(tr("Open in Browser"))
                    .enabled(!text.trim().is_empty())
                    .show(ui)
                    .clicked();
            });
        if send {
            if let Err(e) = open::that_detached(feedback_url(text.trim())) {
                self.toasts.error(trf!("Cannot open the browser: {e}", e = e));
            }
        } else if open {
            self.feedback = Some(text);
        }
    }

    fn ui_diagnostics(&mut self, ctx: &egui::Context) {
        let Some(mut report) = self.diagnostics.take() else {
            return;
        };
        let mut open = true;
        let (mut save, mut copy) = (false, false);
        Dialog::new("ferret-diagnostics", tr("Diagnostic Report"), &mut open)
            .width(720.0)
            .show(ctx, |ui| {
                ui.label(tr(
                    "Helps to find a problem. It is not sent anywhere: read it, then save or copy it for an issue.",
                ));
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut report)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY),
                    );
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    save = Button::new(tr("Save to Downloads")).show(ui).clicked();
                    copy = Button::new(tr("Copy"))
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .clicked();
                });
            });
        if copy {
            ctx.copy_text(report.clone());
            self.toasts.success(tr("Report copied"));
        }
        if save {
            let dir = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
            let path = dir.join(format!("ferret-report-{}.txt", crate::undo_ui::unix_now()));
            match std::fs::write(&path, &report) {
                Ok(()) => {
                    let id = self.toasts.add(
                        Toast::new(ToastKind::Success, trf!("Saved {path}", path = path.display()))
                            .action(tr("Show"))
                            .duration(8.0),
                    );
                    self.toast_actions.push((id, Command::Reveal(path)));
                }
                Err(e) => {
                    self.toasts
                        .error(trf!("Cannot save {path}: {e}", path = path.display(), e = e));
                }
            }
        }
        if open {
            self.diagnostics = Some(report);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page that changes in one language has to change in the other.
    #[test]
    fn the_spanish_pages_have_the_same_parts() {
        for ((title, english), spanish) in super::PAGES.iter().skip(1).zip(super::SPANISH) {
            let parts = |text: &str, mark: &str| text.lines().filter(|l| l.starts_with(mark)).count();
            assert!(spanish.starts_with("# "), "{title}");
            assert_eq!(parts(english, "## "), parts(spanish, "## "), "sections of {title}");
            assert_eq!(parts(english, "| "), parts(spanish, "| "), "table rows of {title}");
        }
    }

    #[test]
    fn guide_search_and_feedback_address() {
        assert_eq!(find_pages("").len(), PAGES.len());
        assert!(find_pages("miller columns").iter().any(|i| PAGES[*i].0 == "Views"));
        assert!(find_pages("zzzzqqq").is_empty());
        assert_eq!(strip_marks("**a** `b` [c](d) <kbd>[x</kbd>"), "a b c [x");
        let url = feedback_url("Ñu & más\nline");
        assert!(url.contains("title=%C3%91u%20%26%20m%C3%A1s&body="), "{url}");
        assert!(recent_changes(PAGES[WHATS_NEW].1).starts_with("\n## ["));
    }
}
