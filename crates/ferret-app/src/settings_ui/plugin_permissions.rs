//! What every plugin may do, in one table: to look over, and to take away from several at once.
use std::collections::BTreeSet;

use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::trf;
use ferret_plugins::{Permission, sandbox};

use crate::app::App;
use crate::button::Button;
use crate::plugin_v2::permission_name;

/// Those that are asked for, with the head of their column.
fn columns() -> [(Permission, &'static str); 3] {
    [
        (Permission::Write, tr("Change files")),
        (Permission::Network, tr("Internet")),
        (Permission::Exec, tr("Other programs")),
    ]
}

/// Memory to choose from, in MB.
const MEMORY: [u64; 6] = [256, 512, 1024, 2048, 4096, 8192];

fn memory_text(mb: u64) -> String {
    match mb {
        0 => tr("No limit").to_owned(),
        mb if mb % 1024 == 0 => format!("{} GB", mb / 1024),
        mb => format!("{mb} MB"),
    }
}

/// What the sandbox does here, and what it cannot do.
pub(super) fn what_the_sandbox_does(on: bool) -> &'static str {
    if !sandbox::available() {
        tr(
            "There is no sandbox here: a plugin that is enabled can do what any program can. What is not \
             allowed is only not asked of it.",
        )
    } else if !on {
        tr("The sandbox is off: a plugin that is enabled can do what any program can.")
    } else if !sandbox::cuts_network() {
        tr(
            "The sandbox stops the plugins that are not allowed to change files or run other programs. On \
             Windows it cannot take the internet away from them, and those that may run other programs can \
             change files with them.",
        )
    } else if !sandbox::enforces_exec() {
        tr("The sandbox does not let them change files or use the internet unless they are allowed to.")
    } else {
        tr("What is not allowed here is stopped by the sandbox.")
    }
}

impl App {
    pub(super) fn ui_plugin_permissions(&mut self, ui: &mut egui::Ui) {
        let t = theme::current(ui.ctx());
        let small = crate::fonts::size(ui.ctx(), 11.5);
        let muted = |text: &str| RichText::new(text).size(small).color(t.text_muted);
        ui.label(muted(what_the_sandbox_does(self.settings.plugin_sandbox)));
        ui.label(muted(tr(
            "Memory limit: the most memory each plugin may use while it runs.",
        )));
        ui.add_space(6.0);
        let mut plugins = self.plugins.clone();
        // First those with something to look at.
        plugins.sort_by_key(|p| p.manifest.consent_needed().is_empty());
        if plugins.is_empty() {
            ui.label(muted(tr(
                "No plugins found. Open the Marketplace tab to install official plugins.",
            )));
            return;
        }
        let kept = ui.scope_id().with("chosen-plugins");
        let mut chosen: BTreeSet<String> = ui.data(|d| d.get_temp(kept)).unwrap_or_default();
        chosen.retain(|id| plugins.iter().any(|p| p.manifest.id == *id));
        let asks: Vec<&str> = plugins
            .iter()
            .filter(|p| !p.manifest.consent_needed().is_empty())
            .map(|p| p.manifest.id.as_str())
            .collect();
        ui.horizontal_wrapped(|ui| {
            let mut all = !asks.is_empty() && asks.iter().all(|id| chosen.contains(*id));
            let label = tr("All that ask for something");
            if ui
                .add_enabled(!asks.is_empty(), egui::Checkbox::new(&mut all, label))
                .changed()
            {
                chosen.clear();
                if all {
                    chosen.extend(asks.iter().map(|id| (*id).to_owned()));
                }
            }
            let label = trf!("Allow all ({n})", n = chosen.len());
            let allow = Button::new(&label).size(Size::Sm);
            let allow = ui.add_enabled_ui(!chosen.is_empty(), |ui| allow.show(ui)).inner;
            if allow.on_hover_text(tr("Everything each of them asks for")).clicked() {
                for p in plugins.iter().filter(|p| chosen.contains(&p.manifest.id)) {
                    self.set_plugin_grants(&p.manifest.id, &p.manifest.consent_needed());
                }
                chosen.clear();
            }
            let label = trf!("Take all away ({n})", n = chosen.len());
            let revoke = Button::new(&label).size(Size::Sm).variant(ButtonVariant::Destructive);
            let revoke = ui.add_enabled_ui(!chosen.is_empty(), |ui| revoke.show(ui)).inner;
            if revoke
                .on_hover_text(tr("They stay enabled, without any permission"))
                .clicked()
            {
                for id in std::mem::take(&mut chosen) {
                    self.set_plugin_grants(&id, &[]);
                }
            }
        });
        ui.add_space(6.0);
        egui::ScrollArea::horizontal().show(ui, |ui| {
            egui::Grid::new("plugin-permissions")
                .num_columns(5)
                .striped(true)
                .spacing([10.0, 6.0])
                .show(ui, |ui| {
                    ui.label(muted(tr("Plugin")));
                    for (_, title) in columns() {
                        ui.label(muted(title));
                    }
                    ui.label(muted(tr("Memory limit")));
                    ui.end_row();
                    for p in &plugins {
                        self.ui_permissions_of(ui, p, &mut chosen);
                        ui.end_row();
                    }
                });
        });
        ui.data_mut(|d| d.insert_temp(kept, chosen));
    }

    fn ui_permissions_of(&mut self, ui: &mut egui::Ui, plugin: &ferret_plugins::Plugin, chosen: &mut BTreeSet<String>) {
        let t = theme::current(ui.ctx());
        let m = &plugin.manifest;
        let asked = m.consent_needed();
        let enabled = self.settings.enabled_plugins.contains(&m.id);
        let name_place = ui.horizontal(|ui| {
            let mut on = chosen.contains(&m.id);
            let name = RichText::new(&m.name).color(if enabled { t.text } else { t.text_muted });
            if asked.is_empty() {
                // As far as the names with a box.
                ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing);
                ui.label(name);
            } else if ui.checkbox(&mut on, name).changed() {
                if on {
                    chosen.insert(m.id.clone());
                } else {
                    chosen.remove(&m.id);
                }
            }
        });
        if !enabled {
            name_place.response.on_hover_text(tr("Switched off"));
        }
        let decided = self.settings.plugin_grants.get(&m.id).cloned();
        let waiting = self.not_asked(plugin);
        let has = |p: Permission| decided.iter().flatten().any(|g| g == permission_name(p));
        for (permission, title) in columns() {
            if !asked.contains(&permission) {
                ui.label(RichText::new("—").color(t.text_muted))
                    .on_hover_text(tr("It does not ask for it"));
                continue;
            }
            let mut on = has(permission);
            let label = match on {
                _ if waiting.contains(&permission) => tr("Will ask"),
                true => tr("Allowed"),
                false => tr("Not allowed"),
            };
            let hint = format!("{}: {title}", m.name);
            if ui.checkbox(&mut on, label).on_hover_text(hint).changed() {
                let now: Vec<Permission> = asked
                    .iter()
                    .copied()
                    .filter(|p| if *p == permission { on } else { has(*p) })
                    .collect();
                self.set_plugin_grants(&m.id, &now);
            }
        }
        let own = self.settings.plugin_memory.get(&m.id).copied();
        let same = trf!("As all ({size})", size = memory_text(self.settings.plugin_memory_mb));
        let mut now = own;
        ui.add_enabled_ui(sandbox::available() && self.settings.plugin_sandbox, |ui| {
            egui::ComboBox::from_id_salt(("plugin-memory", &m.id))
                .width(64.0)
                .selected_text(memory_text(own.unwrap_or(self.settings.plugin_memory_mb)))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut now, None, &same);
                    for mb in MEMORY.into_iter().chain([0]) {
                        ui.selectable_value(&mut now, Some(mb), memory_text(mb));
                    }
                });
        });
        if now != own {
            match now {
                Some(mb) => self.settings.plugin_memory.insert(m.id.clone(), mb),
                None => self.settings.plugin_memory.remove(&m.id),
            };
            self.save_settings();
            self.apply_plugin_policies();
        }
    }
}
