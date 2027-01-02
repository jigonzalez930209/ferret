//! The welcome, the guide, what is new, the shortcut sheet, feedback and one-time hints.
mod guide;
mod sheets;
mod welcome;

use ferret_core::i18n::{self, later, tr};
use ferret_core::trf;
use std::fmt::Write as _;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, Rect, Stroke, vec2};
use crisol::theme;
use ferret_core::settings::ViewMode;
use ferret_plugins::Manifest;

use crate::app::{App, SettingsPage};
use crate::commands::Command;
use crate::diagrams;
use crate::plugin_v2::permission_text;
use crate::sheet::tint;

pub const WHATS_NEW: usize = 0;

/// The pages of the documentation that matter inside the app.
pub const PAGES: [(&str, &str); 13] = [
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
    (later("Plugins"), include_str!("../../../docs/guide/plugins.md")),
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
    include_str!("../../../docs/es/guide/plugins.md"),
];

/// The text of a page in the language of the interface.
fn page_text(page: usize) -> Option<&'static str> {
    let english = PAGES.get(page).map(|(_, body)| *body);
    match i18n::current() {
        i18n::Language::Spanish => page.checked_sub(1).and_then(|n| SPANISH.get(n).copied()).or(english),
        // The other languages have no guide of their own yet.
        _ => english,
    }
}

/// The guide. Without a page it shows the map.
#[derive(Default)]
pub struct Guide {
    pub query: String,
    /// One of [`PAGES`], or the help of a plugin after them.
    pub page: Option<usize>,
    /// The installed plugins, read when the guide opens.
    plugins: Option<Vec<PluginPage>>,
    /// The page whose row the list on the left was last moved to.
    revealed: Option<usize>,
}

struct PluginPage {
    id: String,
    name: String,
    icon: &'static str,
    /// The formats it opens, or how many actions it has.
    words: String,
    /// What it brings, in Markdown.
    text: String,
}

impl Guide {
    /// The guide at a page, or at the map.
    pub fn at(page: Option<usize>) -> Self {
        Self {
            page,
            ..Self::default()
        }
    }

    /// The guide at the page of a plugin.
    pub(crate) fn of_plugin(app: &App, id: &str) -> Self {
        let plugins = plugin_pages(app);
        let page = plugins
            .iter()
            .position(|p| p.id == id)
            .map_or(PLUGINS, |n| PAGES.len() + n);
        Self {
            page: Some(page),
            plugins: Some(plugins),
            ..Self::default()
        }
    }

    /// They changed: they are read again, and a page after the fixed ones may be another now.
    pub(crate) fn forget_plugins(&mut self) {
        self.plugins = None;
        if self.page.is_some_and(|p| p >= PAGES.len()) {
            self.page = Some(PLUGINS);
        }
    }

    fn plugin(&self, page: usize) -> Option<&PluginPage> {
        self.plugins.as_ref()?.get(page.checked_sub(PAGES.len())?)
    }

    fn title(&self, page: usize) -> &str {
        match PAGES.get(page) {
            Some((title, _)) => tr(title),
            None => self.plugin(page).map_or("", |p| &p.name),
        }
    }

    fn icon(&self, page: usize) -> &'static str {
        match LOOK.get(page) {
            Some((icon, _, _)) => icon,
            None => self.plugin(page).map_or("puzzle", |p| p.icon),
        }
    }

    fn words(&self, page: usize) -> &str {
        match LOOK.get(page) {
            Some((_, _, words)) => tr(words),
            None => self.plugin(page).map_or("", |p| &p.words),
        }
    }

    /// The routes, the last one with the installed plugins.
    fn routes(&self) -> Vec<(&'static str, Vec<usize>)> {
        let mut all: Vec<_> = ROUTES.iter().map(|(name, pages)| (tr(name), pages.to_vec())).collect();
        if let (Some((_, last)), Some(plugins)) = (all.last_mut(), &self.plugins) {
            last.extend(PAGES.len()..PAGES.len() + plugins.len());
        }
        all
    }

    /// The route of a page.
    fn route_of(&self, page: usize) -> usize {
        ROUTES
            .iter()
            .position(|(_, pages)| pages.contains(&page))
            .unwrap_or(ROUTES.len() - 1)
    }

    /// The page before (-1) or after (1) along the routes.
    fn neighbor(&self, page: usize, step: isize) -> Option<usize> {
        let all: Vec<usize> = self.routes().into_iter().flat_map(|(_, pages)| pages).collect();
        let at = all.iter().position(|p| *p == page)?;
        all.get(at.checked_add_signed(step)?).copied()
    }

    /// Pages holding every word of the search.
    fn found(&self) -> Vec<usize> {
        let mut all = find_pages(&self.query);
        let words = words_of(&self.query);
        for (n, p) in self.plugins.iter().flatten().enumerate() {
            if holds(&format!("{}\n{}\n{}", p.name, p.words, p.text), &words) {
                all.push(PAGES.len() + n);
            }
        }
        all
    }
}

fn words_of(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

fn holds(text: &str, words: &[String]) -> bool {
    let text = text.to_lowercase();
    words.iter().all(|w| text.contains(w))
}

/// A page for each installed plugin: its own help, or what its manifest says.
fn plugin_pages(app: &App) -> Vec<PluginPage> {
    let language = i18n::current().code();
    app.plugins
        .iter()
        .map(|p| {
            let m = &p.manifest;
            let formats = extensions(m);
            let words = if formats.is_empty() {
                trf!("Actions: {n}", n = m.actions.len())
            } else {
                short_list(&formats, 3)
            };
            PluginPage {
                id: m.id.clone(),
                name: m.name.clone(),
                icon: plugin_icon(m, &formats),
                words,
                text: p.help(language).unwrap_or_else(|| described(m, language)),
            }
        })
        .collect()
}

/// The formats a plugin opens, as `.pdf`.
fn extensions(m: &Manifest) -> Vec<String> {
    let all = m.previewers.iter().flat_map(|p| &p.extensions);
    all.map(|e| format!(".{e}")).collect()
}

/// The first names, and how many more there are.
pub(crate) fn short_list(names: &[String], most: usize) -> String {
    let mut out = names.iter().take(most).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > most {
        let _ = write!(out, " +{}", names.len() - most);
    }
    out
}

fn plugin_icon(m: &Manifest, formats: &[String]) -> &'static str {
    if m.marks {
        return "git-branch";
    }
    let has = |all: &[&str]| formats.iter().any(|f| all.contains(&f.as_str()));
    if has(&[".rs", ".html", ".ipynb"]) {
        "code"
    } else if has(&[".xlsx", ".csv", ".parquet"]) {
        "table"
    } else if has(&[".sqlite"]) {
        "database"
    } else if has(&[".epub", ".cbz"]) {
        "book-open"
    } else if has(&[".svg", ".psd", ".dng"]) {
        "image"
    } else if has(&[".ttf"]) {
        "type"
    } else if has(&[".deb"]) {
        "package"
    } else if has(&[".pem"]) {
        "shield-check"
    } else if has(&[".torrent"]) {
        "download"
    } else if has(&[".pdf", ".docx", ".md"]) {
        "file-text"
    } else {
        // That of the first thing it does.
        crate::plugin_v3::menu_icon(m.actions.first().and_then(|a| a.icon.as_deref()))
    }
}

/// The page of a plugin that brings no help.
fn described(m: &Manifest, language: &str) -> String {
    // What a manifest says is text, not marks.
    let clean = |s: &str| s.replace(['*', '`', '[', '<', '|'], " ").replace('\n', " ");
    let mut out = format!("{}\n", clean(&m.description));
    let formats = extensions(m);
    if !formats.is_empty() {
        let _ = write!(
            out,
            "\n## {}\n\n`{}`\n",
            tr("Formats"),
            formats.join("` `").replace(['<', '|'], " ")
        );
    }
    if !m.actions.is_empty() {
        let _ = write!(out, "\n## {}\n\n", tr("Actions"));
        for a in &m.actions {
            let _ = writeln!(out, "- **{}**", clean(a.title_in(language)));
        }
    }
    let asked = m.consent_needed();
    if !asked.is_empty() {
        let _ = write!(out, "\n## {}\n\n", tr("It asks before it can"));
        for p in asked {
            let _ = writeln!(out, "- {}", permission_text(p));
        }
    }
    out
}

/// Stops in a row of the map.
const STOPS: usize = 4;

/// The page about plugins, before those of each one.
const PLUGINS: usize = 12;

/// The pages as the stops of five routes, each with its color.
const ROUTES: [(&str, &[usize]); 5] = [
    (later("Start here"), &[1, 2, 0]),
    (later("Find your way"), &[3, 4, 7, 8]),
    (later("Handle your files"), &[5, 6]),
    (later("Make it yours"), &[9, 10, 11]),
    (later("Plugins"), &[PLUGINS]),
];

/// Icon, address in the documentation and a few words of each page.
const LOOK: [(&str, &str, &str); PAGES.len()] = [
    ("sparkles", "", later("What changed in the last versions")),
    ("footprints", "/guide/first-steps", later("What you will do every day")),
    ("app-window", "/guide/interface", later("What each part is for")),
    (
        "compass",
        "/explorer/navigation",
        later("Folders, tabs, history and servers"),
    ),
    ("layout-grid", "/explorer/views", later("List, grid, columns and map")),
    (
        "files",
        "/explorer/files",
        later("Select, copy, rename, delete and undo"),
    ),
    ("copy", "/explorer/copier", later("Fast, verified and safe copies")),
    ("search", "/explorer/search", later("By name, by content, at once")),
    ("eye", "/explorer/preview", later("See a file without opening it")),
    ("palette", "/customize/themes", later("Colors, light and dark")),
    ("keyboard", "/customize/shortcuts", later("Every key, and your own")),
    ("settings", "/customize/settings", later("All that you can change")),
    ("puzzle", "/plugins", later("Get more formats and actions")),
];

/// The page that a link of the documentation leads to.
fn page_of(address: &str) -> Option<usize> {
    let address = address.split('#').next().unwrap_or_default().trim_end_matches('/');
    LOOK.iter()
        .position(|(_, path, _)| !path.is_empty() && *path == address)
}

/// What can be tried from a page: a name, the command and the page of Settings it needs.
fn to_try(page: usize) -> Vec<(&'static str, Command, Option<SettingsPage>)> {
    let c = |name, command| (name, command, None);
    let s = |name, page| (name, Command::Settings, Some(page));
    match page {
        1 | 2 => vec![c(tr("Take the Tour"), Command::Welcome)],
        3 => vec![
            c(tr("Type a Path"), Command::EditPath),
            c(tr("Split the Window"), Command::ToggleSplit),
        ],
        4 => vec![
            c(tr("List"), Command::SetView(ViewMode::List)),
            c(tr("Grid"), Command::SetView(ViewMode::Grid)),
            c(tr("Columns"), Command::SetView(ViewMode::Columns)),
            c(tr("Photos"), Command::SetView(ViewMode::Photos)),
        ],
        5 => vec![c(tr("Undo History…"), Command::UndoHistory)],
        6 => vec![s(tr("Copy Settings"), SettingsPage::Copy)],
        7 => vec![c(tr("Search in This Folder"), Command::Find)],
        8 => vec![c(tr("Show or Hide the Previewer"), Command::TogglePreview)],
        9 => vec![s(tr("Choose a Theme"), SettingsPage::Appearance)],
        10 => vec![
            c(tr("Every Shortcut"), Command::CheatSheet),
            s(tr("Change Shortcuts…"), SettingsPage::Shortcuts),
        ],
        11 => vec![c(tr("Open Settings"), Command::Settings)],
        PLUGINS => vec![
            c(tr("Open the Marketplace"), Command::OpenMarketplace),
            s(tr("Installed Plugins"), SettingsPage::Plugins),
        ],
        _ => Vec::new(),
    }
}

/// Pages holding every word of `query`.
pub fn find_pages(query: &str) -> Vec<usize> {
    let words = words_of(query);
    PAGES
        .iter()
        .enumerate()
        .filter(|(i, (title, _))| {
            let body = page_text(*i).unwrap_or_default();
            holds(&format!("{title}\n{}\n{body}", tr(title)), &words)
        })
        .map(|(i, _)| i)
        .collect()
}

/// The last ten versions of the changelog, not the whole history.
fn recent_changes(text: &str) -> &str {
    let mut starts = text
        .match_indices("\n## [")
        .map(|(i, _)| i)
        .filter(|i| !text.get(*i..).is_some_and(|t| t.starts_with("\n## [Unreleased]")));
    let from = starts.next().unwrap_or(0);
    let to = starts.nth(9).unwrap_or(text.len());
    text.get(from..to).unwrap_or(text)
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

/// The back of a card that can be clicked; the chosen one has a colored edge.
fn card(ui: &egui::Ui, rect: Rect, hot: bool, chosen: Option<Color32>) {
    let t = theme::current(ui.ctx());
    let radius = crisol::style::get(ui.ctx()).container();
    let fill = match chosen {
        Some(color) => tint(color, 0.14),
        None if hot => t.hover,
        None => t.background,
    };
    ui.painter().rect_filled(rect, radius, fill);
    let edge = chosen.map_or(Stroke::new(1.0, t.border), |c| Stroke::new(2.0, c));
    ui.painter().rect_stroke(rect, radius, edge, egui::StrokeKind::Inside);
}

/// A name and a gray explanation under it, painted from `at`.
fn two_lines(ui: &egui::Ui, at: egui::Pos2, width: f32, name: &str, words: &str) {
    let t = theme::current(ui.ctx());
    let font = |points| crate::fonts::proportional(ui.ctx(), points);
    let name = ui.painter().layout(name.to_owned(), font(13.0), t.text, width);
    let under = at + vec2(0.0, name.size().y + 2.0);
    ui.painter().galley(at, name, t.text);
    let words = ui.painter().layout(words.to_owned(), font(11.5), t.text_muted, width);
    ui.painter().galley(under, words, t.text_muted);
}

/// The same around `top`, for the stops of the map.
fn centered_lines(ui: &egui::Ui, top: egui::Pos2, width: f32, name: &str, words: &str) {
    let t = theme::current(ui.ctx());
    let name = diagrams::centered(ui, name, 13.0, t.text, width);
    let under = top + vec2(0.0, name.size().y + 1.0);
    ui.painter().galley(top, name, t.text);
    let words = diagrams::centered(ui, words, 11.0, t.text_muted, width);
    ui.painter().galley(under, words, t.text_muted);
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
        assert_eq!(page_of("/explorer/views#grid"), Some(4));
        assert_eq!(page_of("/plugins/"), Some(PLUGINS));
        assert_eq!(PAGES[PLUGINS].0, "Plugins");
        assert_eq!(page_of("/plugins/writing"), None);
        let url = feedback_url("Ñu & más\nline");
        assert!(url.contains("title=%C3%91u%20%26%20m%C3%A1s&body="), "{url}");
        assert!(recent_changes(PAGES[WHATS_NEW].1).starts_with("\n## ["));
        assert!(recent_changes("# C\n\n## [Unreleased]\n\n## [2.0.0]\n").starts_with("\n## [2"));
        let many: String = (0..14).rev().map(|n| format!("\n## [{n}.0.0]\n")).collect();
        let shown = recent_changes(&many);
        assert_eq!(shown.matches("## [").count(), 10);
        assert!(shown.contains("[13.0.0]") && shown.contains("[4.0.0]"), "{shown}");
    }
}
