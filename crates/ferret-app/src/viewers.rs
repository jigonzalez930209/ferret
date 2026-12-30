//! Which plugin shows a file or a folder when several can: Ferret's own preview is always
//! one of them. The choice is kept by kind: an extension, folders, or Git repositories.
use std::path::Path;

use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::trf;
use ferret_plugins::Plugin;

use crate::app::App;
use crate::button::Button;
use crisol::components::prelude::*;

/// Kinds that are not an extension. No file name has a slash.
pub const FOLDERS: &str = "/folder";
pub const REPOSITORIES: &str = "/repository";
/// What is kept for Ferret's own preview, which has no plugin id.
pub const FERRET: &str = "";

/// What can show the item selected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Viewers {
    pub kind: String,
    /// Id and name of each plugin that can, in the order they are tried by themselves.
    pub plugins: Vec<(String, String)>,
}

/// The kind of a file or a folder, as the settings keep it.
pub fn kind_of(path: &Path, is_dir: bool) -> String {
    if is_dir {
        let path = path.to_path_buf();
        let is_repository = ferret_core::worker::soon(move || {
            path.join(".git").exists() || (path.join("HEAD").is_file() && path.join("objects").is_dir())
        });
        return if is_repository == Some(true) {
            REPOSITORIES.to_owned()
        } else {
            FOLDERS.to_owned()
        };
    }
    // As `Plugin::previews_file`: a `Dockerfile` goes by its name.
    let name = path.extension().or_else(|| path.file_name());
    name.unwrap_or_default().to_string_lossy().to_lowercase()
}

/// How a kind is told to people.
fn kind_name(kind: &str) -> String {
    match kind {
        FOLDERS => tr("Folders").to_owned(),
        REPOSITORIES => tr("Git repositories").to_owned(),
        _ => format!(".{kind}"),
    }
}

fn handles(plugin: &Plugin, kind: &str) -> bool {
    match kind {
        FOLDERS | REPOSITORIES => plugin.previews_directories(),
        _ => plugin.previews(kind),
    }
}

/// A row of Settings: the kinds with the same plugins and the same answer.
struct Row {
    kinds: Vec<String>,
    plugins: Vec<(String, String)>,
    chosen: Option<String>,
}

impl App {
    /// The plugins that may show a kind, first the one chosen for it. None when Ferret's
    /// own preview was chosen.
    pub(crate) fn viewers_in_order(&self, kind: &str) -> Vec<Plugin> {
        let chosen = self.settings.preview_with.get(kind);
        if chosen.is_some_and(|c| c == FERRET) {
            return Vec::new();
        }
        let mut all: Vec<Plugin> = self
            .enabled_plugins()
            .filter(|p| handles(p, kind) && self.may_preview(p))
            .cloned()
            .collect();
        // One that is gone or off changes nothing: the others keep their order.
        all.sort_by_key(|p| Some(&p.manifest.id) != chosen);
        all
    }

    /// Every plugin that can show a kind, whatever was chosen.
    pub(crate) fn viewers_of(&self, kind: String) -> Viewers {
        let plugins = self
            .enabled_plugins()
            .filter(|p| handles(p, &kind) && self.may_preview(p))
            .map(|p| (p.manifest.id.clone(), p.manifest.name.clone()))
            .collect();
        Viewers { kind, plugins }
    }

    /// Keeps what shows a kind from now on: a plugin, [`FERRET`], or nothing to let Ferret
    /// decide.
    pub fn preview_with(&mut self, kind: &str, viewer: Option<&str>) {
        match viewer {
            Some(viewer) => self.settings.preview_with.insert(kind.to_owned(), viewer.to_owned()),
            None => self.settings.preview_with.remove(kind),
        };
        self.save_settings();
        self.preview.start_again();
        // The pane that is not in front too.
        self.other_preview.start_again();
    }

    /// The button of the previewer with what is showing the item, and the others that can.
    pub(crate) fn ui_viewers(&mut self, ui: &mut egui::Ui) {
        let Some(loaded) = &self.preview.loaded else { return };
        let shown = match &loaded.body {
            Ok(crate::preview::Body::Plugin { plugin, .. }) => plugin.clone(),
            Ok(crate::preview::Body::Core(_)) => FERRET.to_owned(),
            // The one that failed.
            Err(_) => loaded.asked.clone(),
        };
        // Those that found nothing to show in this item are no choice for it.
        let viewers = &self.preview.viewers;
        let plugins: Vec<(String, String)> = viewers
            .plugins
            .iter()
            .filter(|(id, _)| !loaded.nothing.contains(id))
            .cloned()
            .collect();
        if plugins.is_empty() {
            return;
        }
        let kind = viewers.kind.clone();
        let mut options = plugins;
        options.push((FERRET.to_owned(), tr("Ferret's own preview").to_owned()));
        let name = options
            .iter()
            .find(|(id, _)| *id == shown)
            .map(|(_, name)| name.clone());
        let name = name.unwrap_or_else(|| tr("Ferret's own preview").to_owned());
        let small = crate::fonts::size(ui.ctx(), 12.0);
        let label = trf!("Shown with {name}", name = name);
        // Room for the arrow after the text.
        let button = Button::new(&format!("{label}      "))
            .size(Size::Sm)
            .variant(ButtonVariant::Secondary)
            .show(ui);
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let arrow = egui::pos2(button.rect.right() - 14.0, button.rect.center().y);
        let color = theme::current(ui.ctx()).text_muted;
        self.icons.paint(ui, "chevron-down", arrow, 12.0, color);
        let button = button.on_hover_text(tr("Choose what shows this kind of item"));
        let mut chosen = None;
        egui::Popup::menu(&button).show(|ui| {
            ui.set_min_width(220.0);
            let t = theme::current(ui.ctx());
            let title = trf!("{kind}: always show with", kind = kind_name(&kind));
            ui.label(RichText::new(title).size(small).color(t.text_muted));
            for (id, name) in &options {
                if ui.radio(*id == shown, name).clicked() {
                    chosen = Some(id.clone());
                    ui.close();
                }
            }
        });
        if let Some(id) = chosen {
            self.preview_with(&kind, Some(&id));
        }
        ui.add_space(4.0);
    }

    /// The kinds with something to choose: several plugins, or a repository and one.
    fn viewer_rows(&self) -> Vec<Row> {
        let mut kinds: std::collections::BTreeSet<String> = self
            .enabled_plugins()
            .flat_map(|p| p.manifest.previewers.iter().flat_map(|v| &v.extensions))
            .map(|e| e.to_lowercase())
            .collect();
        kinds.extend([FOLDERS.to_owned(), REPOSITORIES.to_owned()]);
        let mut rows: Vec<Row> = Vec::new();
        for kind in kinds {
            let chosen = self.settings.preview_with.get(&kind).cloned();
            let Viewers { kind, plugins } = self.viewers_of(kind);
            let least = if kind == REPOSITORIES { 1 } else { 2 };
            if plugins.is_empty() || (plugins.len() < least && chosen.is_none()) {
                continue;
            }
            match rows
                .iter_mut()
                .find(|r| r.plugins == plugins && r.chosen == chosen && !r.is_folders())
            {
                Some(row) if !kind.starts_with('/') => row.kinds.push(kind),
                _ => rows.push(Row {
                    kinds: vec![kind],
                    plugins,
                    chosen,
                }),
            }
        }
        rows
    }

    /// The part of Settings › Plugins with what shows each kind.
    pub(crate) fn ui_viewer_settings(&mut self, ui: &mut egui::Ui) {
        let rows = self.viewer_rows();
        if rows.is_empty() {
            return;
        }
        let t = theme::current(ui.ctx());
        let small = crate::fonts::size(ui.ctx(), 12.0);
        ui.add_space(10.0);
        Label::new(tr("What shows each kind")).strong().show(ui);
        let note = tr("When several plugins can show the same files. You can also choose in the previewer.");
        ui.label(RichText::new(note).size(small).color(t.text_muted));
        ui.add_space(4.0);
        let mut change = None;
        for row in &rows {
            let names: Vec<String> = row.kinds.iter().map(|k| kind_name(k)).collect();
            let label = crate::help::short_list(&names, 6);
            let first = row.plugins.first().map_or("", |(_, name)| name);
            let mut options = vec![(None, trf!("Automatic ({name})", name = first))];
            options.extend(row.plugins.iter().map(|(id, name)| (Some(id.clone()), name.clone())));
            options.push((Some(FERRET.to_owned()), tr("Ferret's own preview").to_owned()));
            // The one chosen may be off now.
            let mut at_option = options.iter().position(|(id, _)| *id == row.chosen).unwrap_or(0);
            let labels: Vec<(usize, String)> = options.iter().map(|(_, n)| n.clone()).enumerate().collect();
            let picked = ui
                .horizontal(|ui| {
                    let (rect, r) = ui.allocate_exact_size(egui::vec2(200.0, 26.0), egui::Sense::hover());
                    let font = crate::fonts::proportional(ui.ctx(), 13.0);
                    let text = crate::fonts::one_line(ui, &label, font, t.text, rect.width() - 8.0);
                    let at = egui::pos2(rect.left(), rect.center().y - text.size().y / 2.0);
                    ui.painter().galley(at, text, t.text);
                    r.on_hover_text(names.join(", "));
                    Select::new(&label, &mut at_option, &labels).width(260.0).show(ui)
                })
                .inner;
            if picked && let Some((id, _)) = options.get(at_option) {
                change = Some((row.kinds.clone(), id.clone()));
            }
        }
        if let Some((kinds, id)) = change {
            for kind in kinds {
                self.preview_with(&kind, id.as_deref());
            }
        }
        ui.add_space(8.0);
    }
}

impl Row {
    fn is_folders(&self) -> bool {
        self.kinds.iter().any(|k| k.starts_with('/'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(kind_of(tmp.path(), true), FOLDERS);
        std::fs::create_dir(tmp.path().join(".git")).unwrap();
        assert_eq!(kind_of(tmp.path(), true), REPOSITORIES);
        assert_eq!(kind_of(Path::new("/a/B.CSV"), false), "csv");
        assert_eq!(kind_of(Path::new("/a/Dockerfile"), false), "dockerfile");
    }
}
