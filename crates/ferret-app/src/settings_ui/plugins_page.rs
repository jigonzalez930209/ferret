//! Installed plugins and Official Plugin Marketplace page (`page_plugins`).
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::trf;

use crate::app::App;
use crate::button::Button;

use super::{paint_truncated_title, summarize_extensions, with_place};

impl App {
    pub(super) fn page_plugins(&mut self, ui: &mut egui::Ui) {
        use crate::plugins::{MarketplaceFilter, PluginTab, is_user_installed, user_plugins_dir};

        let t = theme::current(ui.ctx());
        ui.horizontal(|ui| {
            Label::new(tr("Plugins")).strong().show(ui);
            let installed_label = trf!("Installed ({n})", n = self.plugins.len());
            if Button::new(&installed_label)
                .size(Size::Sm)
                .variant(if self.plugin_catalog.tab == PluginTab::Installed {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .show(ui)
                .clicked()
            {
                self.plugin_catalog.tab = PluginTab::Installed;
            }
            if Button::new(tr("Permissions"))
                .size(Size::Sm)
                .variant(if self.plugin_catalog.tab == PluginTab::Permissions {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .show(ui)
                .clicked()
            {
                self.plugin_catalog.tab = PluginTab::Permissions;
            }
            if Button::new(tr("Marketplace"))
                .size(Size::Sm)
                .variant(if self.plugin_catalog.tab == PluginTab::Marketplace {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .show(ui)
                .clicked()
            {
                self.plugin_catalog.tab = PluginTab::Marketplace;
                if !self.plugin_catalog.fetched_once && !self.plugin_catalog.loading && !self.suppress_window_spawn {
                    self.refresh_plugin_catalog();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(dir) = user_plugins_dir()
                    && Button::new(tr("Open folder"))
                        .size(Size::Sm)
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = open::that_detached(&dir);
                }
                if Button::new(tr("Rescan"))
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    self.rediscover_plugins();
                }
                if Button::new(tr("New Plugin"))
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .on_hover_text(tr("Makes a small one that works, for you to change"))
                    .clicked()
                {
                    self.new_plugin();
                }
            });
        });
        ui.add_space(6.0);

        match self.plugin_catalog.tab {
            PluginTab::Installed => {
                ui.label(
                    RichText::new(tr(
                        "Plugins are external programs described by plugin.toml. They run only when enabled, \
                         one request at a time, with a timeout.",
                    ))
                    .size(crate::fonts::size(ui.ctx(), 11.5))
                    .color(t.text_muted),
                );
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
                self.ui_viewer_settings(ui);
                let plugins = self.plugins.clone();
                let mut changed = false;
                let mut uninstall_target: Option<(String, String)> = None;
                let mut grant_change: Option<(String, Vec<ferret_plugins::Permission>)> = None;
                let mut help_of: Option<String> = None;
                for p in &plugins {
                    let m = &p.manifest;
                    let removable = is_user_installed(p);
                    let on = self.settings.enabled_plugins.contains(&m.id);
                    let card_id = ui.scope_id().with(("installed-plugin-card", &m.id));
                    let prev_rect = ui.data(|d| d.get_temp::<egui::Rect>(card_id));
                    let card_hovered = prev_rect.is_some_and(|r| ui.rect_contains_pointer(r));
                    let stroke = if on {
                        egui::Stroke::new(1.5, t.accent)
                    } else {
                        egui::Stroke::new(1.0, t.border)
                    };
                    egui::Frame::new()
                        .fill(t.surface)
                        .stroke(stroke)
                        .corner_radius(crisol::style::get(ui.ctx()).container())
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let right_reserve = 64.0 + if removable { 30.0 } else { 0.0 };
                                let title = format!("{}  {}", m.name, m.version);
                                paint_truncated_title(ui, &title, ui.available_width() - right_reserve, t.text);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let (eye_icon, eye_tip) = if on {
                                        ("eye", tr("Disable plugin"))
                                    } else {
                                        ("eye-off", tr("Enable plugin"))
                                    };
                                    if IconButton::new(eye_icon, eye_tip)
                                        .active(on)
                                        .show(ui, &mut self.icons)
                                        .clicked()
                                    {
                                        if on {
                                            self.settings.enabled_plugins.retain(|id| id != &m.id);
                                            ferret_plugins::sessions::close(&m.id);
                                        } else {
                                            self.settings.enabled_plugins.push(m.id.clone());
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
                                ui.label(
                                    RichText::new(&m.description)
                                        .size(crate::fonts::size(ui.ctx(), 12.0))
                                        .color(t.text_muted),
                                );
                            }
                            let asked = m.consent_needed();
                            if !asked.is_empty() {
                                let decided = self.settings.plugin_grants.get(&m.id).cloned();
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(if decided.is_some() {
                                            tr("Allowed to:")
                                        } else {
                                            tr("Will ask to:")
                                        })
                                        .size(crate::fonts::size(ui.ctx(), 11.5))
                                        .color(t.text_muted),
                                    );
                                    for perm in &asked {
                                        let name = crate::plugin_v2::permission_name(*perm);
                                        let mut on = decided.as_ref().is_some_and(|d| d.iter().any(|g| g == name));
                                        if ui.checkbox(&mut on, crate::plugin_v2::permission_text(*perm)).changed() {
                                            let mut now: Vec<ferret_plugins::Permission> = asked
                                                .iter()
                                                .copied()
                                                .filter(|p| {
                                                    decided.as_ref().is_some_and(|d| {
                                                        d.iter().any(|g| g == crate::plugin_v2::permission_name(*p))
                                                    })
                                                })
                                                .collect();
                                            if on {
                                                now.push(*perm);
                                            } else {
                                                now.retain(|p| p != perm);
                                            }
                                            grant_change = Some((m.id.clone(), now));
                                        }
                                    }
                                });
                            }
                            if on {
                                self.ui_plugin_listeners(ui, p);
                            }
                            let mut points = Vec::new();
                            for a in &m.actions {
                                let mut s = trf!("menu: {title}", title = a.title);
                                if a.toolbar {
                                    s.push_str(tr(" (toolbar)"));
                                }
                                if a.batch {
                                    s.push_str(tr(" (batch)"));
                                }
                                points.push(s);
                            }
                            for w in &m.widgets {
                                points.push(trf!("widget: {title}", title = w.title));
                            }
                            for l in &m.listeners {
                                let title = l.title_in(&p.language);
                                points.push(trf!("in the background: {title}", title = title));
                            }
                            for pv in &m.previewers {
                                let mut kinds = summarize_extensions(&pv.extensions);
                                if pv.directories {
                                    let sep = if kinds.is_empty() { "" } else { ", " };
                                    kinds = format!("folders{sep}{kinds}");
                                }
                                points.push(trf!("previews: {kinds}", kinds = kinds));
                            }
                            if !points.is_empty() {
                                ui.label(
                                    RichText::new(points.join(" · "))
                                        .font(crate::fonts::monospace(ui.ctx(), 11.0))
                                        .color(t.text_muted),
                                );
                            }
                            ui.label(
                                RichText::new(p.dir.display().to_string())
                                    .font(crate::fonts::monospace(ui.ctx(), 10.5))
                                    .color(t.text_muted),
                            );
                            let rect = ui.min_rect().expand(10.0);
                            ui.data_mut(|d| d.insert_temp(card_id, rect));
                        });
                    ui.add_space(4.0);
                }
                for e in &self.plugin_errors {
                    ui.label(
                        RichText::new(e)
                            .color(t.danger)
                            .size(crate::fonts::size(ui.ctx(), 11.5)),
                    );
                }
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
                            let badge_w = if installed_version.is_some() { 112.0 } else { 0.0 };
                            // The buttons have their place also when they are not seen: the card
                            // does not grow and nothing moves under the pointer.
                            let icons_w = if removable { 60.0 } else { 30.0 };
                            let right_reserve = badge_w + icons_w + 8.0;
                            let title = format!("{}  {}", entry.name, entry.version);
                            paint_truncated_title(ui, &title, ui.available_width() - right_reserve, t.text);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let up_to_date = installed_version.as_deref() == Some(entry.version.as_str());
                                let (icon, tip) = if up_to_date {
                                    ("refresh-cw", tr("Reinstall plugin"))
                                } else if installed_version.is_some() {
                                    ("download", tr("Update plugin"))
                                } else {
                                    ("download", tr("Install plugin"))
                                };
                                // What there is to install is always offered.
                                let seen = !is_installing && (card_hovered || !up_to_date);
                                let main =
                                    with_place(ui, seen, |ui| IconButton::new(icon, tip).show(ui, &mut self.icons));
                                if is_installing {
                                    ui.put(main.response.rect.shrink(5.0), egui::Spinner::new());
                                }
                                if main.inner.clicked() && installing_id.is_none() {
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
                                        trf!("Installed {ver}", ver = ver)
                                    } else {
                                        trf!("Update {ver} -> {version}", ver = ver, version = entry.version)
                                    };
                                    Badge::new(&badge).tone(Tone::Accent).show(ui);
                                }
                            });
                        });
                        self.ui_plugin_origin(ui, entry.source.as_deref());
                        if !entry.description.is_empty() {
                            ui.label(
                                RichText::new(&entry.description)
                                    .size(crate::fonts::size(ui.ctx(), 12.0))
                                    .color(t.text_muted),
                            );
                        }
                        if !entry.extensions.is_empty() {
                            ui.label(
                                RichText::new(trf!(
                                    "previews: {summarize_extensions}",
                                    summarize_extensions = summarize_extensions(&entry.extensions)
                                ))
                                .font(crate::fonts::monospace(ui.ctx(), 11.0))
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
