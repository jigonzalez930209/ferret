//! Interactive route-map guide and per-plugin help pages (`ui_guide`).
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, Rect, RichText, Sense, Stroke, pos2, vec2};
use crisol::theme;
use ferret_core::i18n::tr;
use ferret_core::trf;

use crate::app::{App, SettingsPage};
use crate::button::Button;
use crate::commands::Command;
use crate::diagrams::{self, hue};
use crate::guide_text;
use crate::sheet::{self, Sheet, footer, note, scale, tint};

use super::{
    Guide, PAGES, PLUGINS, ROUTES, STOPS, WHATS_NEW, centered_lines, page_of, page_text, plugin_pages, recent_changes,
    to_try,
};

impl App {
    pub(super) fn ui_guide(&mut self, ctx: &egui::Context) {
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
                    ferret_plugins::sessions::close(&manifest.id);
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

    pub(super) fn open_page(&mut self, url: &str) {
        if let Err(e) = open::that_detached(url) {
            self.toasts.error(trf!("Cannot open the browser: {e}", e = e));
        }
    }
}
