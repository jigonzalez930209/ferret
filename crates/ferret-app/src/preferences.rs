//! Settings about behavior, the search across the settings pages, the toolbar editor,
//! layouts, icons of sidebar folders, and taking the settings to another computer.
use ferret_core::i18n::{later, tr, tr_any};
use ferret_core::trf;
use std::path::Path;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText, Sense, vec2};
use crisol::theme;
use ferret_core::settings::{Bundle, NewTab, Settings, TabGroup, Typing, Workspace};

use crate::app::{App, Prompt, PromptKind, SettingsPage};
use crate::button::Button;
use crate::commands::{self, Command};
use crate::settings_ui::switch_grid;

/// Whether this system has the setting of that name: not all can do all.
pub fn offered(label: &str) -> bool {
    match label {
        "Open Folders with Ferret" => ferret_core::default_manager::CAN,
        "Open and Save Files with Ferret" => ferret_core::default_manager::CAN_TAKE_FILE_WINDOW,
        _ => true,
    }
}

/// What the settings search knows: page, name as shown, and whether it is only in the
/// complete settings.
pub const INDEX: [(SettingsPage, &str, bool); 76] = {
    use SettingsPage::{Appearance as A, Behavior as B, Copy as C, General as G, Shortcuts as S};
    [
        (A, later("Follow the system light / dark mode"), false),
        (A, later("Reduce motion"), false),
        (A, later("Large text and touch"), false),
        (A, later("Built-in themes"), false),
        (A, later("Custom themes"), true),
        (A, later("Opacity of the window"), false),
        (A, later("Family of icons"), false),
        (B, later("Open Folders with Ferret"), false),
        (B, later("Open and Save Files with Ferret"), false),
        (A, later("Corners"), true),
        (A, later("Card corners"), true),
        (A, later("Flat (no shadows)"), true),
        (A, later("Accent and density"), false),
        (A, later("Text size"), false),
        (A, later("Interface scale"), false),
        (A, later("Light by day, dark by night"), false),
        (A, later("Accent color of the desktop"), false),
        (A, later("Text size by area"), true),
        (A, later("Fonts"), true),
        (A, later("Interface font"), true),
        (A, later("Fixed-width font"), true),
        (A, later("File icons"), true),
        (A, later("Plain icons in one color"), true),
        (A, later("Filled icons"), true),
        (B, later("Show what is in a folder under the mouse"), false),
        (B, later("Offer the drawer while files are dragged"), false),
        (B, later("Files under headings"), false),
        (B, later("Open folders when files are held over them"), false),
        (B, later("A new tab opens"), false),
        (B, later("Starred folders, recent files and tabs in My PC"), false),
        (B, later("Phones paired with KDE Connect"), false),
        (G, later("Instant search"), true),
        (B, later("Open with one click"), false),
        (B, later("Folders open inside the list"), false),
        (B, later("Folders before files"), false),
        (B, later("Open sound, video and pictures in Ferret"), false),
        (B, later("Typing on the list"), false),
        (B, later("Backspace goes back"), true),
        (B, later("Remember recent files and folders"), false),
        (B, later("Terminal"), false),
        (B, later("Two fingers on the touchpad: back and forward"), false),
        (B, later("Show tips"), false),
        (B, later("Selection summary over the files"), true),
        (B, later("Move both folders of a split together"), true),
        (B, later("Search skips files ignored by Git"), true),
        (B, later("Tell when a drive is connected"), true),
        (S, later("Keyboard Shortcuts"), false),
        (S, later("Shortcut style"), false),
        (C, later("Copy Engine"), false),
        (G, later("Language"), false),
        (G, later("Behavior preset"), false),
        (G, later("Toolbar"), true),
        (G, later("Right-click menu"), true),
        (G, later("Status bar"), true),
        (G, later("Item count"), true),
        (G, later("Selection size"), true),
        (G, later("Free space"), true),
        (G, later("Clipboard"), true),
        (G, later("Transfer progress"), true),
        (G, later("Shortcut hints"), true),
        (G, later("Sidebar sections"), true),
        (G, later("Starred"), true),
        (G, later("Devices"), true),
        (G, later("Frequent folders"), true),
        (G, later("Layouts"), true),
        (G, later("Show hidden files"), false),
        (G, later("Alternate row shading in List view"), true),
        (G, later("Row dividers in List view"), true),
        (G, later("Show the previewer"), false),
        (G, later("Default view"), false),
        (G, later("Default order"), false),
        (G, later("Order direction"), false),
        (G, later("Updates"), false),
        (G, later("Enable update checks"), false),
        (G, later("Export and import"), false),
        (G, later("Start over"), false),
    ]
};

fn find_id() -> egui::Id {
    egui::Id::unique("ferret-settings-find")
}

/// Marks the setting the search went to: scrolls to it and lights it for a moment.
pub(crate) fn spotlight(ui: &egui::Ui, response: &egui::Response, label: &str) {
    let ctx = ui.ctx();
    let Some((wanted, since)) = ctx.data(|d| d.get_temp::<(String, f64)>(find_id())) else {
        return;
    };
    if wanted != label && tr_any(&wanted) != label {
        return;
    }
    let now = ctx.input(|i| i.time);
    let since = if since == 0.0 {
        response.scroll_to_me(Some(egui::Align::Center));
        ctx.data_mut(|d| d.insert_temp(find_id(), (wanted, now)));
        now
    } else {
        since
    };
    let left = 1.0 - ((now - since) / 2.5) as f32;
    if left <= 0.0 {
        ctx.data_mut(|d| d.remove::<(String, f64)>(find_id()));
        return;
    }
    let t = theme::current(ctx);
    ui.painter().rect_stroke(
        response.rect.expand(4.0),
        6.0,
        egui::Stroke::new(2.0, t.accent.gamma_multiply(left)),
        egui::StrokeKind::Outside,
    );
    ctx.request_repaint();
}

/// A muted heading the search can go to.
pub(crate) fn heading(ui: &mut egui::Ui, label: &str) {
    let r = Label::new(label).size(Size::Sm).tone(Tone::Muted).show(ui);
    spotlight(ui, &r, label);
}

/// A setting with its name, what it does, and its control at the right.
pub(crate) fn setting<R>(ui: &mut egui::Ui, name: &str, help: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let t = theme::current(ui.ctx());
    let control = 240.0_f32.min(ui.available_width() * 0.45);
    let row = ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - control - ui.spacing().item_spacing.x).max(80.0));
            ui.label(name);
            if !help.is_empty() {
                let small = crate::fonts::size(ui.ctx(), 11.5);
                ui.label(RichText::new(help).size(small).color(t.text_muted));
            }
        });
        add(ui)
    });
    spotlight(ui, &row.response, name);
    ui.add_space(6.0);
    row.inner
}

/// A long part of a page, folded under its title. It opens when the search leads to it.
pub(crate) fn folded(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    let wanted = ui.ctx().data(|d| d.get_temp::<(String, f64)>(find_id()));
    let led_here = wanted.is_some_and(|(label, _)| label == title || tr_any(&label) == title);
    let shown = egui::CollapsingHeader::new(RichText::new(title).strong())
        .open(led_here.then_some(true))
        .show_unindented(ui, add);
    spotlight(ui, &shown.header_response, title);
}

/// `Select` with its name kept for the search.
fn select<T: PartialEq + Clone + Copy>(ui: &mut egui::Ui, label: &str, value: &mut T, options: &[(T, String)]) -> bool {
    let r = ui.scope(|ui| Select::new(label, value, options).width(260.0).show(ui));
    spotlight(ui, &r.response, label);
    r.inner
}

impl App {
    /// Opens the page of a setting and marks it.
    pub(crate) fn find_setting(&mut self, ctx: &egui::Context, page: SettingsPage, label: &str) {
        self.settings_page = page;
        self.settings_open = true;
        ctx.data_mut(|d| d.insert_temp(find_id(), (label.to_owned(), 0.0f64)));
    }

    /// The search box over the pages and, while it has text, what it finds. True when
    /// the results take the place of the page.
    pub(crate) fn settings_search(&mut self, ui: &mut egui::Ui, opens: bool) -> bool {
        let id = egui::Id::unique("ferret-settings-query");
        let mut query: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        ui.horizontal(|ui| {
            let field = ui.add(
                crate::fonts::field(&mut query)
                    .hint_text(tr("Search settings"))
                    .desired_width(230.0),
            );
            if opens {
                field.request_focus();
            }
            if switch_grid(ui, &mut [(&mut self.settings.advanced_settings, tr("All settings"))]) {
                self.save_settings();
            }
        });
        ui.add_space(6.0);
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut go = None;
        if !words.is_empty() {
            let list = egui::ScrollArea::vertical().id_salt("ferret-settings-found");
            list.auto_shrink(false).show(ui, |ui| {
                let mut any = false;
                for (page, label, advanced) in INDEX {
                    let text = format!("{label} {}", tr(label)).to_lowercase();
                    if offered(label) && words.iter().all(|w| text.contains(w)) {
                        any = true;
                        if ui.selectable_label(false, tr(label)).clicked() {
                            go = Some((page, label, advanced));
                        }
                    }
                }
                if !any {
                    ui.label(tr("No setting with that name."));
                }
            });
        }
        if let Some((page, label, advanced)) = go {
            if advanced {
                self.settings.advanced_settings = true;
                self.save_settings();
            }
            query.clear();
            let ctx = ui.ctx().clone();
            self.find_setting(&ctx, page, label);
        }
        let busy = !query.trim().is_empty();
        ui.data_mut(|d| d.insert_temp(id, query));
        busy
    }

    /// What was changed on a page, and the way back: one by one or all of it.
    pub(crate) fn changed_section(&mut self, ui: &mut egui::Ui, page: SettingsPage) {
        let keys = page_keys(page);
        let changed = self.settings.changed(keys);
        if changed.is_empty() {
            return;
        }
        ui.add_space(12.0);
        let mut back = Vec::new();
        egui::CollapsingHeader::new(trf!("Changed on this page ({n})", n = changed.len()))
            .id_salt("ferret-changed")
            .show(ui, |ui| {
                for key in &changed {
                    ui.horizontal(|ui| {
                        let name = readable(key);
                        let button = ui.small_button(tr("Reset"));
                        button.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, trf!("Reset {name}", name = name))
                        });
                        if button.clicked() {
                            back.push(*key);
                        }
                        ui.label(name);
                    });
                }
                if ui.button(tr("Reset This Page")).clicked() {
                    back.clone_from(&changed);
                }
            });
        if !back.is_empty() {
            let ctx = ui.ctx().clone();
            let settings = self.settings.with_defaults(&back);
            self.adopt_settings(&ctx, settings);
        }
    }

    pub(crate) fn page_behavior(&mut self, ui: &mut egui::Ui) {
        Label::new(tr("Behavior")).strong().show(ui);
        ui.add_space(6.0);
        let all = self.settings.advanced_settings;
        let mut changed = false;
        heading(ui, tr("Files"));
        let first = self.settings.folders_first;
        changed |= switch_grid(
            ui,
            &mut [
                (&mut self.settings.single_click, tr("Open with one click")),
                (&mut self.settings.unfold_folders, tr("Folders open inside the list")),
                (&mut self.settings.folders_first, tr("Folders before files")),
                (
                    &mut self.settings.open_media_here,
                    tr("Open sound, video and pictures in Ferret"),
                ),
                (
                    &mut self.settings.drawer_on_drag,
                    tr("Offer the drawer while files are dragged"),
                ),
                (
                    &mut self.settings.peek_folders,
                    tr("Show what is in a folder under the mouse"),
                ),
                (
                    &mut self.settings.home_extras,
                    tr("Starred folders, recent files and tabs in My PC"),
                ),
                (&mut self.settings.phones, tr("Phones paired with KDE Connect")),
                (
                    &mut self.settings.swipe_back,
                    tr("Two fingers on the touchpad: back and forward"),
                ),
            ],
        );
        if ferret_core::default_manager::CAN {
            let label = tr("Open Folders with Ferret");
            ui.horizontal_wrapped(|ui| {
                let take = ui.button(label);
                spotlight(ui, &take, label);
                if take.clicked() {
                    self.handle(&ui.ctx().clone(), Command::MakeDefaultManager);
                }
                if ui.button(tr("Give Folders Back to the System")).clicked() {
                    self.handle(&ui.ctx().clone(), Command::GiveBackFolders);
                }
            });
        }
        if ferret_core::default_manager::CAN_TAKE_FILE_WINDOW {
            let label = tr("Open and Save Files with Ferret");
            ui.horizontal_wrapped(|ui| {
                let take = ui.button(label).on_hover_text(tr(
                    "The window of other programs to open and save, in those that ask the desktop for it",
                ));
                spotlight(ui, &take, label);
                if take.clicked() {
                    self.handle(&ui.ctx().clone(), Command::TakeFileWindow(true));
                }
                if ui.button(tr("Give Open and Save Back")).clicked() {
                    self.handle(&ui.ctx().clone(), Command::TakeFileWindow(false));
                }
            });
        }
        ui.add_space(8.0);
        // The first time it looks for them in the disk.
        let here = ferret_core::worker::soon(ferret_core::terminals::installed).unwrap_or_default();
        let mut ids = vec![""];
        let mut names = vec![tr("The first one found")];
        for terminal in here {
            ids.push(terminal.id);
            names.push(terminal.name);
        }
        let chosen = self.settings.terminal.clone();
        if !ids.contains(&chosen.as_str()) {
            // Chosen in another computer: it is kept.
            ids.push(&chosen);
            names.push(&chosen);
        }
        let options: Vec<(usize, String)> = names.iter().map(|n| (*n).to_owned()).enumerate().collect();
        let mut at = ids.iter().position(|id| *id == chosen).unwrap_or(0);
        ui.label(tr("Terminal"));
        if select(ui, tr("Terminal"), &mut at, &options)
            && let Some(id) = ids.get(at)
        {
            self.settings.terminal = (*id).to_owned();
            changed = true;
        }
        ui.add_space(8.0);
        let places = [
            (NewTab::Same, tr("The folder in front").to_owned()),
            (NewTab::Home, tr("Home").to_owned()),
            (NewTab::MyPc, tr("My PC").to_owned()),
        ];
        let label = tr("A new tab opens");
        ui.label(label);
        changed |= select(ui, label, &mut self.settings.new_tab, &places);
        ui.add_space(8.0);
        let groups = ferret_core::group::GroupBy::ALL.map(|by| (by, by.label().to_owned()));
        let label = tr("Files under headings");
        ui.label(label);
        changed |= select(ui, label, &mut self.settings.group_by, &groups);
        ui.add_space(8.0);
        let waits = [
            (0u16, tr("Never").to_owned()),
            (250, tr("At once").to_owned()),
            (500, tr("After a moment").to_owned()),
            (1000, tr("After a second").to_owned()),
        ];
        let spring = tr("Open folders when files are held over them");
        ui.label(spring);
        changed |= select(ui, spring, &mut self.settings.spring_ms, &waits);
        if first != self.settings.folders_first {
            self.resort_all();
        }
        ui.add_space(8.0);
        let typing = [
            (Typing::Select, tr("Select the name that starts with it").to_owned()),
            (Typing::Filter, tr("Filter the folder").to_owned()),
            (Typing::Shortcuts, tr("Two-key shortcuts (g h: home)").to_owned()),
            (Typing::Vim, tr("Vim keys").to_owned()),
        ];
        ui.label(tr("Typing on the list"));
        changed |= select(ui, tr("Typing on the list"), &mut self.settings.typing, &typing);
        ui.add_space(8.0);
        if all {
            changed |= switch_grid(
                ui,
                &mut [
                    (&mut self.settings.backspace_back, tr("Backspace goes back")),
                    (
                        &mut self.settings.selection_chip,
                        tr("Selection summary over the files"),
                    ),
                    (
                        &mut self.settings.sync_panes,
                        tr("Move both folders of a split together"),
                    ),
                    (
                        &mut self.settings.search_gitignore,
                        tr("Search skips files ignored by Git"),
                    ),
                    (&mut self.settings.notify_devices, tr("Tell when a drive is connected")),
                ],
            );
            ui.add_space(8.0);
        }
        heading(ui, tr("Privacy and help"));
        changed |= switch_grid(
            ui,
            &mut [
                (
                    &mut self.settings.track_history,
                    tr("Remember recent files and folders"),
                ),
                (&mut self.settings.show_tips, tr("Show tips")),
            ],
        );
        ui.horizontal_wrapped(|ui| {
            if Button::new(tr("Clear Recent Files and Folders"))
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
            {
                self.clear_history();
            }
            if Button::new(tr("Show Tips Again"))
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
            {
                self.settings.seen_tips.clear();
                self.settings.show_tips = true;
                changed = true;
            }
        });
        if changed {
            self.save_settings();
        }
    }

    /// The toolbar in order: drag a row or use the arrows, and switch items on and off.
    pub(crate) fn toolbar_editor(&mut self, ui: &mut egui::Ui) -> bool {
        let t = theme::current(ui.ctx());
        let items = self.settings.toolbar_items();
        let n = items.len();
        let mut moved = None;
        let mut set = None;
        for (i, (id, name, shown)) in items.into_iter().enumerate() {
            let row = ui.horizontal(|ui| {
                let grip = ui.dnd_drag_source(egui::Id::unique(("ferret-toolbar-row", id)), i, |ui| {
                    ui.label(RichText::new("⠿").color(t.text_muted));
                });
                let grip = grip.response.on_hover_cursor(egui::CursorIcon::Grab);
                // The arrows of the row do the same without the mouse, and these too.
                let called = trf!("Move {name}", name = name);
                grip.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &called));
                if let Some(keys) = crate::states::moves(ui, &grip) {
                    if keys.by.y < 0.0 && i > 0 {
                        moved = Some((i, i - 1));
                    } else if keys.by.y > 0.0 && i + 1 < n {
                        moved = Some((i, i + 1));
                    }
                }
                let mut value = shown;
                if ui
                    .add_enabled(id != "path", egui::Checkbox::new(&mut value, name))
                    .changed()
                {
                    set = Some((id, value));
                }
                for (icon, tip, to) in [
                    ("arrow-up", trf!("Move {name} earlier", name = name), i.checked_sub(1)),
                    (
                        "arrow-down",
                        trf!("Move {name} later", name = name),
                        (i + 1 < n).then_some(i + 1),
                    ),
                ] {
                    if IconButton::new(icon, &tip)
                        .size(IconButtonSize::Small)
                        .enabled(to.is_some())
                        .show(ui, &mut self.icons)
                        .clicked()
                        && let Some(to) = to
                    {
                        moved = Some((i, to));
                    }
                }
            });
            if row.response.dnd_hover_payload::<usize>().is_some() {
                ui.painter().hline(
                    row.response.rect.x_range(),
                    row.response.rect.top(),
                    egui::Stroke::new(2.0, t.accent),
                );
            }
            if let Some(from) = row.response.dnd_release_payload::<usize>() {
                moved = Some((*from, i));
            }
        }
        if let Some((from, to)) = moved {
            self.settings.move_toolbar_item(from, to);
        }
        if let Some((id, value)) = set {
            self.settings.set_toolbar_item(id, value);
        }
        let mut switched = false;
        for (plugin, action, title) in self.offered_plugin_buttons() {
            let mut value = self.settings.plugin_button_shown(&plugin, &action);
            if ui.checkbox(&mut value, title).changed() {
                self.settings.set_plugin_button(&plugin, &action, value);
                switched = true;
            }
        }
        ui.add_space(6.0);
        moved.is_some() || set.is_some() || switched
    }

    pub(crate) fn layouts_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut apply = None;
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for w in Workspace::builtin() {
                if Button::new(&w.name)
                    .size(Size::Sm)
                    .variant(ButtonVariant::Secondary)
                    .show(ui)
                    .clicked()
                {
                    apply = Some(w);
                }
            }
            for (i, w) in self.settings.workspaces.iter().enumerate() {
                if Button::new(&w.name).size(Size::Sm).show(ui).clicked() {
                    apply = Some(w.clone());
                }
                if IconButton::new("x", &trf!("Remove {name}", name = w.name))
                    .size(IconButtonSize::Small)
                    .show(ui, &mut self.icons)
                    .clicked()
                {
                    remove = Some(i);
                }
            }
            if Button::new(tr("Save This One…"))
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
            {
                self.settings_open = false;
                self.ask(PromptKind::SaveWorkspace, tr("My layout").into());
            }
        });
        if let Some(w) = apply {
            self.apply_workspace(&ctx, &w);
        }
        if let Some(i) = remove {
            self.settings.workspaces.remove(i);
            self.save_settings();
        }
        self.tab_groups_section(ui);
        ui.add_space(8.0);
    }

    fn tab_groups_section(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.label(tr("Tabs saved with a name:"));
        let (mut open, mut remove) = (None, None);
        ui.horizontal_wrapped(|ui| {
            for (i, group) in self.settings.tab_groups.iter().enumerate() {
                if Button::new(&group.name).size(Size::Sm).show(ui).clicked() {
                    open = Some(group.clone());
                }
                if IconButton::new("x", &trf!("Remove {name}", name = group.name))
                    .size(IconButtonSize::Small)
                    .show(ui, &mut self.icons)
                    .clicked()
                {
                    remove = Some(i);
                }
            }
            if Button::new(tr("Save These Tabs…"))
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
            {
                self.settings_open = false;
                self.ask(PromptKind::SaveTabGroup, String::new());
            }
        });
        if let Some(group) = open {
            self.settings_open = false;
            self.open_tab_group(&group);
        }
        if let Some(i) = remove {
            self.settings.tab_groups.remove(i);
            self.save_settings();
        }
    }

    pub(crate) fn apply_workspace(&mut self, ctx: &egui::Context, w: &Workspace) {
        self.settings.sidebar_open = w.sidebar;
        self.settings.show_preview = w.preview;
        self.settings.sidebar_width = w.sidebar_width;
        self.settings.preview_width = w.preview_width;
        if self.other.is_some() != w.split {
            self.handle(ctx, Command::ToggleSplit);
        }
        self.save_settings();
    }

    /// Settings to and from a file, and back to the defaults.
    pub(crate) fn transfer_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.add_space(10.0);
        heading(ui, tr("Export and import"));
        if let Some(dir) = ferret_core::settings::portable_dir() {
            ui.label(trf!("Portable: everything is kept in {path}", path = dir.display()));
        }
        ui.label(tr(
            "Themes, shortcuts, layout and options in one file, for another computer.",
        ));
        ui.horizontal(|ui| {
            for (label, command) in [
                (tr("Export Settings…"), Command::ExportSettings),
                (tr("Import Settings…"), Command::ImportSettings),
            ] {
                if Button::new(label)
                    .size(Size::Sm)
                    .variant(ButtonVariant::Secondary)
                    .show(ui)
                    .clicked()
                {
                    self.settings_open = false;
                    self.handle(&ctx, command);
                }
            }
        });
        ui.add_space(10.0);
        heading(ui, tr("Start over"));
        let id = egui::Id::unique("ferret-reset-all");
        let sure = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        ui.horizontal(|ui| {
            if !sure {
                if Button::new(tr("Reset All Settings…"))
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    ui.data_mut(|d| d.insert_temp(id, true));
                }
                return;
            }
            ui.label(tr("Your folders, labels and servers stay."));
            if Button::new(tr("Reset")).size(Size::Sm).show(ui).clicked() {
                self.adopt_settings(
                    &ctx,
                    Settings {
                        welcomed: true,
                        ..Default::default()
                    },
                );
                self.toasts.success(tr("Settings are back to the defaults"));
                ui.data_mut(|d| d.remove::<bool>(id));
            }
            if Button::new(tr("Keep Them"))
                .size(Size::Sm)
                .variant(ButtonVariant::Ghost)
                .show(ui)
                .clicked()
            {
                ui.data_mut(|d| d.remove::<bool>(id));
            }
        });
    }

    /// Uses other settings from now on; what belongs to this computer stays.
    pub(crate) fn adopt_settings(&mut self, ctx: &egui::Context, from: Settings) {
        self.settings.import(from);
        let s = &self.settings;
        self.theme = crisol::app::ThemeState::from_settings(ctx, &s.theme, s.follow_system, s.reduced_motion);
        self.reload_custom_themes();
        self.apply_appearance(ctx);
        self.rebuild_keymaps();
        self.save_settings();
        self.reload_all();
    }

    pub(crate) fn ask(&mut self, kind: PromptKind, text: String) {
        self.prompt = Some(Prompt {
            kind,
            text,
            error: None,
        });
    }

    /// Asks for a file: the selected one if it is a .toml, or `name` in this folder.
    pub(crate) fn ask_file(&mut self, kind: PromptKind, name: &str) {
        let import = matches!(kind, PromptKind::ImportSettings | PromptKind::ImportKeys);
        let chosen = self
            .tab()
            .selected_paths()
            .into_iter()
            .find(|p| import && p.extension().is_some_and(|e| e == "toml"));
        let path = chosen.unwrap_or_else(|| {
            self.current_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_default()
                .join(name)
        });
        self.ask(kind, path.to_string_lossy().into_owned());
    }

    pub(crate) fn submit_preferences(&mut self, prompt: Prompt) {
        let text = prompt.text.trim().to_owned();
        let path = crate::pathbar::expand_home(&text);
        let done = match prompt.kind {
            PromptKind::SaveWorkspace => {
                if text.is_empty() {
                    Err(tr("Write a name").to_owned())
                } else {
                    let new = Workspace::of(&self.settings, &text);
                    self.settings.workspaces.retain(|w| w.name != text);
                    self.settings.workspaces.push(new);
                    self.save_settings();
                    Ok(tr("Layout saved: find it in the View menu").to_owned())
                }
            }
            PromptKind::SaveTabGroup => {
                if text.is_empty() {
                    Err(tr("Write a name").to_owned())
                } else {
                    self.sync_session_state();
                    let new = TabGroup::of(&self.settings, &text);
                    self.settings.tab_groups.retain(|g| g.name != text);
                    self.settings.tab_groups.push(new);
                    self.save_settings();
                    Ok(trf!("Saved {path}", path = text))
                }
            }
            PromptKind::ExportSettings => Bundle::collect(&self.settings, self.themes_dir().as_deref())
                .save(&path)
                .map(|()| trf!("Saved {path}", path = path.display()))
                .map_err(|e| e.to_string()),
            PromptKind::ImportSettings => self.import_settings(&path),
            PromptKind::ExportKeys => commands::keys_to_file(&self.settings.keybindings, &path)
                .map(|()| trf!("Saved {path}", path = path.display()))
                .map_err(|e| e.to_string()),
            PromptKind::ImportKeys => commands::keys_from_file(&path).map(|(keys, unknown)| {
                self.settings.keybindings = keys;
                self.rebuild_keymaps();
                self.save_settings();
                if unknown.is_empty() {
                    tr("Shortcuts imported").to_owned()
                } else {
                    trf!("Shortcuts imported, except: {join}", join = unknown.join(", "))
                }
            }),
            _ => return,
        };
        match done {
            Ok(message) => {
                self.toasts.success(message);
                self.reload_current();
            }
            Err(e) => {
                self.prompt = Some(Prompt {
                    error: Some(e),
                    ..prompt
                });
            }
        }
    }

    fn import_settings(&mut self, path: &Path) -> Result<String, String> {
        let bundle = Bundle::load(path)?;
        if let Some(dir) = self.themes_dir() {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            for (name, text) in &bundle.themes {
                let file = dir.join(format!("{name}.toml"));
                // A theme of the same name that says something else is kept.
                if !file.exists() {
                    std::fs::write(file, text).map_err(|e| e.to_string())?;
                }
            }
        }
        let ctx = self.ctx.clone();
        self.adopt_settings(&ctx, bundle.settings);
        Ok(tr("Settings imported").into())
    }

    /// A grid of icons and a row of colors for a folder of the sidebar.
    pub(crate) fn ui_icon_picker(&mut self, ctx: &egui::Context) {
        let Some((path, mut query)) = self.icon_picker.take() else {
            return;
        };
        let t = theme::current(ctx);
        let key = path.to_string_lossy().into_owned();
        let (mut icon, mut color) = self.settings.place_icons.get(&key).cloned().unwrap_or_default();
        let before = (icon.clone(), color.clone());
        let mut open = true;
        let mut reset = false;
        Dialog::new("ferret-place-icon", tr("Icon and Color"), &mut open)
            .close(tr("Close"))
            .width(460.0)
            .show(ctx, |ui| {
                ui.label(RichText::new(path.display().to_string()).color(t.text_muted));
                ui.add(
                    crate::fonts::field(&mut query)
                        .hint_text(tr("Search icons: music, code, camera…"))
                        .desired_width(260.0),
                );
                ui.add_space(6.0);
                let names = if query.trim().is_empty() {
                    COMMON.iter().map(|s| (*s).to_owned()).collect()
                } else {
                    crisol::Icons::lucide_search(query.trim())
                };
                let height = crate::sheet::room(ctx, 240.0);
                let list = egui::ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height);
                list.auto_shrink(false).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for name in names.iter().take(140) {
                            if IconButton::new(name, name)
                                .active(*name == icon)
                                .show(ui, &mut self.icons)
                                .clicked()
                            {
                                icon.clone_from(name);
                            }
                        }
                    });
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    for (_, name, [r, g, b]) in ferret_core::labels::LABELS {
                        let name = tr(name);
                        let hex = format!("#{r:02x}{g:02x}{b:02x}");
                        let (dot, hit) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                        ui.painter()
                            .circle_filled(dot.center(), 8.0, Color32::from_rgb(r, g, b));
                        if color == hex {
                            ui.painter()
                                .circle_stroke(dot.center(), 10.0, egui::Stroke::new(2.0, t.text));
                        }
                        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                        if hit.on_hover_text(name).clicked() {
                            color = if color == hex { String::new() } else { hex };
                        }
                    }
                    reset = Button::new(tr("Default Look"))
                        .size(Size::Sm)
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked();
                });
            });
        if reset {
            self.settings.place_icons.remove(&key);
            self.save_settings();
        } else if (&icon, &color) != (&before.0, &before.1) {
            self.settings.place_icons.insert(key, (icon, color));
            self.save_settings();
        }
        if open {
            self.icon_picker = Some((path, query));
        }
    }

    /// Icon and color of a sidebar folder: the user's, or `icon`.
    pub(crate) fn place_look(&self, path: &Path, icon: &str) -> (String, Option<Color32>) {
        match self.settings.place_icons.get(&*path.to_string_lossy()) {
            Some((mine, color)) => (
                if mine.is_empty() { icon.to_owned() } else { mine.clone() },
                ferret_core::theme_file::parse_hex(color).map(|[r, g, b]| Color32::from_rgb(r, g, b)),
            ),
            None => (icon.to_owned(), None),
        }
    }
}

/// Offered before anything is searched.
const COMMON: [&str; 40] = [
    "folder",
    "star",
    "heart",
    "house",
    "briefcase",
    "code",
    "terminal",
    "music",
    "film",
    "camera",
    "image",
    "book",
    "book-open",
    "file-text",
    "archive",
    "download",
    "upload",
    "cloud",
    "server",
    "database",
    "gamepad-2",
    "palette",
    "wrench",
    "settings",
    "key",
    "lock",
    "shopping-cart",
    "plane",
    "car",
    "map",
    "calendar",
    "mail",
    "users",
    "user",
    "graduation-cap",
    "flask-conical",
    "rocket",
    "bug",
    "leaf",
    "coffee",
];

/// The options of each page, by their name in `settings.toml`.
fn page_keys(page: SettingsPage) -> &'static [&'static str] {
    match page {
        SettingsPage::Appearance => &[
            "theme",
            "follow_system",
            "reduced_motion",
            "touch",
            "accent",
            "system_accent",
            "theme_schedule",
            "light_from",
            "dark_from",
            "density",
            "corner_style",
            "card_corners",
            "favorite_themes",
            "flat_shadows",
            "text_size",
            "sidebar_text",
            "list_text",
            "preview_text",
            "ui_font",
            "mono_font",
            "icon_set",
            "window_opacity",
            "plain_icons",
            "filled_icons",
            "icon_colors",
            "ui_scale",
        ],
        SettingsPage::Behavior => &[
            "single_click",
            "unfold_folders",
            "open_media_here",
            "terminal",
            "swipe_back",
            "drawer_on_drag",
            "spring_ms",
            "group_by",
            "photo_period",
            "photo_height",
            "peek_folders",
            "phones",
            "new_tab",
            "home_extras",
            "folders_first",
            "typing",
            "backspace_back",
            "selection_chip",
            "sync_panes",
            "search_gitignore",
            "notify_devices",
            "track_history",
            "show_tips",
        ],
        SettingsPage::Plugins => &["plugin_sandbox", "plugin_memory_mb", "plugin_memory"],
        SettingsPage::Shortcuts => &["keybindings"],
        SettingsPage::Copy => &["copy"],
        SettingsPage::General => &[
            "language",
            "toolbar",
            "toolbar_order",
            "menu_layout",
            "menu_pins",
            "other_programs_menu",
            "toolbar_extra",
            "status_bar",
            "sidebar_sections",
            "vertical_tabs",
            "section_order",
            "list_zebra",
            "list_dividers",
            "list_columns",
            "extra_columns",
            "browse_archives",
            "gallery",
            "thumb_cache_mb",
            "slideshow_secs",
            "index_exclude",
            "index_limit_k",
            "index_contents",
            "index_live",
            "scan_exclude",
            "scan_exclude_sizes",
            "scan_one_filesystem",
            "old_files_months",
            "old_files_min_mb",
            "cleanup_reminder_days",
            "cleanup_tools",
            "discover_servers",
            "remote_timeout_secs",
            "updates",
        ],
    }
}

/// "sidebar_text" → "Sidebar text".
fn readable(key: &str) -> String {
    let words = key.replace('_', " ");
    let mut chars = words.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offered_icons_exist() {
        let known = crisol::Icons::lucide_names();
        for name in COMMON {
            assert!(known.iter().any(|k| k == name), "{name}");
        }
    }
}
