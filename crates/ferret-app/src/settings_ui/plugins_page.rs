//! Installed plugins and Official Plugin Marketplace page (`page_plugins`).
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::trf;
use ferret_plugins::When;

use crate::app::App;
use crate::button::Button;

use super::{paint_truncated_title, summarize_extensions, with_place};

impl App {
    pub(super) fn page_plugins(&mut self, ui: &mut egui::Ui) {
        use crate::plugins::{MarketplaceFilter, PluginTab, is_user_installed, user_plugins_dir};

        let t = theme::current(ui.ctx());
        ui.horizontal(|ui| {
            Label::new(tr("Plugins")).strong().show(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(dir) = user_plugins_dir()
                    && IconButton::new("folder-open", tr("Open folder"))
                        .show(ui, &mut self.icons)
                        .clicked()
                {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = open::that_detached(&dir);
                }
                if IconButton::new("refresh-cw", tr("Rescan"))
                    .show(ui, &mut self.icons)
                    .clicked()
                {
                    self.rediscover_plugins();
                }
                if IconButton::new("plus", tr("New Plugin"))
                    .show(ui, &mut self.icons)
                    .on_hover_text(tr("Makes a small one that works, for you to change"))
                    .clicked()
                {
                    self.new_plugin();
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            let installed_label = trf!("Installed ({n})", n = self.plugins.len());
            for (tab, label) in [
                (PluginTab::Installed, installed_label.as_str()),
                (PluginTab::Permissions, tr("Permissions")),
                (PluginTab::Marketplace, tr("Marketplace")),
            ] {
                let variant = if self.plugin_catalog.tab == tab {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                };
                if Button::new(label).size(Size::Sm).variant(variant).show(ui).clicked() {
                    self.plugin_catalog.tab = tab;
                    if tab == PluginTab::Marketplace
                        && !self.plugin_catalog.fetched_once
                        && !self.plugin_catalog.loading
                        && !self.suppress_window_spawn
                    {
                        self.refresh_plugin_catalog();
                    }
                }
            }
        });
        ui.add_space(6.0);

        match self.plugin_catalog.tab {
            PluginTab::Installed => {
                let available = ferret_plugins::sandbox::available();
                let mut sandbox = self.settings.plugin_sandbox;
                let label = if available && !ferret_plugins::sandbox::cuts_network() {
                    tr("Run plugins in a sandbox (read-only files and no other programs unless allowed)")
                } else if available {
                    tr("Run plugins in a sandbox (read-only files, no internet unless allowed)")
                } else {
                    tr("Run plugins in a sandbox (needs bubblewrap, not found)")
                };
                if ui
                    .add_enabled(available, egui::Checkbox::new(&mut sandbox, label))
                    .on_hover_text(tr(
                        "Plugins are external programs described by plugin.toml. They run only when enabled, \
                         one request at a time, with a timeout.",
                    ))
                    .changed()
                {
                    self.settings.plugin_sandbox = sandbox;
                    self.save_settings();
                    self.apply_plugin_policies();
                }
                ui.add_space(6.0);
                if self.plugins.is_empty() {
                    ui.label(
                        RichText::new(tr(
                            "No plugins found. Open the Marketplace tab to install official plugins.",
                        ))
                        .color(t.text_muted),
                    );
                }
                if !self.plugins.is_empty() {
                    ui.add(
                        crate::fonts::field(&mut self.plugin_catalog.own_query)
                            .desired_width(f32::INFINITY)
                            .hint_text(tr("Search your plugins")),
                    );
                    ui.add_space(6.0);
                }
                let q = self.plugin_catalog.own_query.trim().to_lowercase();
                let found = |p: &ferret_plugins::Plugin| {
                    let m = &p.manifest;
                    let said = [&m.name, &m.id, &m.description];
                    let kinds = m.previewers.iter().flat_map(|v| &v.extensions);
                    q.is_empty() || said.into_iter().chain(kinds).any(|s| s.to_lowercase().contains(&q))
                };
                let plugins: Vec<_> = self.plugins.iter().filter(|p| found(p)).cloned().collect();
                let mut changed = false;
                let mut uninstall_target: Option<(String, String)> = None;
                let mut grant_change: Option<(String, Vec<ferret_plugins::Permission>)> = None;
                let mut help_of: Option<String> = None;
                let small = crate::fonts::size(ui.ctx(), 12.0);
                for p in &plugins {
                    let m = &p.manifest;
                    let removable = is_user_installed(p);
                    let on = self.settings.enabled_plugins.contains(&m.id);
                    let card_id = ui.scope_id().with(("installed-plugin-card", &m.id));
                    let prev_rect = ui.data(|d| d.get_temp::<egui::Rect>(card_id));
                    let card_hovered = prev_rect.is_some_and(|r| ui.rect_contains_pointer(r));
                    egui::Frame::new()
                        .fill(t.surface)
                        .stroke(egui::Stroke::new(1.0, t.border))
                        .corner_radius(crisol::style::get(ui.ctx()).container())
                        .inner_margin(12)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let right_reserve = 130.0 + if removable { 30.0 } else { 0.0 };
                                let color = if on { t.text } else { t.text_muted };
                                paint_truncated_title(ui, &m.name, ui.available_width() - right_reserve - 50.0, color);
                                ui.label(RichText::new(&m.version).size(small).color(t.text_muted));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let mut now = on;
                                    let state = if on { tr("On") } else { tr("Off") };
                                    if Switch::new(&mut now).label(state).show(ui) {
                                        if now {
                                            self.settings.enabled_plugins.push(m.id.clone());
                                        } else {
                                            self.settings.enabled_plugins.retain(|id| id != &m.id);
                                            ferret_plugins::sessions::close(&m.id);
                                        }
                                        changed = true;
                                    }
                                    if IconButton::new("circle-question-mark", tr("Help of this plugin"))
                                        .show(ui, &mut self.icons)
                                        .clicked()
                                    {
                                        help_of = Some(m.id.clone());
                                    }
                                    if removable {
                                        let trash = with_place(ui, card_hovered, |ui| {
                                            IconButton::new("trash-2", tr("Uninstall")).show(ui, &mut self.icons)
                                        });
                                        if trash.inner.clicked() {
                                            uninstall_target = Some((m.id.clone(), m.name.clone()));
                                        }
                                    }
                                });
                            });
                            if let Some(source) = self.settings.plugin_sources.get(&m.id) {
                                self.ui_plugin_origin(ui, Some(source));
                            }
                            if !m.description.is_empty() {
                                ui.label(RichText::new(&m.description).size(small).color(t.text_muted));
                            }
                            let asked = m.consent_needed();
                            if !asked.is_empty() {
                                let decided = self.settings.plugin_grants.get(&m.id).cloned();
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(if decided.is_some() {
                                            tr("Allowed to:")
                                        } else {
                                            tr("Will ask to:")
                                        })
                                        .size(small)
                                        .color(t.text_muted),
                                    );
                                    let has = |p: &ferret_plugins::Permission| {
                                        let name = crate::plugin_v2::permission_name(*p);
                                        decided.as_ref().is_some_and(|d| d.iter().any(|g| g == name))
                                    };
                                    for perm in &asked {
                                        let mut on = has(perm);
                                        if ui.checkbox(&mut on, crate::plugin_v2::permission_text(*perm)).changed() {
                                            let now = asked
                                                .iter()
                                                .copied()
                                                .filter(|p| if p == perm { on } else { has(p) })
                                                .collect();
                                            grant_change = Some((m.id.clone(), now));
                                        }
                                    }
                                });
                            }
                            if on {
                                self.ui_plugin_listeners(ui, p);
                            }
                            egui::CollapsingHeader::new(RichText::new(tr("Details")).size(small))
                                .id_salt(("plugin-details", &m.id))
                                .show(ui, |ui| plugin_details(ui, p, small));
                            let rect = ui.min_rect().expand(12.0);
                            ui.data_mut(|d| d.insert_temp(card_id, rect));
                        });
                    ui.add_space(6.0);
                }
                for e in &self.plugin_errors {
                    ui.label(
                        RichText::new(e)
                            .color(t.danger)
                            .size(crate::fonts::size(ui.ctx(), 11.5)),
                    );
                }
                self.ui_viewer_settings(ui);
                if let Some((id, granted)) = grant_change {
                    self.set_plugin_grants(&id, &granted);
                }
                if let Some(id) = help_of {
                    self.settings_open = false;
                    self.guide_open = Some(crate::help::Guide::of_plugin(self, &id));
                }
                if changed {
                    self.save_settings();
                    self.preview.clear_cache();
                    self.preview.path = None;
                }
                if let Some((id, name)) = uninstall_target {
                    self.uninstall_plugin(&id, &name);
                }
            }
            PluginTab::Permissions => self.ui_plugin_permissions(ui),
            PluginTab::Marketplace => {
                ui.horizontal(|ui| {
                    let right_controls = 72.0
                        + if self.plugin_catalog.query.is_empty() {
                            0.0
                        } else {
                            28.0
                        };
                    let search_w = (ui.available_width() - right_controls).max(120.0);
                    let search_resp = ui.add(
                        crate::fonts::field(&mut self.plugin_catalog.query)
                            .desired_width(search_w)
                            .hint_text(tr("Search plugins or extensions (pdf, svg, rs)…")),
                    );
                    let search_clicked = IconButton::new("search", tr("Search"))
                        .show(ui, &mut self.icons)
                        .clicked();
                    let enter_pressed = search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (search_clicked || enter_pressed)
                        && self.plugin_catalog.entries.is_empty()
                        && !self.plugin_catalog.loading
                        && !self.suppress_window_spawn
                    {
                        self.refresh_plugin_catalog();
                    }
                    if !self.plugin_catalog.query.is_empty()
                        && IconButton::new("x", tr("Clear search"))
                            .show(ui, &mut self.icons)
                            .clicked()
                    {
                        self.plugin_catalog.query.clear();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let refresh_tip = if self.plugin_catalog.loading {
                            tr("Refreshing catalog…")
                        } else {
                            tr("Refresh catalog")
                        };
                        if IconButton::new("refresh-cw", refresh_tip)
                            .show(ui, &mut self.icons)
                            .clicked()
                            && !self.plugin_catalog.loading
                        {
                            self.refresh_plugin_catalog();
                        }
                    });
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (filter, label) in [
                        (MarketplaceFilter::All, tr("All")),
                        (MarketplaceFilter::Available, tr("Available")),
                        (MarketplaceFilter::Installed, tr("Installed")),
                        (MarketplaceFilter::Updates, tr("Updates")),
                    ] {
                        if Button::new(label)
                            .size(Size::Sm)
                            .variant(if self.plugin_catalog.filter == filter {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .show(ui)
                            .clicked()
                        {
                            self.plugin_catalog.filter = filter;
                        }
                    }
                });
                ui.add_space(6.0);
                if self.plugin_catalog.loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(tr("Fetching official plugin catalog…")).color(t.text_muted));
                    });
                }
                if let Some(err) = &self.plugin_catalog.error {
                    ui.label(
                        RichText::new(err)
                            .color(t.danger)
                            .size(crate::fonts::size(ui.ctx(), 11.5)),
                    );
                }
                let updates = self.plugin_catalog.updates(&self.plugins).len();
                if updates > 0
                    && self.plugin_catalog.installing.is_none()
                    && Button::new(&trf!("Update All ({updates})", updates = updates))
                        .size(Size::Sm)
                        .show(ui)
                        .clicked()
                {
                    self.update_all_plugins();
                }
                let chosen: Vec<_> = self
                    .plugin_catalog
                    .entries
                    .iter()
                    .filter(|e| self.plugin_catalog.chosen.contains(&e.id))
                    .filter(|e| !self.plugins.iter().any(|p| p.manifest.id == e.id))
                    .cloned()
                    .collect();
                if !chosen.is_empty()
                    && self.plugin_catalog.installing.is_none()
                    && Button::new(&trf!("Install selected ({n})", n = chosen.len()))
                        .size(Size::Sm)
                        .show(ui)
                        .clicked()
                {
                    self.plugin_catalog.chosen.clear();
                    self.install_plugins(chosen);
                }
                let entries = self.plugin_catalog.filtered_entries(&self.plugins);
                let installing_id = self.plugin_catalog.installing.clone();
                if entries.is_empty() && !self.plugin_catalog.loading {
                    let empty_msg = if self.plugin_catalog.entries.is_empty() {
                        tr("Click \"Refresh\" to load official plugins from ferret-official-plugin.")
                    } else {
                        tr("No plugins match your search or filter.")
                    };
                    ui.label(
                        RichText::new(empty_msg)
                            .color(t.text_muted)
                            .size(crate::fonts::size(ui.ctx(), 11.5)),
                    );
                }
                let mut uninstall_target: Option<(String, String)> = None;
                for entry in entries {
                    let installed = self.plugins.iter().find(|p| p.manifest.id == entry.id);
                    let installed_version = installed.map(|p| p.manifest.version.clone());
                    let removable = installed.is_some_and(is_user_installed);
                    let is_installing = installing_id.as_deref() == Some(entry.id.as_str());
                    let card_id = ui.scope_id().with(("marketplace-plugin-card", &entry.id));
                    let prev_rect = ui.data(|d| d.get_temp::<egui::Rect>(card_id));
                    let card_hovered = prev_rect.is_some_and(|r| ui.rect_contains_pointer(r));
                    Card::new().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if installed_version.is_none() {
                                let mut on = self.plugin_catalog.chosen.contains(&entry.id);
                                let tick = ui
                                    .checkbox(&mut on, "")
                                    .on_hover_text(tr("Choose several to install them together"));
                                crate::states::name(ui, &tick, &trf!("Choose {name}", name = entry.name));
                                if tick.changed() {
                                    if on {
                                        self.plugin_catalog.chosen.insert(entry.id.clone());
                                    } else {
                                        self.plugin_catalog.chosen.remove(&entry.id);
                                    }
                                }
                            }
                            let right_reserve = 190.0 + if removable { 30.0 } else { 0.0 };
                            paint_truncated_title(ui, &entry.name, ui.available_width() - right_reserve - 50.0, t.text);
                            ui.label(
                                RichText::new(&entry.version)
                                    .size(crate::fonts::size(ui.ctx(), 12.0))
                                    .color(t.text_muted),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let up_to_date = installed_version.as_deref() == Some(entry.version.as_str());
                                let mut install = false;
                                if is_installing {
                                    ui.spinner();
                                } else if up_to_date {
                                    let again = with_place(ui, card_hovered, |ui| {
                                        IconButton::new("refresh-cw", tr("Reinstall plugin")).show(ui, &mut self.icons)
                                    });
                                    install = again.inner.clicked();
                                } else {
                                    let label = if installed_version.is_some() {
                                        tr("Update")
                                    } else {
                                        tr("Install")
                                    };
                                    install = Button::new(label).size(Size::Sm).show(ui).clicked();
                                }
                                if install && installing_id.is_none() {
                                    self.install_official_plugin(entry.clone());
                                }
                                if removable {
                                    let trash = with_place(ui, card_hovered && !is_installing, |ui| {
                                        IconButton::new("trash-2", tr("Uninstall plugin")).show(ui, &mut self.icons)
                                    });
                                    if trash.inner.clicked() {
                                        uninstall_target = Some((entry.id.clone(), entry.name.clone()));
                                    }
                                }
                                if let Some(ver) = &installed_version {
                                    let badge = if ver == &entry.version {
                                        tr("Installed").to_owned()
                                    } else {
                                        trf!("Update {ver} -> {version}", ver = ver, version = entry.version)
                                    };
                                    Badge::new(&badge).tone(Tone::Accent).show(ui);
                                }
                            });
                        });
                        // Only what is not ours says so: a label on every card says nothing.
                        if let Some(source) = &entry.source {
                            self.ui_plugin_origin(ui, Some(source));
                        }
                        if !entry.description.is_empty() {
                            ui.label(
                                RichText::new(&entry.description)
                                    .size(crate::fonts::size(ui.ctx(), 12.0))
                                    .color(t.text_muted),
                            );
                        }
                        if !entry.extensions.is_empty() {
                            ui.label(
                                RichText::new(trf!("Previews: {list}", list = summarize_extensions(&entry.extensions)))
                                    .size(crate::fonts::size(ui.ctx(), 12.0))
                                    .color(t.text_muted),
                            );
                        }
                        let rect = ui.min_rect().expand(10.0);
                        ui.data_mut(|d| d.insert_temp(card_id, rect));
                    });
                    ui.add_space(4.0);
                }
                self.ui_plugin_catalogs(ui);
                if let Some((id, name)) = uninstall_target {
                    self.uninstall_plugin(&id, &name);
                }
            }
        }
    }
}

/// What a plugin adds, and where it is: what is looked at once in a while.
fn plugin_details(ui: &mut egui::Ui, p: &ferret_plugins::Plugin, small: f32) {
    let t = theme::current(ui.ctx());
    let (m, language) = (&p.manifest, &p.language);
    let mut kinds: Vec<String> = Vec::new();
    for v in &m.previewers {
        if v.directories {
            kinds.push(tr("Folders").to_owned());
        }
        if !v.extensions.is_empty() {
            kinds.push(summarize_extensions(&v.extensions));
        }
    }
    // The buttons of what a plugin shows are no entries of the menu.
    let offered = m.actions.iter().filter(|a| a.when != When::Result);
    let menu: Vec<&str> = offered.clone().map(|a| a.title_in(language)).collect();
    let toolbar: Vec<&str> = offered.filter(|a| a.toolbar).map(|a| a.title_in(language)).collect();
    let widgets: Vec<&str> = m.widgets.iter().map(|w| w.title.as_str()).collect();
    let background: Vec<&str> = m.listeners.iter().map(|l| l.title_in(language)).collect();
    let line = |ui: &mut egui::Ui, text: String| {
        ui.label(RichText::new(text).size(small).color(t.text_muted));
    };
    if !kinds.is_empty() {
        line(ui, trf!("Previews: {list}", list = kinds.join(", ")));
    }
    if !menu.is_empty() {
        line(ui, trf!("In the menu: {list}", list = menu.join(", ")));
    }
    if !toolbar.is_empty() {
        line(ui, trf!("In the toolbar: {list}", list = toolbar.join(", ")));
    }
    if !widgets.is_empty() {
        line(ui, trf!("Widgets: {list}", list = widgets.join(", ")));
    }
    if !background.is_empty() {
        line(ui, trf!("In the background: {list}", list = background.join(", ")));
    }
    line(ui, p.dir.display().to_string());
}
