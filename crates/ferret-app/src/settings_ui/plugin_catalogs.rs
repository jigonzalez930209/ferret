//! The catalogs of plugins of others, in the Marketplace.
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::trf;

use crate::app::App;
use crate::button::Button;

/// What is being written for a new one.
#[derive(Clone, Default)]
struct New {
    url: String,
    key: String,
    error: Option<String>,
}

impl App {
    /// Who publishes a plugin: Ferret, or the catalog with its address.
    pub(super) fn ui_plugin_origin(&self, ui: &mut egui::Ui, source: Option<&str>) {
        ui.horizontal(|ui| match source {
            None => {
                Badge::new(tr("Official")).tone(Tone::Accent).show(ui);
            }
            Some(source) => {
                let name = trf!("Not official: {name}", name = self.catalog_name(source));
                Badge::new(&name).tone(Tone::Warning).show(ui);
            }
        });
    }

    pub(super) fn ui_plugin_catalogs(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        let small = crate::fonts::size(ui.ctx(), 11.5);
        ui.add_space(8.0);
        egui::CollapsingHeader::new(tr("Catalogs of others"))
            .id_salt("ferret-plugin-catalogs")
            .show(ui, |ui| {
                let note = tr(
                    "Nobody at Ferret looks at what they publish. Add only one that you trust: its plugins are \
                     programs. They ask for permission as the others do.",
                );
                ui.label(RichText::new(note).size(small).color(t.text_muted));
                let mut remove = None;
                for catalog in &self.settings.plugin_catalogs {
                    ui.horizontal(|ui| {
                        ui.label(&catalog.name).on_hover_text(&catalog.url);
                        if Button::new(tr("Remove"))
                            .size(Size::Sm)
                            .variant(ButtonVariant::Ghost)
                            .show(ui)
                            .clicked()
                        {
                            remove = Some(catalog.url.clone());
                        }
                    });
                }
                if let Some(url) = remove {
                    self.remove_plugin_catalog(&url);
                }
                let id = ui.scope_id().with("ferret-new-catalog");
                let mut new = ui.data(|d| d.get_temp::<New>(id)).unwrap_or_default();
                for (text, hint) in [
                    (&mut new.url, tr("Address: https://…/plugins.json")),
                    (&mut new.key, tr("Its key: 64 letters and digits")),
                ] {
                    ui.add(crate::fonts::field(text).desired_width(420.0).hint_text(hint));
                }
                if Button::new(tr("Add Catalog")).size(Size::Sm).show(ui).clicked() {
                    match self.add_plugin_catalog(&new.url, &new.key) {
                        Ok(()) => new = New::default(),
                        Err(e) => new.error = Some(e),
                    }
                }
                if let Some(error) = &new.error {
                    ui.label(RichText::new(error).size(small).color(t.danger));
                }
                ui.data_mut(|d| d.insert_temp(id, new));
            });
    }
}
