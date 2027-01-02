//! Menus measured before painting: every row gets the width of the widest row, one font
//! size for labels and one for shortcuts, an icon on every row, and the popup is exactly
//! as wide as its rows.
use crisol::egui::{self, Align2, Sense, Stroke, pos2, vec2};
use crisol::{Icons, theme};
use ferret_core::i18n::tr;
use ferret_core::trf;

use crate::commands::Command;

pub const LABEL_SIZE: f32 = 12.5;
pub const KEY_SIZE: f32 = 11.0;
const ICON: f32 = 14.0;
const PAD_LEFT: f32 = 30.0;
const PAD_RIGHT: f32 = 10.0;
const KEY_GAP: f32 = 28.0;
const CHECK: f32 = 20.0;
const MIN_WIDTH: f32 = 170.0;
/// The room of the pin at the end of an entry.
const PIN: f32 = 20.0;
/// Over this many entries, those of a kind are put together in a menu at the side.
const LONG: usize = 14;

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Item {
        icon: &'static str,
        label: String,
        key: &'static str,
        enabled: bool,
        danger: bool,
        checked: Option<bool>,
        command: Command,
    },
    Separator,
    /// Entries of one kind, which open at the side: see [`Menu::folded`].
    Group {
        icon: &'static str,
        label: String,
        entries: Vec<Entry>,
    },
}

#[derive(Default)]
pub struct Menu {
    pub entries: Vec<Entry>,
    /// The names of the pinned entries, in the menus that have them.
    pins: Option<Vec<String>>,
    /// What opens with "More…", and what is only found by its name.
    pub(crate) more: Vec<Entry>,
    pub(crate) hidden: Vec<Entry>,
    /// It has the button to change it.
    pub(crate) own: bool,
}

impl Menu {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn item(mut self, icon: &'static str, label: impl Into<String>, key: &'static str, command: Command) -> Self {
        self.entries.push(Entry::Item {
            icon,
            label: label.into(),
            key,
            enabled: true,
            danger: false,
            checked: None,
            command,
        });
        self
    }

    pub fn toggle(
        self,
        icon: &'static str,
        label: impl Into<String>,
        key: &'static str,
        on: bool,
        command: Command,
    ) -> Self {
        let mut m = self.item(icon, label, key, command);
        if let Some(Entry::Item { checked, .. }) = m.entries.last_mut() {
            *checked = Some(on);
        }
        m
    }

    /// Enables or disables the last item.
    pub fn enabled(mut self, value: bool) -> Self {
        if let Some(Entry::Item { enabled, .. }) = self.entries.last_mut() {
            *enabled = value;
        }
        self
    }

    /// Paints the last item in the danger color.
    pub fn danger(mut self) -> Self {
        if let Some(Entry::Item { danger, .. }) = self.entries.last_mut() {
            *danger = true;
        }
        self
    }

    /// Like [`Self::item`], added only when `show` is true.
    pub fn item_if(
        self,
        show: bool,
        icon: &'static str,
        label: impl Into<String>,
        key: &'static str,
        command: Command,
    ) -> Self {
        if show {
            self.item(icon, label, key, command)
        } else {
            self
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn separator(mut self) -> Self {
        if !self.entries.is_empty() && self.entries.last() != Some(&Entry::Separator) {
            self.entries.push(Entry::Separator);
        }
        self
    }

    /// Width every row gets: the widest content, never less than `MIN_WIDTH`.
    pub fn width(&self, ctx: &egui::Context) -> f32 {
        let style = crisol::style::get(ctx);
        let measure = |text: &str, size: f32| {
            ctx.fonts_mut(|f| {
                f.layout_no_wrap(text.to_owned(), style.font(size), egui::Color32::PLACEHOLDER)
                    .size()
                    .x
            })
        };
        self.entries
            .iter()
            .filter_map(|e| match e {
                Entry::Item {
                    label, key, checked, ..
                } => Some(
                    PAD_LEFT
                        + measure(label, LABEL_SIZE)
                        + if key.is_empty() {
                            0.0
                        } else {
                            KEY_GAP + measure(key, KEY_SIZE)
                        }
                        + if checked.is_some() { CHECK } else { 0.0 }
                        + PAD_RIGHT,
                ),
                Entry::Separator => None,
                // Room for its icon and the arrow.
                Entry::Group { label, .. } => Some(PAD_LEFT + measure(label, LABEL_SIZE) + CHECK + PAD_RIGHT),
            })
            .fold(MIN_WIDTH, f32::max)
            .ceil()
    }

    pub fn row_height(ctx: &egui::Context) -> f32 {
        // Taller than the density's row when the text is larger.
        let style = crisol::style::get(ctx);
        style
            .menu_row_height()
            .max(24.0)
            .max((style.font_size(LABEL_SIZE) * 1.9).round())
    }

    /// Puts the pinned entries first, over a line.
    pub fn pinned_first(mut self, pins: &[String]) -> Self {
        let pinned = |e: &Entry| matches!(e, Entry::Item { command, .. } if pins.contains(&command_id(command)));
        self.pins = Some(pins.to_vec());
        if !self.entries.iter().any(pinned) {
            return self;
        }
        let (mut first, rest): (Vec<Entry>, Vec<Entry>) = self.entries.into_iter().partition(pinned);
        // In the order they were pinned.
        let place = |e: &Entry| match e {
            Entry::Item { command, .. } => {
                let id = command_id(command);
                pins.iter().position(|p| *p == id)
            }
            Entry::Separator | Entry::Group { .. } => None,
        };
        first.sort_by_key(place);
        first.push(Entry::Separator);
        // Without the lines that have nothing left between them.
        for entry in rest {
            if entry != Entry::Separator || first.last() != Some(&Entry::Separator) {
                first.push(entry);
            }
        }
        if first.last() == Some(&Entry::Separator) {
            first.pop();
        }
        self.entries = first;
        self
    }

    /// Puts together what is of one kind, so that a long menu fits and is read at a glance.
    /// Pinned entries stay where they are. `plugin_name` is what a plugin is called.
    pub fn folded(mut self, plugin_name: &dyn Fn(&str) -> String) -> Self {
        if self.entries.iter().filter(|e| matches!(e, Entry::Item { .. })).count() <= LONG {
            return self;
        }
        let pins = self.pins.clone().unwrap_or_default();
        let kind_of = |e: &Entry| match e {
            Entry::Item { command, .. } if !pins.contains(&command_id(command)) => kind(command),
            _ => None,
        };
        let kinds: Vec<Option<Kind>> = self.entries.iter().map(kind_of).collect();
        let many = |k: &Kind| kinds.iter().flatten().filter(|o| *o == k).count() > 1;
        // A plugin with one entry goes with the others like it.
        let alone = kinds
            .iter()
            .flatten()
            .filter(|k| matches!(k, Kind::Plugin(_)) && !many(k))
            .count();
        let kinds: Vec<Option<Kind>> = kinds
            .iter()
            .map(|k| match k {
                Some(k) if many(k) => Some(k.clone()),
                Some(Kind::Plugin(_)) if alone > 1 => Some(Kind::Plugins),
                _ => None,
            })
            .collect();
        let mut out: Vec<Entry> = Vec::new();
        let mut places: Vec<(Kind, usize)> = Vec::new();
        for (entry, kind) in std::mem::take(&mut self.entries).into_iter().zip(kinds) {
            let Some(kind) = kind else {
                out.push(entry);
                continue;
            };
            let at = places.iter().find(|p| p.0 == kind).map(|p| p.1);
            let at = at.unwrap_or_else(|| {
                let (icon, label) = kind.shown(plugin_name);
                out.push(Entry::Group {
                    icon,
                    label,
                    entries: Vec::new(),
                });
                places.push((kind, out.len() - 1));
                out.len() - 1
            });
            if let Some(Entry::Group { entries, .. }) = out.get_mut(at) {
                entries.push(entry);
            }
        }
        for entry in &mut out {
            if let Entry::Group { label, entries, .. } = entry {
                shorten(label, entries);
            }
        }
        // Without lines that have nothing left between them.
        out.dedup_by(|a, b| *a == Entry::Separator && *b == Entry::Separator);
        if out.last() == Some(&Entry::Separator) {
            out.pop();
        }
        self.entries = out;
        self
    }

    /// Paints the menu inside a popup `ui`; returns the clicked command and closes it.
    pub fn show(self, ui: &mut egui::Ui, icons: &mut Icons) -> Option<Command> {
        self.paint(ui, icons, None)
    }

    /// Like [`Self::show`]: typing looks for an entry, the arrows choose one, and the pin at
    /// the end of each puts it first.
    pub fn show_search(
        mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        search: &mut MenuSearch,
        plugin_name: &dyn Fn(&str) -> String,
    ) -> Option<Command> {
        let frame = ui.ctx().cumulative_frame_nr();
        if frame > search.seen + 1 {
            *search = MenuSearch::default();
        }
        search.seen = frame;
        let more = std::mem::take(&mut self.more);
        // What is searched is all in sight, and so is what the arrows go through. What "More…"
        // adds is not folded again: it was asked for.
        search.flat |= search.step != 0;
        if search.text.is_empty() && !search.flat {
            self = self.folded(plugin_name);
        }
        if !search.text.is_empty() {
            self.entries.extend(more);
            self.entries.append(&mut self.hidden);
        } else if search.more {
            self = self.separator();
            self.entries.extend(more);
        } else if !more.is_empty() {
            self = self.separator().item("ellipsis", tr("More…"), "", Command::MenuMore);
        }
        let width = self.width(ui.ctx()) + PIN;
        if !search.text.is_empty() {
            let words = search.text.to_lowercase();
            let fits = |e: &Entry| match e {
                Entry::Item { label, .. } => words.split_whitespace().all(|w| label.to_lowercase().contains(w)),
                Entry::Separator | Entry::Group { .. } => false,
            };
            self.entries.retain(fits);
        }
        let can = |e: &Entry| matches!(e, Entry::Item { enabled: true, .. });
        let usable: Vec<usize> = (0..self.entries.len()).filter(|i| can(&self.entries[*i])).collect();
        let step = std::mem::take(&mut search.step);
        if step != 0 && !usable.is_empty() {
            let len = usable.len() as i32;
            let now = search.chosen.and_then(|c| usable.iter().position(|u| *u == c));
            let next = match now {
                Some(now) => (now as i32 + step).rem_euclid(len),
                None if step > 0 => 0,
                None => len - 1,
            };
            search.chosen = usable.get(next as usize).copied();
        } else if !search.text.is_empty() && !search.chosen.is_some_and(|c| usable.contains(&c)) {
            // The first one found is the one Enter takes.
            search.chosen = usable.first().copied();
        }
        if std::mem::take(&mut search.go)
            && let Some(Entry::Item { command, .. }) = search.chosen.and_then(|i| self.entries.get(i))
        {
            let command = command.clone();
            if command == Command::MenuMore {
                search.more = true;
                ui.ctx().request_repaint();
                return None;
            }
            ui.close();
            return Some(command);
        }
        let command = self.paint(ui, icons, Some((search, width)));
        if command == Some(Command::MenuMore) {
            search.more = true;
            ui.ctx().request_repaint();
            return None;
        }
        command
    }

    fn paint(
        self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        mut search: Option<(&mut MenuSearch, f32)>,
    ) -> Option<Command> {
        crisol::compact_menu(ui);
        ui.spacing_mut().item_spacing.y = 0.0;
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        let style = crisol::style::get(&ctx);
        let width = search.as_ref().map_or_else(
            || self.width(&ctx) + if self.pins.is_some() { PIN } else { 0.0 },
            |(_, w)| *w,
        );
        ui.set_min_width(width);
        ui.set_max_width(width);
        let height = Self::row_height(&ctx);
        let mut clicked = None;
        let chosen = search.as_ref().and_then(|(s, _)| s.chosen);
        if let Some((search, _)) = &mut search {
            let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            icons.paint(
                ui,
                "search",
                pos2(rect.left() + 15.0, rect.center().y),
                ICON,
                t.text_muted,
            );
            let hint = tr("Type to find an action");
            let at = egui::Rect::from_min_max(
                pos2(rect.left() + PAD_LEFT, rect.top()),
                pos2(rect.right() - 30.0, rect.bottom()),
            );
            // A real box: it is clicked into, and the input methods of the desktop write in it.
            let field = ui.place(
                at,
                egui::TextEdit::singleline(&mut search.text)
                    .id(search_field())
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .align(egui::Align2::LEFT_CENTER)
                    .font(style.font(LABEL_SIZE))
                    .hint_text(hint),
            );
            if field.changed() {
                search.chosen = None;
                ui.ctx().request_repaint();
            }
            if !std::mem::replace(&mut search.focused, true) || ui.memory(|m| m.focused().is_none()) {
                field.request_focus();
            }
            field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, hint));
            if self.own {
                let at = egui::Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(20.0, height));
                let arrange = ui.interact(at, response.id.with("arrange"), Sense::click());
                let tip = tr("Change the Right-Click Menu");
                arrange.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                let color = if arrange.hovered() { t.text } else { t.text_muted };
                icons.paint(ui, "settings-2", at.center(), 13.0, color);
                if arrange.on_hover_text(tip).clicked() {
                    clicked = Some(Command::ArrangeMenu);
                    ui.close();
                }
            }
            ui.painter()
                .hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, t.border));
            if self.entries.is_empty() {
                let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                let none = tr("No action with that name");
                ui.painter().text(
                    pos2(rect.left() + PAD_LEFT, rect.center().y),
                    Align2::LEFT_CENTER,
                    none,
                    style.font(LABEL_SIZE),
                    t.text_muted,
                );
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, none));
            }
        }
        // A menu taller than the window is scrolled.
        let room = (ctx.content_rect().height() - 2.0 * height - 16.0).max(4.0 * height);
        let pins = self.pins;
        // As tall as its entries up to that room, whatever it measured before: a search shortens
        // it and it grows again.
        let list = egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room);
        list.show(ui, |ui| {
            for (i, entry) in self.entries.into_iter().enumerate() {
                match entry {
                    Entry::Group { icon, label, entries } => {
                        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                        if ui.rect_contains_pointer(rect) {
                            ui.painter().rect_filled(rect, style.item(), t.hover);
                        }
                        icons.paint(ui, icon, pos2(rect.left() + 15.0, rect.center().y), ICON, t.text_muted);
                        ui.painter().text(
                            pos2(rect.left() + PAD_LEFT, rect.center().y),
                            Align2::LEFT_CENTER,
                            &label,
                            style.font(LABEL_SIZE),
                            t.text,
                        );
                        let arrow = pos2(rect.right() - PAD_RIGHT - 6.0, rect.center().y);
                        icons.paint(ui, "chevron-right", arrow, ICON, t.text_muted);
                        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, &label));
                        let side = Menu {
                            entries,
                            pins: pins.clone(),
                            ..Menu::default()
                        };
                        egui::containers::menu::SubMenu::new().show(ui, &response, |ui| {
                            if let Some(command) = side.paint(ui, icons, None) {
                                clicked = Some(command);
                            }
                        });
                    }
                    Entry::Separator => {
                        let (rect, _) = ui.allocate_exact_size(vec2(width, 9.0), Sense::hover());
                        ui.painter()
                            .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, t.border));
                    }
                    Entry::Item {
                        icon,
                        label,
                        key,
                        enabled,
                        danger,
                        checked,
                        command,
                    } => {
                        let sense = if enabled { Sense::click() } else { Sense::hover() };
                        let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
                        let over = ui.rect_contains_pointer(rect);
                        if enabled && (over || chosen == Some(i)) {
                            ui.painter().rect_filled(rect, style.item(), t.hover);
                        }
                        if chosen == Some(i) {
                            crate::states::paint_focus_ring(ui, rect, 4);
                        }
                        let color = if !enabled {
                            t.text_muted.gamma_multiply(0.6)
                        } else if danger {
                            t.danger
                        } else {
                            t.text
                        };
                        let icon_color = if danger && enabled { t.danger } else { t.text_muted };
                        icons.paint(ui, icon, pos2(rect.left() + 15.0, rect.center().y), ICON, icon_color);
                        ui.painter().text(
                            pos2(rect.left() + PAD_LEFT, rect.center().y),
                            Align2::LEFT_CENTER,
                            &label,
                            style.font(LABEL_SIZE),
                            color,
                        );
                        let mut right = rect.right() - PAD_RIGHT;
                        // Those of other programs change with the file: they are not pinned.
                        if let Some(pins) = pins.as_ref().filter(|_| !matches!(command, Command::ShellItem(_))) {
                            let id = command_id(&command);
                            let pinned = pins.contains(&id);
                            let at =
                                egui::Rect::from_center_size(pos2(right - 6.0, rect.center().y), vec2(20.0, height));
                            if over || pinned {
                                // Over the row, so that it takes the click.
                                let pin = ui.interact(at, response.id.with("pin"), Sense::click());
                                let text = if pinned {
                                    trf!("Unpin {name}", name = label)
                                } else {
                                    trf!("Pin {name} at the top", name = label)
                                };
                                pin.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
                                let color = if pin.hovered() { t.text } else { t.text_muted };
                                let glyph = if pinned && pin.hovered() { "pin-off" } else { "pin" };
                                icons.paint(ui, glyph, at.center(), 12.0, color);
                                if pin.on_hover_text(&text).clicked() {
                                    clicked = Some(Command::PinMenuEntry(id));
                                    ui.close();
                                }
                            }
                            right -= PIN;
                        }
                        if let Some(on) = checked {
                            if on {
                                icons.paint(ui, "check", pos2(right - 7.0, rect.center().y), ICON, t.accent);
                            }
                            right -= CHECK;
                        }
                        if !key.is_empty() {
                            ui.painter().text(
                                pos2(right, rect.center().y),
                                Align2::RIGHT_CENTER,
                                key,
                                style.font(KEY_SIZE),
                                t.text_muted,
                            );
                        }
                        response.widget_info(|| {
                            let mut info = egui::WidgetInfo::labeled(egui::Role::MenuItem, enabled, &label);
                            info.selected = checked;
                            info
                        });
                        if response.clicked() {
                            clicked = Some(command);
                            // Its popup stays: it only grows.
                            if clicked != Some(Command::MenuMore) {
                                ui.close();
                            }
                        }
                    }
                }
            }
        });
        clicked
    }
}

/// What goes together in a long menu.
#[derive(Clone, PartialEq)]
enum Kind {
    CopyAndMove,
    Links,
    Picture,
    Archive,
    Organize,
    View,
    Templates,
    Plugin(String),
    Plugins,
}

impl Kind {
    fn shown(&self, plugin_name: &dyn Fn(&str) -> String) -> (&'static str, String) {
        let (icon, label) = match self {
            Self::CopyAndMove => ("folder-input", tr("Copy and move")),
            Self::Links => ("link", tr("Path and links")),
            Self::Picture => ("image", tr("Edit the picture")),
            Self::Archive => ("package", tr("Compress and convert")),
            Self::Organize => ("star", tr("Organize")),
            Self::View => ("layout-list", tr("View of this folder")),
            Self::Templates => ("file-plus", tr("New from a template")),
            Self::Plugin(id) => return ("puzzle", plugin_name(id)),
            Self::Plugins => ("puzzle", tr("Plugins")),
        };
        (icon, label.to_owned())
    }
}

fn kind(command: &Command) -> Option<Kind> {
    use Command as C;
    Some(match command {
        C::CopyTo | C::MoveTo | C::AddToDrawer | C::SendToPhone(_) => Kind::CopyAndMove,
        C::CopyPath | C::MakeLink(_) | C::UseAsTemplate | C::FollowLink(_) => Kind::Links,
        C::ImageOp(_) | C::ResizeImages => Kind::Picture,
        C::ExtractHere | C::ExtractTo | C::TestArchive | C::CompressTo | C::ConvertTo => Kind::Archive,
        C::ToggleFavorite(_)
        | C::Reveal(_)
        | C::RevealInNewTab(_)
        | C::OpenInOtherPane(_)
        | C::TogglePinnedPlace(_)
        | C::SetHidden(..)
        | C::KeepFromCloud(_) => Kind::Organize,
        C::ApplyViewToSubfolders | C::ToggleFolderSort | C::ForgetFolder => Kind::View,
        C::NewFromTemplate(_) => Kind::Templates,
        C::RunPluginAction { plugin, .. } => Kind::Plugin(plugin.clone()),
        _ => return None,
    })
}

/// `Git: history` and `Git: stage` are `history` and `stage` under `Git`.
fn shorten(title: &mut String, entries: &mut [Entry]) {
    let said = |e: &Entry| match e {
        Entry::Item { label, .. } => label.split_once(": ").map(|(who, _)| who.to_owned()),
        _ => None,
    };
    let Some(who) = entries.first().and_then(said) else {
        return;
    };
    if entries.iter().any(|e| said(e).as_ref() != Some(&who)) {
        return;
    }
    for entry in entries {
        if let Entry::Item { label, .. } = entry
            && let Some((_, rest)) = label.split_once(": ")
        {
            let mut letters = rest.chars();
            *label = letters
                .next()
                .map(char::to_uppercase)
                .into_iter()
                .flatten()
                .chain(letters)
                .collect();
        }
    }
    *title = who;
}

/// The name of a command whatever it is about, to remember its entry: `CopyTo`, `Open`. Those
/// that differ by what they do keep all of it.
pub fn command_id(command: &Command) -> String {
    let whole = format!("{command:?}");
    if matches!(
        command,
        Command::ImageOp(_) | Command::MakeLink(_) | Command::RunPluginAction { .. }
    ) {
        return whole;
    }
    let end = whole.find(['(', ' ', '{']).unwrap_or(whole.len());
    whole[..end].to_owned()
}

/// What is typed while a file menu is open.
#[derive(Default)]
pub struct MenuSearch {
    pub text: String,
    chosen: Option<usize>,
    step: i32,
    go: bool,
    /// The keys went through it: nothing is folded away.
    flat: bool,
    /// The rest of the menu is in sight.
    more: bool,
    /// The last picture that had the menu.
    seen: u64,
    /// The box has had the keyboard since the menu was opened.
    focused: bool,
}

/// The box where the name of an action is written.
fn search_field() -> egui::Id {
    egui::Id::unique("ferret-menu-search")
}

impl MenuSearch {
    /// Takes the keys for the open menu. False when there is none.
    pub(crate) fn take_keys(&mut self, ctx: &egui::Context) -> bool {
        let open = self.seen > 0 && ctx.cumulative_frame_nr() <= self.seen + 1;
        // In its box, what is written and erased is the box's: only the keys of the list are taken.
        let field = ctx.memory(|m| m.has_focus(search_field()));
        if !open || (!field && ctx.egui_wants_keyboard_input()) || !egui::Popup::is_any_open(ctx) {
            return false;
        }
        use egui::{Event, Key};
        ctx.input_mut(|i| {
            i.events.retain(|event| {
                match event {
                    Event::Text(text) if !field => {
                        // A space first is not a word.
                        if !(self.text.is_empty() && text.trim().is_empty()) {
                            self.text.push_str(text);
                            self.chosen = None;
                        }
                    }
                    Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if !modifiers.command && !modifiers.alt => match key {
                        Key::ArrowDown => self.step += 1,
                        Key::ArrowUp => self.step -= 1,
                        Key::Enter if self.chosen.is_some() => self.go = true,
                        Key::Backspace if !field => {
                            self.text.pop();
                            self.chosen = None;
                        }
                        // To close it, or to go through it.
                        Key::Escape | Key::Tab | Key::Enter | Key::Space | Key::Backspace => return true,
                        _ => {}
                    },
                    _ => return true,
                }
                false
            });
        });
        true
    }
}

/// The rectangle a menu of `entries` rows would take (for tests and placement).
pub fn expected_size(menu: &Menu, ctx: &egui::Context) -> egui::Vec2 {
    let rows = menu.entries.iter().filter(|e| matches!(e, Entry::Item { .. })).count() as f32;
    let seps = menu.entries.iter().filter(|e| matches!(e, Entry::Separator)).count() as f32;
    vec2(menu.width(ctx), rows * Menu::row_height(ctx) + seps * 9.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(plugin: &str, action: &str) -> Command {
        Command::RunPluginAction {
            plugin: plugin.into(),
            action: action.into(),
        }
    }

    fn label_of(entry: &Entry) -> &str {
        match entry {
            Entry::Item { label, .. } => label,
            _ => "",
        }
    }

    #[test]
    fn a_long_menu_keeps_each_kind_together_and_a_short_one_does_not() {
        let name = |id: &str| format!("The {id}");
        let short = Menu::new()
            .item("a", "Copy to…", "", Command::CopyTo)
            .item("a", "Move to…", "", Command::MoveTo);
        assert_eq!(short.folded(&name).entries.len(), 2);

        let mut menu = Menu::new()
            .item("a", "Copy to…", "", Command::CopyTo)
            .item("a", "Move to…", "", Command::MoveTo)
            .item("a", "Git: stage", "", run("git", "stage"))
            .item("a", "Git: history", "", run("git", "history"))
            .item("a", "Send", "", run("nearby", "send"))
            .item("a", "Code", "", run("qr", "code"));
        for _ in 0..LONG {
            menu = menu.item("a", "Other", "", Command::Refresh);
        }
        let folded = menu.folded(&name);
        let groups: Vec<(&str, Vec<&str>)> = folded
            .entries
            .iter()
            .filter_map(|e| match e {
                Entry::Group { label, entries, .. } => Some((label.as_str(), entries.iter().map(label_of).collect())),
                _ => None,
            })
            .collect();
        assert_eq!(
            groups,
            [
                (tr("Copy and move"), vec!["Copy to…", "Move to…"]),
                ("Git", vec!["Stage", "History"]),
                (tr("Plugins"), vec!["Send", "Code"]),
            ]
        );
    }
}
