//! The menu beside the filter: kind, date, size, extension and label, written in the
//! language of the filter for those who do not know it.
use crisol::components::prelude::*;
use crisol::egui::{self, Align, Color32, Layout, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::{format, query};

use crate::app::App;
use crate::button::Button;
use crate::commands::Command;

const WIDTH: f32 = 400.0;
const GAP: f32 = 6.0;

/// What a value of the filter is called, and its icon.
fn kinds() -> [(&'static str, &'static str, &'static str); 8] {
    [
        ("folder", "folder", tr("Folders")),
        ("image", "image", tr("Pictures")),
        ("video", "film", tr("Videos")),
        ("audio", "music", tr("Sound")),
        ("document", "file-text", tr("Documents")),
        ("archive", "file-archive", tr("Archives")),
        ("code", "file-code", tr("Code")),
        ("file", "file", tr("Files")),
    ]
}

fn dates() -> [(&'static str, &'static str); 5] {
    [
        ("today", tr("Today")),
        ("yesterday", tr("Yesterday")),
        ("week", tr("This week")),
        ("month", tr("This month")),
        ("year", tr("This year")),
    ]
}

fn sizes() -> [(&'static str, &'static str); 4] {
    [
        ("<100KB", "< 100 KB"),
        (">1MB", "> 1 MB"),
        (">100MB", "> 100 MB"),
        (">1GB", "> 1 GB"),
    ]
}

/// A filter as people say it: `kind:image` is Pictures. What has no name stays as written.
pub(crate) fn called(filter: &str) -> String {
    let Some((key, value)) = filter.split_once(':') else {
        return filter.to_owned();
    };
    let name = match key {
        "kind" => kinds().into_iter().find(|k| k.0 == value).map(|k| k.2),
        "modified" => dates().into_iter().find(|d| d.0 == value).map(|d| d.1),
        "size" => sizes().into_iter().find(|s| s.0 == value).map(|s| s.1),
        "tag" => {
            let mut all = ferret_core::labels::LABELS.into_iter();
            all.find(|l| l.0 == value).map(|l| tr(l.1))
        }
        "ext" => return format!(".{value}"),
        _ => None,
    };
    name.map_or_else(|| filter.to_owned(), str::to_owned)
}

impl App {
    pub(crate) fn filter_menu(&mut self, button: &egui::Response, commands: &mut Vec<Command>) {
        let popup = egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        popup.show(|ui| {
            egui::Frame::new()
                .inner_margin(8)
                .show(ui, |ui| self.filter_card(ui, commands));
        });
    }

    fn filter_card(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        let t = theme::current(ui.ctx());
        let mut text = self.tab().filter.clone();
        let some = !text.is_empty();
        ui.horizontal(|ui| {
            Label::new(tr("Filter")).strong().show(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let found = format::items(self.tab().visible.len() as u64);
                ui.label(egui::RichText::new(found).color(t.text_muted));
            });
        });
        heading(ui, tr("Kind"));
        for row in kinds().chunks(4) {
            ui.horizontal(|ui| {
                for (id, icon, name) in row {
                    let on = query::value(&text, "kind") == Some(*id);
                    if self.kind_tile(ui, icon, name, on).clicked() {
                        text = query::toggled(&text, "kind", id);
                    }
                }
            });
        }
        let line =
            |ui: &mut egui::Ui, title: &str, key: &str, all: &[(&str, &str, Option<Color32>)], text: &mut String| {
                if all.is_empty() {
                    return;
                }
                heading(ui, title);
                ui.horizontal_wrapped(|ui| {
                    for (id, name, dot) in all {
                        let on = query::value(text, key) == Some(*id);
                        if pill(ui, name, on, *dot).clicked() {
                            *text = query::toggled(text, key, id);
                        }
                    }
                });
            };
        line(
            ui,
            tr("Modified"),
            "modified",
            &dates().map(|(i, n)| (i, n, None)),
            &mut text,
        );
        line(ui, tr("Size"), "size", &sizes().map(|(i, n)| (i, n, None)), &mut text);
        let found = self.common_extensions();
        let extensions: Vec<_> = found.iter().map(|e| (e.as_str(), e.as_str(), None)).collect();
        line(ui, tr("Extension"), "ext", &extensions, &mut text);
        let used = &self.settings.file_labels;
        let labels: Vec<_> = ferret_core::labels::LABELS
            .into_iter()
            .filter(|(id, ..)| used.values().any(|v| v == id))
            .map(|(id, name, [r, g, b])| (id, tr(name), Some(Color32::from_rgb(r, g, b))))
            .collect();
        line(ui, tr("Label"), "tag", &labels, &mut text);
        ui.add_space(2.0);
        ui.separator();
        ui.horizontal(|ui| {
            let button = |name| Button::new(name).size(Size::Sm).enabled(some);
            if button(tr("Clear")).variant(ButtonVariant::Ghost).show(ui).clicked() {
                text.clear();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save = button(tr("Save as Collection")).variant(ButtonVariant::Secondary);
                if save.show(ui).clicked() {
                    commands.push(Command::SaveFilterAsCollection);
                    ui.close();
                }
            });
        });
        if text != self.tab().filter {
            self.set_filter(text);
        }
    }

    /// A kind of file: its icon over its name.
    fn kind_tile(&mut self, ui: &mut egui::Ui, icon: &str, name: &str, on: bool) -> egui::Response {
        let t = theme::current(ui.ctx());
        let size = vec2((WIDTH - GAP * 3.0) / 4.0, 54.0);
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        paint_choice(ui, rect, &r, on, 8.0);
        let color = if on { t.accent } else { t.text_muted };
        self.icons
            .paint(ui, icon, pos2(rect.center().x, rect.top() + 19.0), 19.0, color);
        let font = crate::fonts::proportional(ui.ctx(), 11.5);
        let ink = if on { t.text } else { t.text_muted };
        let galley = crate::fonts::one_line(ui, name, font, ink, size.x - 8.0);
        let at = pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.bottom() - galley.size().y - 7.0,
        );
        ui.painter().galley(at, galley, ink);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
        r
    }

    /// Changes the filter, and searches again when it was a search.
    pub(crate) fn set_filter(&mut self, text: String) {
        let (hidden, gitignore) = (self.settings.show_hidden, self.settings.search_gitignore);
        let waker = self.waker.clone();
        let index = self.index_for(self.tab().location.dir());
        let tab = self.tab_mut();
        tab.filter = text;
        if tab.search.take().is_some() && !tab.filter.is_empty() {
            tab.start_search(tab.filter.clone(), hidden, gitignore, index, &waker);
        }
        tab.refilter();
    }

    /// The extensions there are most of in this folder.
    fn common_extensions(&self) -> Vec<String> {
        let mut count = std::collections::BTreeMap::<String, usize>::new();
        for entry in self.tab().entries.iter().filter(|e| !e.is_dir()) {
            let ext = entry.extension().to_lowercase();
            if !ext.is_empty() && ext.len() <= 8 && !ext.contains([',', '"', ' ']) {
                *count.entry(ext).or_default() += 1;
            }
        }
        let mut all: Vec<(String, usize)> = count.into_iter().collect();
        all.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        all.into_iter().take(10).map(|(e, _)| e).collect()
    }
}

fn heading(ui: &mut egui::Ui, title: &str) {
    ui.add_space(2.0);
    Label::new(title).size(Size::Sm).tone(Tone::Muted).show(ui);
}

pub(crate) fn paint_choice(ui: &egui::Ui, rect: Rect, r: &egui::Response, on: bool, radius: f32) {
    let t = theme::current(ui.ctx());
    let (fill, edge) = if on {
        (t.accent.gamma_multiply(0.18), t.accent)
    } else if r.hovered() {
        (t.hover, t.border)
    } else {
        (t.surface, t.border)
    };
    ui.painter()
        .rect(rect, radius, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    if r.has_focus() {
        crate::states::paint_focus_ring(ui, rect, radius as u8);
    }
}

/// One of several values, with the color of a label.
pub(crate) fn pill(ui: &mut egui::Ui, name: &str, on: bool, dot: Option<Color32>) -> egui::Response {
    let t = theme::current(ui.ctx());
    let ink = if on { t.text } else { t.text_muted };
    let font = crate::fonts::proportional(ui.ctx(), 12.0);
    let galley = ui.painter().layout_no_wrap(name.to_owned(), font, ink);
    let before = if dot.is_some() { 14.0 } else { 0.0 };
    let size = vec2(galley.size().x + before + 22.0, (galley.size().y + 9.0).round());
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    paint_choice(ui, rect, &r, on, size.y / 2.0);
    if let Some(color) = dot {
        ui.painter()
            .circle_filled(pos2(rect.left() + 14.0, rect.center().y), 4.0, color);
    }
    let at = pos2(rect.left() + 11.0 + before, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, ink);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    r
}
