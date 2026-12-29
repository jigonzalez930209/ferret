//! The menu beside the filter: kind, date, size, extension and label, written in the
//! language of the filter for those who do not know it.
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::query;

use crate::app::App;
use crate::commands::Command;

impl App {
    pub(crate) fn filter_menu(&mut self, button: &egui::Response, commands: &mut Vec<Command>) {
        let popup = egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        popup.show(|ui| {
            ui.set_width(330.0);
            let mut text = self.tab().filter.clone();
            let kinds = [
                ("folder", tr("Folders")),
                ("image", tr("Pictures")),
                ("video", tr("Videos")),
                ("audio", tr("Sound")),
                ("document", tr("Documents")),
                ("archive", tr("Archives")),
                ("code", tr("Code")),
            ];
            choices(ui, tr("Kind"), "kind", &kinds, &mut text);
            let dates = [
                ("today", tr("Today")),
                ("yesterday", tr("Yesterday")),
                ("week", tr("This week")),
                ("month", tr("This month")),
                ("year", tr("This year")),
            ];
            choices(ui, tr("Modified"), "modified", &dates, &mut text);
            let sizes = [
                ("<100KB", tr("Less than 100 KB")),
                (">1MB", tr("More than 1 MB")),
                (">100MB", tr("More than 100 MB")),
                (">1GB", tr("More than 1 GB")),
            ];
            choices(ui, tr("Size"), "size", &sizes, &mut text);
            let found = self.common_extensions();
            let extensions: Vec<(&str, &str)> = found.iter().map(|e| (e.as_str(), e.as_str())).collect();
            choices(ui, tr("Extension"), "ext", &extensions, &mut text);
            let used = &self.settings.file_labels;
            let labels: Vec<(&str, &str)> = ferret_core::labels::LABELS
                .into_iter()
                .filter(|(id, ..)| used.values().any(|v| v == id))
                .map(|(id, name, _)| (id, tr(name)))
                .collect();
            choices(ui, tr("Label"), "tag", &labels, &mut text);
            ui.separator();
            ui.horizontal(|ui| {
                let some = !text.is_empty();
                if ui.add_enabled(some, egui::Button::new(tr("Clear"))).clicked() {
                    text.clear();
                }
                let save = egui::Button::new(tr("Save as Collection"));
                if ui.add_enabled(some, save).clicked() {
                    commands.push(Command::SaveFilterAsCollection);
                    ui.close();
                }
            });
            if text != self.tab().filter {
                self.set_filter(text);
            }
        });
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

fn choices(ui: &mut egui::Ui, title: &str, key: &str, all: &[(&str, &str)], text: &mut String) {
    if all.is_empty() {
        return;
    }
    let muted = theme::current(ui.ctx()).text_muted;
    ui.label(RichText::new(title).color(muted).small());
    ui.horizontal_wrapped(|ui| {
        for (id, name) in all {
            let on = query::value(text, key) == Some(*id);
            if ui.selectable_label(on, *name).clicked() {
                *text = query::toggled(text, key, id);
            }
        }
    });
    ui.add_space(4.0);
}
