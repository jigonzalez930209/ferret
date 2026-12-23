//! The welcome, the guide, what is new, the shortcut sheet, feedback and one-time hints.
use ferret_core::i18n::{self, later, tr};
use ferret_core::trf;
use std::collections::BTreeMap;
use std::fmt::Write as _;

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::egui::{Color32, Rect, Sense, Stroke, pos2, vec2};
use crisol::theme;
use ferret_core::presets::Preset;
use ferret_core::settings::{Typing, ViewMode};
use ferret_plugins::Manifest;

use crate::app::{App, SettingsPage};
use crate::button::Button;
use crate::commands::{self, Command};
use crate::diagrams::{self, Group, hue, stop};
use crate::guide_text;
use crate::plugin_v2::permission_text;
use crate::sheet::{self, Sheet, choices, footer, note, scale, tile, tint};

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
        i18n::Language::English => english,
        i18n::Language::Spanish => page.checked_sub(1).and_then(|n| SPANISH.get(n).copied()).or(english),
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

/// The first versions of the changelog, not the whole history.
fn recent_changes(text: &str) -> &str {
    let mut starts = text
        .match_indices("\n## [")
        .map(|(i, _)| i)
        .filter(|i| !text.get(*i..).is_some_and(|t| t.starts_with("\n## [Unreleased]")));
    let from = starts.next().unwrap_or(0);
    let to = starts.nth(2).unwrap_or(text.len());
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

/// A shortcut as text, and what it does.
type Keys<'a> = (String, &'a str);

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

    fn ui_welcome(&mut self, ctx: &egui::Context) {
        let Some(step) = self.welcome_step else { return };
        let t = theme::current(ctx);
        let mut open = true;
        let mut next = Some(step);
        let steps = [
            ("palette", tr("Welcome to Ferret"), tr("Colors")),
            ("mouse-pointer-click", tr("What are you used to?"), tr("Habits")),
            ("star", tr("Size and places"), tr("Size")),
            ("keyboard", tr("Good to know"), tr("Keys")),
        ];
        let last = step + 1 == steps.len();
        let title = steps.get(step).map(|s| s.1).unwrap_or_default();
        let progress = trf!("Step {x} of {n}", x = step + 1, n = steps.len());
        let frame = Sheet::new(
            "ferret-welcome",
            if step == 0 {
                "logo"
            } else {
                steps.get(step).map_or("star", |s| s.0)
            },
            title,
        )
        .subtitle(&progress)
        .color(hue(&t, step))
        .width(720.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            if let Some(chosen) = app.welcome_route(ui, step, &steps.map(|s| (s.0, s.2))) {
                next = Some(chosen);
            }
            ui.add_space(6.0);
            let most = sheet::room(ui.ctx(), 420.0) - 80.0;
            egui::ScrollArea::vertical()
                .id_salt(("ferret-welcome-step", step))
                .max_height(most.max(100.0))
                .auto_shrink([false, true])
                .show(ui, |ui| match step {
                    0 => app.welcome_look(ui),
                    1 => app.welcome_habits(ui),
                    2 => app.welcome_size(ui),
                    _ => app.welcome_keys(ui),
                });
            footer(ui, |ui| {
                if !last && Button::new(tr("Skip")).variant(ButtonVariant::Ghost).show(ui).clicked() {
                    next = None;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let name = if last { tr("Start") } else { tr("Next") };
                    if Button::new(name).show(ui).clicked() {
                        next = (!last).then_some(step + 1);
                    }
                    let back = Button::new(tr("Back")).variant(ButtonVariant::Secondary);
                    if step > 0 && back.show(ui).clicked() {
                        next = Some(step - 1);
                    }
                });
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

    /// The steps as stops of a line: the ones behind are filled. Returns the one clicked.
    fn welcome_route(&mut self, ui: &mut egui::Ui, now: usize, steps: &[(&str, &str)]) -> Option<usize> {
        let t = theme::current(ui.ctx());
        let s = scale(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0 * s), Sense::hover());
        let step = rect.width() / steps.len().max(1) as f32;
        let y = rect.top() + 14.0 * s;
        let mut clicked = None;
        for (n, (icon, name)) in steps.iter().enumerate() {
            let color = hue(&t, n);
            let center = pos2(rect.left() + step * (n as f32 + 0.5), y);
            if n + 1 < steps.len() {
                let line = if n < now { color } else { t.border };
                ui.painter()
                    .hline(center.x..=center.x + step, y, Stroke::new(3.0, line));
            }
            let radius = 13.0 * s;
            let (fill, ink) = if n <= now {
                (color, t.surface)
            } else {
                (t.surface, t.text_muted)
            };
            ui.painter().circle_filled(center, radius, fill);
            let edge = if n <= now { color } else { t.border };
            ui.painter().circle_stroke(center, radius, Stroke::new(2.0, edge));
            let icon = if n < now { "check" } else { icon };
            self.icons.paint(ui, icon, center, 14.0 * s, ink);
            let font = crate::fonts::proportional(ui.ctx(), 11.5);
            let ink = if n == now { t.text } else { t.text_muted };
            let under = center + vec2(0.0, radius + 5.0);
            ui.painter().text(under, egui::Align2::CENTER_TOP, name, font, ink);
            let area = Rect::from_center_size(pos2(center.x, rect.center().y), vec2(step * 0.6, rect.height()));
            let r = ui.interact(area, ui.scope_id().with(("welcome-stop", n)), Sense::click());
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, n == now, *name));
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                clicked = Some(n);
            }
        }
        clicked
    }

    fn welcome_look(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        note(
            ui,
            tr("Choose how it looks. Everything can be changed later in Settings."),
        );
        ui.add_space(4.0);
        let custom = self.settings.theme.starts_with("custom:");
        let now = if self.theme.follow_system() {
            Some(None)
        } else {
            (!custom).then(|| Some(self.theme.requested()))
        };
        let options = [
            (None, tr("Like the system")),
            (Some(crisol::ThemeId::GithubLight), tr("Light")),
            (Some(crisol::ThemeId::GithubDark), tr("Dark")),
        ];
        match choices(ui, now, &options) {
            Some(None) => {
                self.theme.set_follow_system(&ctx, true);
                self.save_settings();
            }
            Some(Some(id)) => {
                self.theme.set_follow_system(&ctx, false);
                self.set_builtin_theme(&ctx, id);
            }
            None => {}
        }
        ui.add_space(6.0);
        let themes = self.custom_themes.clone();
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
    }

    /// Text, row height with a sample, and the folders to keep at hand.
    fn welcome_size(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Text"));
            let sizes = [(100, tr("Normal")), (125, tr("Large")), (150, tr("Very large"))];
            if let Some(percent) = choices(ui, Some(self.settings.text_size), &sizes) {
                self.set_text_size(&ctx, percent);
            }
            ui.add_space(14.0);
            ui.label(tr("Rows"));
            let now = self.settings.density.clone();
            let rows = [
                ("compact", tr("Compact")),
                ("default", tr("Cozy")),
                ("comfortable", tr("Spacious")),
            ];
            if let Some(id) = choices(ui, Some(now.as_str()), &rows) {
                self.settings.density = id.into();
                self.apply_appearance(&ctx);
                self.save_settings();
            }
        });
        ui.add_space(6.0);
        let row = (crate::chrome::ROW_HEIGHT * crate::chrome::density_factor(&ctx)).round();
        let sample = egui::Frame::new()
            .fill(t.background)
            .stroke(Stroke::new(1.0, t.border))
            .corner_radius(6);
        sample.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, (icon, name, size)) in [
                ("folder", tr("Holidays"), tr("12 items")),
                ("file-image", "beach.jpg", "2.1 MB"),
                ("file-text", "list.txt", "1 KB"),
            ]
            .into_iter()
            .enumerate()
            {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::hover());
                if i == 1 {
                    ui.painter().rect_filled(rect.shrink(2.0), 5.0, t.selection);
                }
                let y = rect.center().y;
                self.icons
                    .paint(ui, icon, pos2(rect.left() + 18.0, y), 16.0, hue(&t, i));
                let font = crate::fonts::proportional(ui.ctx(), 13.0);
                let left = pos2(rect.left() + 34.0, y);
                ui.painter()
                    .text(left, egui::Align2::LEFT_CENTER, name, font.clone(), t.text);
                let right = pos2(rect.right() - 12.0, y);
                ui.painter()
                    .text(right, egui::Align2::RIGHT_CENTER, size, font, t.text_muted);
            }
        });
        ui.add_space(10.0);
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
        let t = theme::current(&ctx);
        let s = scale(&ctx);
        note(ui, tr("Ferret can start out like the file manager you know:"));
        ui.add_space(4.0);
        let gap = 10.0;
        let size = vec2((ui.available_width() - gap) / 2.0, 92.0 * s);
        for pair in Preset::ALL.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for preset in pair {
                    let on = preset.diff(&self.settings).is_empty();
                    let (view, dense, n) = match preset {
                        Preset::Explorer => (ViewMode::List, false, 0),
                        Preset::Finder => (ViewMode::Columns, false, 3),
                        Preset::Gnome => (ViewMode::Grid, false, 1),
                        Preset::PowerUser => (ViewMode::List, true, 2),
                    };
                    let color = hue(&t, n);
                    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, preset.label()));
                    card(ui, rect, r.hovered() || r.has_focus(), on.then_some(color));
                    let picture = Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(96.0 * s, 72.0 * s));
                    diagrams::mini_view(ui, picture, view, dense, color);
                    let left = picture.right() + 12.0;
                    two_lines(
                        ui,
                        pos2(left, rect.top() + 14.0),
                        rect.right() - left - 10.0,
                        preset.label(),
                        preset.blurb(),
                    );
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        preset.apply(&mut self.settings);
                        self.apply_appearance(&ctx);
                        self.save_settings();
                        self.reload_all();
                    }
                }
            });
            ui.add_space(4.0);
        }
        ui.add_space(4.0);
        let mut single = self.settings.single_click;
        if ui
            .checkbox(&mut single, tr("Open files and folders with one click"))
            .changed()
        {
            self.settings.single_click = single;
            self.save_settings();
        }
    }

    fn welcome_keys(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        let s = scale(ui.ctx());
        for (n, (icon, keys, what)) in [
            ("eye", "Space", tr("shows what is inside the selected file")),
            ("undo-2", "Ctrl+Z", tr("takes back a move, copy, rename or deletion")),
            ("terminal", "Ctrl+K", tr("finds any command by its name")),
            ("columns-2", "F3", tr("splits the window into two folders")),
            ("keyboard", "?", tr("lists every shortcut")),
        ]
        .into_iter()
        .enumerate()
        {
            ui.horizontal(|ui| {
                let side = 32.0 * s;
                let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                tile(self, ui, rect, icon, hue(&t, n));
                ui.allocate_ui_with_layout(
                    vec2(76.0 * s, side),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(76.0 * s);
                        sheet::keycaps(ui, keys, t.text);
                    },
                );
                ui.label(what);
            });
        }
        ui.add_space(6.0);
        note(ui, tr("Help › Guide explains the rest. This tour is there too."));
    }

    fn ui_guide(&mut self, ctx: &egui::Context) {
        let Some(mut guide) = self.guide_open.take() else {
            return;
        };
        if guide.plugins.is_none() {
            guide.plugins = Some(plugin_pages(self));
        }
        let t = theme::current(ctx);
        let mut open = true;
        let mut run = None;
        let color = guide.page.map_or(t.accent, |p| hue(&t, guide.route_of(p)));
        let icon = guide.page.map_or("map", |p| guide.icon(p));
        let name = guide.page.map_or(tr("Choose where to go"), |p| {
            ROUTES.get(guide.route_of(p)).map_or("", |r| tr(r.0))
        });
        let frame = Sheet::new("ferret-guide", icon, tr("Guide"))
            .subtitle(name)
            .color(color)
            .width(980.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            let height = sheet::room(ui.ctx(), 540.0);
            let rail = (210.0 * scale(ui.ctx())).min(ui.available_width() * 0.36);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(rail);
                    app.guide_rail(ui, &mut guide, height);
                });
                let (line, _) = ui.allocate_exact_size(vec2(13.0, height), Sense::hover());
                ui.painter()
                    .vline(line.center().x, line.y_range(), Stroke::new(1.0, t.border));
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("ferret-guide-page", guide.page))
                        .max_height(height)
                        .min_scrolled_height(height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width() - 10.0);
                            match guide.page {
                                None => app.guide_map(ui, &mut guide),
                                Some(page) => run = app.guide_page(ui, &mut guide, page),
                            }
                        });
                });
            });
            let page = guide.page;
            footer(ui, |ui| match page {
                None => {
                    for (name, command) in [
                        (tr("Take the Tour"), Command::Welcome),
                        (tr("Keyboard Shortcuts…"), Command::CheatSheet),
                        (tr("Send Feedback…"), Command::Feedback),
                    ] {
                        let button = Button::new(name).variant(ButtonVariant::Secondary);
                        if button.show(ui).clicked() {
                            run = Some((command, None));
                        }
                    }
                }
                Some(page) => {
                    if let Some(p) = guide.neighbor(page, -1) {
                        let name = format!("←  {}", guide.title(p));
                        if Button::new(&name).variant(ButtonVariant::Secondary).show(ui).clicked() {
                            guide.page = Some(p);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(p) = guide.neighbor(page, 1) {
                            let name = format!("{}  →", guide.title(p));
                            if Button::new(&name).show(ui).clicked() {
                                guide.page = Some(p);
                            }
                        }
                    });
                }
            });
        });
        if let Some((command, page)) = run {
            if let Some(page) = page {
                self.settings_page = page;
            }
            self.handle(ctx, command);
        } else if open {
            self.guide_open = Some(guide);
        }
    }

    /// The search and the routes with their pages.
    fn guide_rail(&mut self, ui: &mut egui::Ui, guide: &mut Guide, height: f32) {
        let t = theme::current(ui.ctx());
        let s = scale(ui.ctx());
        let typed = ui.add(
            crate::fonts::field(&mut guide.query)
                .hint_text(tr("Search the guide"))
                .desired_width(f32::INFINITY),
        );
        ui.add_space(4.0);
        let found = guide.found();
        let searching = !guide.query.trim().is_empty();
        if typed.changed() && searching && !guide.page.is_some_and(|p| found.contains(&p)) {
            guide.page = found.first().copied().or(guide.page);
        }
        let used = ui.min_rect().height();
        egui::ScrollArea::vertical()
            .id_salt("ferret-guide-rail")
            .max_height((height - used).max(80.0))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if found.is_empty() {
                    note(ui, tr("Nothing found"));
                    ui.add_space(6.0);
                    if Button::new(tr("Clear Search"))
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .clicked()
                    {
                        guide.query.clear();
                    }
                    return;
                }
                if !searching && self.guide_row(ui, "map", tr("Map"), t.accent, guide.page.is_none(), None) {
                    guide.page = None;
                }
                for (r, (name, pages)) in guide.routes().into_iter().enumerate() {
                    let shown: Vec<usize> = pages.iter().copied().filter(|p| found.contains(p)).collect();
                    if shown.is_empty() {
                        continue;
                    }
                    let color = hue(&t, r);
                    ui.add_space(8.0);
                    let small = crate::fonts::size(ui.ctx(), 11.0);
                    ui.label(RichText::new(name).size(small).color(t.text_muted));
                    ui.add_space(2.0);
                    for (n, page) in shown.iter().enumerate() {
                        let title = guide.title(*page).to_owned();
                        let on = guide.page == Some(*page);
                        let ends = Some((n > 0, n + 1 < shown.len()));
                        if on && guide.revealed != guide.page {
                            guide.revealed = guide.page;
                            let row = vec2(ui.available_width(), 27.0 * s);
                            ui.scroll_to_rect(Rect::from_min_size(ui.cursor().min, row), None);
                        }
                        if self.guide_row(ui, "", &title, color, on, ends) {
                            guide.page = Some(*page);
                        }
                    }
                }
                ui.add_space(4.0 * s);
            });
    }

    /// A row of the rail: with `line`, a stop of a route that goes on up and down.
    fn guide_row(
        &mut self,
        ui: &mut egui::Ui,
        icon: &str,
        title: &str,
        color: Color32,
        on: bool,
        line: Option<(bool, bool)>,
    ) -> bool {
        let t = theme::current(ui.ctx());
        let s = scale(ui.ctx());
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 27.0 * s), Sense::click());
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, title));
        if on || r.hovered() || r.has_focus() {
            let fill = if on { tint(color, 0.2) } else { t.hover };
            ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), 6.0, fill);
        }
        let dot = pos2(rect.left() + 14.0, rect.center().y);
        if let Some((up, down)) = line {
            let top = if up { rect.top() } else { dot.y };
            let bottom = if down { rect.bottom() } else { dot.y };
            ui.painter().vline(dot.x, top..=bottom, Stroke::new(3.0, color));
            ui.painter().circle_filled(dot, 5.0, if on { color } else { t.surface });
            ui.painter().circle_stroke(dot, 5.0, Stroke::new(2.0, color));
        } else {
            self.icons.paint(ui, icon, dot, 15.0 * s, color);
        }
        let left = rect.left() + 30.0;
        let font = crate::fonts::proportional(ui.ctx(), 13.0);
        let text = crate::fonts::one_line(ui, title, font, t.text, rect.right() - left - 4.0);
        ui.painter()
            .galley(pos2(left, rect.center().y - text.size().y / 2.0), text, t.text);
        r.clicked()
    }

    /// The whole guide as a map of routes, every stop a page.
    fn guide_map(&mut self, ui: &mut egui::Ui, guide: &mut Guide) {
        let t = theme::current(ui.ctx());
        let s = scale(ui.ctx());
        let size = crate::fonts::size(ui.ctx(), 20.0);
        ui.label(RichText::new(tr("Where do you want to go?")).size(size).color(t.text));
        note(
            ui,
            tr("Each color is a route and each stop a page. Click one to go there."),
        );
        ui.add_space(8.0);
        let row = 122.0 * s;
        // A long route goes on in more rows.
        let routes = guide.routes();
        let rows: Vec<(usize, bool, &[usize])> = routes
            .iter()
            .enumerate()
            .flat_map(|(r, (_, pages))| pages.chunks(STOPS).enumerate().map(move |(n, c)| (r, n == 0, c)))
            .collect();
        let height = row * rows.len() as f32;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let trunk = rect.left() + 14.0;
        let start = trunk + 22.0;
        let step = (rect.right() - start) / STOPS as f32;
        let line = |row_n: usize| rect.top() + row * row_n as f32 + 44.0 * s;
        // The routes leave together and part one by one.
        for (n, (r, _, pages)) in rows.iter().enumerate().rev() {
            let color = hue(&t, *r);
            let x = trunk + 5.0 * (*r as f32 - 2.0);
            let y = line(n);
            let end = start + step * (pages.len() as f32 - 0.5);
            let bend = 10.0;
            let stroke = Stroke::new(4.0, color);
            if n > 0 {
                ui.painter().vline(x, line(0)..=y - bend, stroke);
                ui.painter().add(egui::epaint::QuadraticBezierShape::from_points_stroke(
                    [pos2(x, y - bend), pos2(x, y), pos2(x + bend, y)],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
            ui.painter().hline(x + if n > 0 { bend } else { 0.0 }..=end, y, stroke);
        }
        let hub = Rect::from_center_size(pos2(trunk, line(0)), vec2(30.0, 14.0));
        ui.painter().rect_filled(hub, 7.0, t.surface);
        ui.painter()
            .rect_stroke(hub, 7.0, Stroke::new(2.5, t.text), egui::StrokeKind::Inside);
        let mut chosen = None;
        for (row_n, (r, first, pages)) in rows.iter().enumerate() {
            let color = hue(&t, *r);
            let y = line(row_n);
            if *first && let Some((name, _)) = routes.get(*r) {
                let font = crate::fonts::proportional(ui.ctx(), 11.5);
                let label = ui.painter().layout_no_wrap((*name).to_owned(), font, t.text);
                let tag = Rect::from_min_size(pos2(start + 6.0, y - 42.0 * s), label.size() + vec2(16.0, 5.0));
                ui.painter().rect_filled(tag, 10.0, tint(color, 0.22));
                ui.painter().galley(tag.center() - label.size() / 2.0, label, t.text);
            }
            for (n, page) in pages.iter().enumerate() {
                let (title, icon, words) = (guide.title(*page), guide.icon(*page), guide.words(*page));
                let left = start + step * n as f32;
                let area = Rect::from_min_size(pos2(left, y - 17.0 * s), vec2(step, 92.0 * s)).shrink2(vec2(3.0, 0.0));
                let response = ui.interact(area, ui.scope_id().with(("guide-stop", *page)), Sense::click());
                let spoken = format!("{title}: {words}");
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &spoken));
                let hot = response.hovered() || response.has_focus();
                if hot {
                    let under = Rect::from_min_max(pos2(area.left(), y + 16.0 * s), area.max);
                    ui.painter().rect_filled(under, 6.0, t.hover);
                }
                let center = pos2(left + step * 0.5, y);
                let radius = if hot { 17.0 } else { 15.0 } * s;
                ui.painter()
                    .circle_filled(center, radius, if hot { color } else { t.surface });
                ui.painter().circle_stroke(center, radius, Stroke::new(3.0, color));
                let ink = if hot { t.surface } else { color };
                self.icons.paint(ui, icon, center, 15.0 * s, ink);
                // Without room for the explanation, the name is enough.
                let words = if step < 104.0 * s { "" } else { words };
                centered_lines(ui, center + vec2(0.0, 21.0 * s), step - 8.0, title, words);
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    chosen = Some(*page);
                }
            }
        }
        guide.page = chosen.or(guide.page);
    }

    /// A page: its title, what to try, a drawing and the text.
    fn guide_page(
        &mut self,
        ui: &mut egui::Ui,
        guide: &mut Guide,
        page: usize,
    ) -> Option<(Command, Option<SettingsPage>)> {
        let t = theme::current(ui.ctx());
        let color = hue(&t, guide.route_of(page));
        if page >= PAGES.len() {
            return self.guide_plugin(ui, guide, page, color);
        }
        let body = page_text(page)?;
        let body = if page == WHATS_NEW { recent_changes(body) } else { body };
        let mut run = None;
        let blocks = guide_text::blocks(body);
        // The title goes over the drawing, the rest under it.
        let title = matches!(blocks.first(), Some(guide_text::Block::Heading(1, _)));
        let (top, rest) = blocks.split_at(usize::from(title));
        guide_text::show(ui, top, color);
        if page != WHATS_NEW {
            diagrams::page(self, ui, page);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Try it:")).color(t.text_muted));
                for (name, command, settings) in to_try(page) {
                    let button = Button::new(name).variant(ButtonVariant::Secondary).size(Size::Sm);
                    if button.show(ui).clicked() {
                        run = Some((command, settings));
                    }
                }
            });
            ui.add_space(8.0);
        }
        let link = guide_text::show(ui, rest, color);
        self.follow(guide, link);
        run
    }

    /// A link of a page: another page, or one of the web.
    fn follow(&mut self, guide: &mut Guide, address: Option<String>) {
        let Some(address) = address else { return };
        if let Some(page) = page_of(&address) {
            guide.page = Some(page);
        } else if address.starts_with('/') {
            self.open_page(&format!("https://jigonzalez930209.github.io/ferret{address}"));
        } else if address.starts_with("https://") || address.starts_with("http://") {
            // Nothing else: the help of a plugin could name a program.
            self.open_page(&address);
        }
    }

    /// The page of an installed plugin: what it adds, its state and its help.
    fn guide_plugin(
        &mut self,
        ui: &mut egui::Ui,
        guide: &mut Guide,
        page: usize,
        color: Color32,
    ) -> Option<(Command, Option<SettingsPage>)> {
        let Some(shown) = guide.plugin(page) else {
            guide.page = Some(PLUGINS);
            return None;
        };
        let manifest = self
            .plugins
            .iter()
            .find(|p| p.manifest.id == shown.id)?
            .manifest
            .clone();
        let blocks = guide_text::blocks(&shown.text);
        let icon = shown.icon;
        let title = guide_text::Block::Heading(1, manifest.name.clone());
        guide_text::show(ui, &[title], color);
        diagrams::plugin(self, ui, icon, &manifest);
        ui.add_space(4.0);
        let mut run = None;
        let on = self.settings.enabled_plugins.contains(&manifest.id);
        ui.horizontal_wrapped(|ui| {
            let t = theme::current(ui.ctx());
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            let light = if on { t.success } else { t.text_muted };
            ui.painter().circle_filled(dot.center(), 4.0, light);
            ui.label(if on { tr("Switched on") } else { tr("Switched off") });
            ui.label(RichText::new(trf!("Version v{x}", x = manifest.version)).color(t.text_muted));
            ui.add_space(6.0);
            let switch = Button::new(if on { tr("Switch Off") } else { tr("Switch On") })
                .variant(if on {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Primary
                })
                .size(Size::Sm);
            if switch.show(ui).clicked() {
                if on {
                    self.settings.enabled_plugins.retain(|id| *id != manifest.id);
                } else {
                    self.settings.enabled_plugins.push(manifest.id.clone());
                }
                self.save_settings();
            }
            let settings = Button::new(tr("Installed Plugins"))
                .variant(ButtonVariant::Secondary)
                .size(Size::Sm);
            if settings.show(ui).clicked() {
                self.plugin_catalog.tab = crate::plugins::PluginTab::Installed;
                run = Some((Command::Settings, Some(SettingsPage::Plugins)));
            }
        });
        ui.add_space(8.0);
        // Its name is already over the drawing.
        let own_title = matches!(blocks.first(), Some(guide_text::Block::Heading(1, _)));
        let link = guide_text::show(ui, blocks.get(usize::from(own_title)..).unwrap_or_default(), color);
        self.follow(guide, link);
        run
    }

    fn open_page(&mut self, url: &str) {
        if let Err(e) = open::that_detached(url) {
            self.toasts.error(trf!("Cannot open the browser: {e}", e = e));
        }
    }

    /// The shortcuts in use now, with the user's own keys.
    fn ui_cheat_sheet(&mut self, ctx: &egui::Context) {
        if !self.cheat_sheet_open {
            return;
        }
        let mut open = true;
        let mut customize = false;
        let overrides = self.settings.keybindings.clone();
        let kept = egui::Id::unique("ferret-cheat-sheet-state");
        let (mut query, mut held) = ctx
            .data(|d| d.get_temp::<(String, egui::Modifiers)>(kept))
            .unwrap_or((String::new(), egui::Modifiers::COMMAND));
        let frame = Sheet::new("ferret-cheat-sheet", "keyboard", tr("Keyboard Shortcuts"))
            .subtitle(tr("Each color is a group. Point at a key to see what it does."))
            .width(960.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            use egui::Modifiers as M;
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    crate::fonts::field(&mut query)
                        .hint_text(tr("Search a shortcut"))
                        .desired_width(240.0),
                );
                ui.add_space(8.0);
                let options = [
                    (M::NONE, tr("Alone")),
                    (M::COMMAND, "Ctrl"),
                    (M::COMMAND | M::SHIFT, "Ctrl + Shift"),
                    (M::ALT, "Alt"),
                    (M::SHIFT, "Shift"),
                ];
                if let Some(chosen) = choices(ui, Some(held), &options) {
                    held = chosen;
                }
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(sheet::room(ui.ctx(), 560.0) - 40.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width() - 8.0);
                    if query.trim().is_empty() {
                        diagrams::keyboard(ui, held, &overrides);
                        ui.add_space(6.0);
                    }
                    app.shortcut_groups(ui, &query, &overrides);
                });
            footer(ui, |ui| {
                customize = Button::new(tr("Change Shortcuts…"))
                    .variant(ButtonVariant::Secondary)
                    .show(ui)
                    .clicked();
            });
        });
        open &= !customize;
        ctx.data_mut(|d| {
            if open {
                d.insert_temp(kept, (query, held));
            } else {
                d.remove::<(String, egui::Modifiers)>(kept);
            }
        });
        if customize {
            self.settings_page = SettingsPage::Shortcuts;
            self.settings_open = true;
        }
        self.cheat_sheet_open = open;
    }

    /// A card for each group with its shortcuts, in as many columns as fit.
    fn shortcut_groups(&mut self, ui: &mut egui::Ui, query: &str, overrides: &BTreeMap<String, String>) {
        let t = theme::current(ui.ctx());
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let wanted = |keys: &str, name: &str| {
            let text = format!("{keys} {name}").to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        let all = commands::bindings();
        let mut cards: Vec<(&str, &str, Color32, Vec<Keys<'_>>)> = Vec::new();
        for group in Group::ALL {
            let rows: Vec<_> = all
                .iter()
                .filter(|b| !b.alias && Group::of(b.id) == group)
                .map(|b| {
                    let (mods, key) = commands::effective(b, overrides);
                    (commands::format_shortcut(mods, key), b.label)
                })
                .filter(|(keys, name)| wanted(keys, name))
                .collect();
            cards.push((group.name(), group.icon(), group.color(&t), rows));
        }
        let typing = self.settings.typing;
        let chords: Vec<(String, &str)> = match typing {
            Typing::Shortcuts | Typing::Vim => crate::typing::sheet(typing == Typing::Vim),
            Typing::Select | Typing::Filter => Vec::new(),
        };
        let chords: Vec<_> = chords.into_iter().filter(|(k, n)| wanted(k, n)).collect();
        cards.push((tr("One key after the other"), "keyboard", t.text_muted, chords));
        cards.retain(|c| !c.3.is_empty());
        if cards.is_empty() {
            note(ui, tr("Nothing found"));
        }
        let columns = ((ui.available_width() / (290.0 * scale(ui.ctx()))) as usize).clamp(1, 3);
        // Each card goes to the shortest column.
        let mut sides: Vec<(usize, Vec<_>)> = (0..columns).map(|_| (0, Vec::new())).collect();
        for card in cards {
            if let Some(side) = sides.iter_mut().min_by_key(|s| s.0) {
                side.0 += card.3.len() + 3;
                side.1.push(card);
            }
        }
        ui.columns(columns, |cols| {
            for (ui, (_, cards)) in cols.iter_mut().zip(sides) {
                for (name, icon, color, rows) in cards {
                    self.shortcut_card(ui, name, icon, color, &rows);
                    ui.add_space(4.0);
                }
            }
        });
        let how = match typing {
            Typing::Select => tr("Typing a name selects it"),
            Typing::Filter => tr("Typing filters the folder"),
            Typing::Shortcuts | Typing::Vim => return,
        };
        note(ui, how);
    }

    fn shortcut_card(&mut self, ui: &mut egui::Ui, name: &str, icon: &str, color: Color32, rows: &[Keys<'_>]) {
        let t = theme::current(ui.ctx());
        let s = scale(ui.ctx());
        egui::Frame::new()
            .fill(t.background)
            .stroke(Stroke::new(1.0, t.border))
            .corner_radius(crisol::style::get(ui.ctx()).container())
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(22.0 * s, 22.0 * s), Sense::hover());
                    tile(self, ui, rect, icon, color);
                    ui.label(RichText::new(name).color(t.text));
                });
                ui.add_space(2.0);
                for (keys, label) in rows {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            sheet::keycaps(ui, keys, t.text);
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                let size = crate::fonts::size(ui.ctx(), 12.5);
                                ui.add(egui::Label::new(RichText::new(*label).size(size)).truncate());
                            });
                        });
                    });
                }
            });
    }

    fn ui_feedback(&mut self, ctx: &egui::Context) {
        let Some(mut text) = self.feedback.take() else { return };
        let t = theme::current(ctx);
        let mut open = true;
        let mut send = false;
        let frame = Sheet::new("ferret-feedback", "message-square", tr("Send Feedback"))
            .subtitle(tr("A problem, an idea or a question"))
            .color(hue(&t, 1))
            .width(620.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            diagrams::flow(
                app,
                ui,
                &[
                    stop("pencil", tr("Write it here"), tr("It stays on this computer")),
                    stop("globe", tr("Read it in the browser"), tr("As a GitHub issue")),
                    stop("send", tr("Publish it there"), tr("Everyone can read it")),
                ],
            );
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::multiline(&mut text)
                    .hint_text(tr("What happened, or what would you like?"))
                    .desired_rows(7)
                    .desired_width(f32::INFINITY),
            );
            note(
                ui,
                tr(
                    "Opens a GitHub issue in your browser with this text and your version of Ferret and system. \
                     Nothing is sent until you publish it there, and issues are public.",
                ),
            );
            footer(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    send = Button::new(tr("Open in Browser"))
                        .enabled(!text.trim().is_empty())
                        .show(ui)
                        .clicked();
                });
            });
        });
        if send {
            self.open_page(&feedback_url(text.trim()));
        } else if open {
            self.feedback = Some(text);
        }
    }

    fn ui_diagnostics(&mut self, ctx: &egui::Context) {
        let Some(mut report) = self.diagnostics.take() else {
            return;
        };
        let t = theme::current(ctx);
        let mut open = true;
        let (mut save, mut copy) = (false, false);
        let frame = Sheet::new("ferret-diagnostics", "stethoscope", tr("Diagnostic Report"))
            .subtitle(tr("Helps to find a problem"))
            .color(hue(&t, 2))
            .width(760.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            egui::Frame::new()
                .fill(tint(t.success, 0.14))
                .corner_radius(6)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        app.icons.paint(ui, "shield-check", rect.center(), 17.0, t.success);
                        let text = tr("It is not sent anywhere: read it, then save or copy it for an issue.");
                        ui.add(egui::Label::new(text).wrap());
                    });
                });
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(sheet::room(ui.ctx(), 440.0) - 60.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut report)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY),
                    );
                });
            footer(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    save = Button::new(tr("Save to Downloads")).show(ui).clicked();
                    copy = Button::new(tr("Copy"))
                        .variant(ButtonVariant::Secondary)
                        .show(ui)
                        .clicked();
                });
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

    pub(crate) fn ui_about(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let t = theme::current(ctx);
        let mut open = true;
        let mut run = None;
        let version = trf!("Version v{x}", x = env!("CARGO_PKG_VERSION"));
        let frame = Sheet::new("ferret-about", "logo", tr("About Ferret"))
            .subtitle(&version)
            .width(460.0);
        self.sheet(ctx, frame, &mut open, |app, ui| {
            ui.add(
                egui::Label::new(tr(
                    "A fast, native file explorer for Linux, Windows and macOS, written in Rust.",
                ))
                .wrap(),
            );
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for (n, (icon, name, words)) in [
                ("book-open", tr("Guide"), tr("How everything works, inside Ferret")),
                ("sparkles", tr("What's new"), tr("What changed in the last versions")),
                ("globe", tr("Documentation"), "jigonzalez930209.github.io/ferret"),
                ("code", tr("GitHub Repository"), "github.com/jigonzalez930209/ferret"),
            ]
            .into_iter()
            .enumerate()
            {
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 46.0 * scale(ui.ctx())), Sense::click());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, name));
                if r.hovered() || r.has_focus() {
                    ui.painter().rect_filled(rect, 6.0, t.hover);
                }
                let side = 30.0 * scale(ui.ctx());
                let at = pos2(rect.left() + 6.0 + side / 2.0, rect.center().y);
                tile(app, ui, Rect::from_center_size(at, vec2(side, side)), icon, hue(&t, n));
                let left = at.x + side / 2.0 + 12.0;
                two_lines(ui, pos2(left, rect.top() + 6.0), rect.right() - left, name, words);
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    match n {
                        0 => run = Some(Command::Guide),
                        1 => run = Some(Command::WhatsNew),
                        _ => app.open_page(&format!("https://{words}")),
                    }
                }
            }
            footer(ui, |ui| {
                if Button::new(tr("Check for Updates…"))
                    .variant(ButtonVariant::Secondary)
                    .show(ui)
                    .clicked()
                {
                    run = Some(Command::CheckUpdates);
                }
            });
        });
        self.about_open = open && run.is_none();
        if let Some(command) = run {
            self.handle(ctx, command);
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
        assert_eq!(page_of("/explorer/views#grid"), Some(4));
        assert_eq!(page_of("/plugins/"), Some(PLUGINS));
        assert_eq!(PAGES[PLUGINS].0, "Plugins");
        assert_eq!(page_of("/plugins/writing"), None);
        let url = feedback_url("Ñu & más\nline");
        assert!(url.contains("title=%C3%91u%20%26%20m%C3%A1s&body="), "{url}");
        assert!(recent_changes(PAGES[WHATS_NEW].1).starts_with("\n## ["));
        assert!(recent_changes("# C\n\n## [Unreleased]\n\n## [2.0.0]\n").starts_with("\n## [2"));
    }
}
