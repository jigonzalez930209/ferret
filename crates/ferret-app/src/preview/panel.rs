//! Right-hand preview panel and full-window preview lightbox (`ui_preview`, `ui_preview_lightbox`).
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText, Sense};
use crisol::theme;
use ferret_core::format;
use ferret_core::i18n::tr;
use ferret_core::preview::{self, Preview};
use ferret_core::props::Properties;
use ferret_core::settings::DEFAULT_PREVIEW_WIDTH;
use ferret_core::trf;
use ferret_plugins::PreviewBlock;

use crate::app::App;
use crate::button::Button;
use crate::commands::Command;
use crate::plugin_graph::GraphUi;
use crate::plugins::PluginTab;

use super::Body;
use super::blocks::{PAGE_BREAK, PluginFind, plugin_lines, plugin_matches, show_plugin_blocks};
use super::folder::{PreviewAction, media_details, show_folder_preview};

impl App {
    pub fn ui_preview(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let t = theme::current(ui.ctx());
        let panel_rect = ui.max_rect();
        // Inside a split the column width is a share of that pane, not the window edge.
        if self.other.is_none() {
            // Over the margin too: it is the edge one reaches for.
            let drag_rect = egui::Rect::from_min_max(
                egui::pos2(panel_rect.min.x - 8.0, panel_rect.min.y),
                egui::pos2(panel_rect.min.x + 6.0, panel_rect.max.y),
            );
            let drag_resp = ui.interact(
                drag_rect,
                ui.scope_id().with("preview-resize-handle"),
                Sense::drag() | Sense::click(),
            );
            if drag_resp.hovered() || drag_resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            let (by, ended) = crate::states::divider(ui, &drag_resp, tr("Width of the previewer"));
            if by != 0.0 {
                let window = ui.ctx().content_rect().width();
                // The panel has a margin of 8 at each side.
                let new_w = (panel_rect.width() + 16.0 - by).clamp(160.0, window) as u16;
                self.settings.preview_width = new_w;
            }
            if drag_resp.double_clicked() {
                self.settings.preview_width = DEFAULT_PREVIEW_WIDTH;
                self.save_settings();
            } else if ended {
                self.save_settings();
            }
        }

        self.preview_tools.hovered = ui.rect_contains_pointer(panel_rect);
        if self.ui_mypc_device_details(ui, &mut commands) {
            return commands;
        }

        let has_image = matches!(
            self.preview.loaded.as_ref().and_then(|l| l.body.as_ref().ok()),
            Some(Body::Core(Preview::Image(_)))
        ) || self.preview.shown.has_frames();
        let is_animated = self.preview.shown.is_animated();
        let copyable_text = self
            .preview
            .loaded
            .as_ref()
            .and_then(|l| l.body.as_ref().ok())
            .and_then(extract_copyable_text);
        let text_language = match self.preview.loaded.as_ref().and_then(|l| l.body.as_ref().ok()) {
            Some(Body::Core(Preview::Text { language, .. })) => Some(language.clone()),
            Some(Body::Plugin { blocks, .. }) => blocks.iter().find_map(|b| match b {
                PreviewBlock::Code { language, .. } => language.clone(),
                _ => None,
            }),
            _ => None,
        };
        // With Ferret's own preview the source is what is shown already.
        let own = self.settings.preview_with.get(&self.preview.viewers.kind);
        let own = own.is_some_and(|v| v == crate::viewers::FERRET);
        let source_toggle = !own && self.preview.path.as_deref().is_some_and(preview::has_source_view);
        let mut reload: Option<preview::LoadOptions> = None;
        let mut chosen_now = None;

        ui.horizontal(|ui| {
            Label::new(tr("Previewer")).strong().show(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.preview.loaded.is_some()
                    && IconButton::new("maximize-2", tr("Expand preview (Shift+Space)"))
                        .show(ui, &mut self.icons)
                        .clicked()
                {
                    commands.push(Command::TogglePreviewLightbox);
                }
                if self.preview.loaded.is_some()
                    && IconButton::new("external-link", tr("Open with default app (Ctrl+Enter)"))
                        .show(ui, &mut self.icons)
                        .clicked()
                {
                    commands.push(Command::OpenWithDefault);
                }
                if let Some(txt) = &copyable_text
                    && IconButton::new("copy", tr("Copy preview text"))
                        .show(ui, &mut self.icons)
                        .clicked()
                {
                    ui.ctx().copy_text(txt.clone());
                    self.toasts
                        .add(Toast::new(ToastKind::Success, tr("Copied preview text")));
                }
                if let (Some(txt), Some(lang)) = (&copyable_text, &text_language)
                    && IconButton::new("file-code", tr("Copy as Markdown code block"))
                        .show(ui, &mut self.icons)
                        .clicked()
                {
                    ui.ctx().copy_text(crate::preview_tools::as_markdown(lang, txt));
                    self.toasts
                        .add(Toast::new(ToastKind::Success, tr("Copied as Markdown")));
                }
                let searchable = match self.preview.loaded.as_ref().and_then(|l| l.body.as_ref().ok()) {
                    Some(Body::Core(Preview::Text { .. })) => true,
                    // Only pictures: nothing to find.
                    Some(Body::Plugin { text, blocks, lazy, .. }) => {
                        !text.is_empty() || !blocks.is_empty() || lazy.is_some()
                    }
                    _ => false,
                };
                if searchable
                    && IconButton::new("search", tr("Find in preview (Ctrl+F over the preview)"))
                        .show(ui, &mut self.icons)
                        .clicked()
                {
                    let open = self.preview_tools.search.is_some();
                    self.preview_tools.search = if open { None } else { Some(String::new()) };
                }
                if source_toggle {
                    let (icon, tip) = if self.preview.opts.source {
                        ("eye", tr("Show rendered"))
                    } else {
                        ("code", tr("Show source"))
                    };
                    if IconButton::new(icon, tip).show(ui, &mut self.icons).clicked() {
                        reload = Some(preview::LoadOptions {
                            source: !self.preview.opts.source,
                            ..self.preview.opts
                        });
                    }
                }
                if has_image && self.preview.shown.pages() == 0 && self.preview.shown.solid.is_none() {
                    self.preview.shown.ui_zoom(ui, &mut self.icons);
                }
                if is_animated {
                    let label = if self.preview.shown.paused {
                        tr("Play")
                    } else {
                        tr("Pause")
                    };
                    if Button::new(label)
                        .size(Size::Sm)
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                    {
                        self.preview.shown.paused = !self.preview.shown.paused;
                    }
                }
            });
        });
        ui.separator();
        let selection = self.tab().selected.len();
        let plugin_hint = self.plugin_hint();
        let playable = self.preview.loaded.as_ref().filter(|l| !l.props.is_dir);
        if let Some(path) = playable.map(|l| l.props.path.clone()) {
            self.ui_player(ui, &path);
        }
        let Some(loaded) = &self.preview.loaded else {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                if self.preview.job.is_some() {
                    ui.spinner();
                } else {
                    let msg = if selection > 1 {
                        trf!("{selection} items selected", selection = selection)
                    } else {
                        tr("Select a file to preview").into()
                    };
                    ui.label(RichText::new(msg).color(t.text_muted));
                }
            });
            return commands;
        };
        let p = &loaded.props;
        ui.label(RichText::new(&p.name).strong().size(crate::fonts::size(ui.ctx(), 15.0)));
        let kind = if p.is_dir {
            tr("Folder").to_owned()
        } else {
            let kind = format!("{} · {}", p.kind, format::size(p.size));
            let length = loaded.media.as_ref().and_then(|m| m.duration);
            match (&loaded.body, length) {
                (_, Some(length)) => format!("{kind} · {}", ferret_core::media::format_duration(length)),
                (Ok(Body::Core(Preview::Image(img))), _) => {
                    format!("{kind} · {} × {} px", img.source_width, img.source_height)
                }
                _ => kind,
            }
        };
        ui.label(
            RichText::new(kind)
                .color(t.text_muted)
                .size(crate::fonts::size(ui.ctx(), 12.0)),
        );
        ui.add_space(4.0);
        self.ui_viewers(ui);
        // The choice may ask for another preview.
        let Some(loaded) = &self.preview.loaded else {
            return commands;
        };
        let p = &loaded.props;
        if !self.preview.controls.is_empty() {
            let (chosen, plugin) = (&self.preview.chosen, &self.preview.controls_of);
            let none = ferret_plugins::Options::new();
            let values = if chosen.plugin == *plugin {
                &chosen.values
            } else {
                &none
            };
            chosen_now = super::controls::show(ui, &self.preview.controls, values, &mut self.preview.drafts);
        }
        if self.preview_tools.search.is_some() {
            let found = match &loaded.body {
                Ok(Body::Core(Preview::Text { lines, .. })) => {
                    crate::preview_tools::matches(lines, self.preview_tools.search.as_deref().unwrap_or(""))
                }
                Ok(Body::Plugin { .. }) if self.preview.shown.lazy.is_some() => {
                    let query = self.preview_tools.search.as_deref().unwrap_or("");
                    let lazy = self.preview.shown.lazy.as_mut();
                    lazy.map(|l| l.search(query).to_vec()).unwrap_or_default()
                }
                Ok(Body::Plugin { text, blocks, .. }) => {
                    let lines = plugin_lines(text, blocks);
                    plugin_matches(&lines, self.preview_tools.search.as_deref().unwrap_or(""))
                }
                _ => Vec::new(),
            };
            if matches!(
                &loaded.body,
                Ok(Body::Core(Preview::Text { .. })) | Ok(Body::Plugin { .. })
            ) {
                crate::preview_tools::search_bar(ui, &mut self.icons, &mut self.preview_tools, &found);
            }
        }
        if let Some(lazy) = &self.preview.shown.lazy
            && self.preview_tools.search.is_some()
            && let Some(done) = lazy.searching()
        {
            let total = lazy.len();
            let text = trf!("Searching… {done} of {total} pages", done = done, total = total);
            ui.label(
                RichText::new(text)
                    .color(t.text_muted)
                    .size(crate::fonts::size(ui.ctx(), 11.0)),
            );
        }
        let graph_menu = self.preview_graph_menu(loaded);
        if self.preview.shown.pages() > 0 {
            ui.horizontal(|ui| {
                self.preview.shown.ui_page_bar(ui, &mut self.icons);
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| self.preview.shown.ui_zoom(ui, &mut self.icons));
            });
            if let Some(fill) = &self.preview.shown.fill {
                let text = trf!("Fill in the form ({n} fields)", n = fill.len());
                if Button::new(&text).size(Size::Sm).show(ui).clicked() {
                    let first = fill.first_page();
                    self.preview.shown.turn_to(first);
                    self.preview.lightbox_open = true;
                }
            }
            // What the plugin offers for a document that is only pages.
            if let Ok(Body::Plugin {
                plugin,
                actions,
                blocks,
                ..
            }) = &loaded.body
                && blocks.is_empty()
                && !actions.is_empty()
            {
                let mut graph = GraphUi {
                    icons: &mut self.icons,
                    state: &mut self.preview.graph,
                    menu: &graph_menu,
                    event: None,
                    source: None,
                    go: None,
                    pictures: None,
                };
                if let Some(event) = graph.buttons(ui, actions) {
                    self.preview.graph.chosen = Some((plugin.clone(), loaded.props.path.clone(), event));
                    ui.ctx().request_repaint();
                }
            }
            // A match in the text takes to its page.
            if self.preview.shown.lazy.is_some() {
                if let Some(page) = self.preview_tools.scroll_to_line.take() {
                    self.preview.shown.turn_to(page);
                }
            } else if let Ok(Body::Plugin { text, blocks, .. }) = &loaded.body
                && blocks.is_empty()
                && let Some(line) = self.preview_tools.scroll_to_line.take()
            {
                let page = text.lines().take(line + 1).filter(|l| l.starts_with(PAGE_BREAK));
                self.preview.shown.turn_to(page.count());
            }
        }
        // The headings of a text take to them.
        let headings = match &loaded.body {
            Ok(Body::Plugin { blocks, .. }) => crate::contents::of_blocks(blocks),
            _ => Vec::new(),
        };
        let go = crate::contents::menu(ui, &mut self.icons, &headings, None).map(|i| i as usize);
        let rows = 1.0 + f32::from(u8::from(p.read_only)) + 2.0 * f32::from(u8::from(p.link_target.is_some()));
        // In a narrow panel the buttons take two lines.
        let buttons = if ui.available_width() < 250.0 { 100.0 } else { 68.0 };
        let body_height = (ui.available_height() - buttons - rows * 26.0).max(120.0);
        // The video itself is over this: a still of it would only be in the way.
        let in_player = self.playback.picture_of(&p.path).is_some();
        let mut to_plugins = None;
        let mut action: Option<PreviewAction> = None;
        let mut expand = false;
        let light = !self.is_dark();
        let is_folder_preview = matches!(&loaded.body, Ok(Body::Core(Preview::Folder { .. })));
        egui::Frame::new()
            .fill(t.sunken)
            .corner_radius(crisol::style::get(ui.ctx()).container())
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(body_height);
                let scroll = if is_folder_preview {
                    egui::ScrollArea::vertical()
                } else {
                    egui::ScrollArea::both()
                };
                let width = ui.available_width();
                let reads = self.preview.shown.pages() > 0 && !self.preview.lightbox_open;
                let mut scroll = scroll.auto_shrink([false, false]);
                if reads {
                    scroll = self.preview.shown.begin_scroll(ui, false, scroll);
                }
                let out = scroll.show(ui, |ui| {
                    match &loaded.body {
                        Err(e) => {
                            ui.label(RichText::new(e).color(t.text_muted));
                        }
                        Ok(Body::Plugin {
                            plugin,
                            actions,
                            text,
                            blocks,
                            ..
                        }) => {
                            let more = !blocks.is_empty();
                            let still = self.settings.reduced_motion;
                            // At full window, the pages are read there.
                            if !self.preview.lightbox_open {
                                let mut floor = !self.preview.no_floor;
                                let around = crate::solid::Around {
                                    icons: &mut self.icons,
                                    waker: &self.waker,
                                    floor: &mut floor,
                                    still,
                                    dark: !light,
                                };
                                expand |= self.preview.shown.ui_frames(ui, more, still, around);
                                self.preview.no_floor = !floor;
                            }
                            let tools = &mut self.preview_tools;
                            let query = tools.search.as_deref().unwrap_or("");
                            let lines = if query.is_empty() {
                                Vec::new()
                            } else {
                                plugin_lines(text, blocks)
                            };
                            let found = plugin_matches(&lines, query);
                            let mut find = (!found.is_empty()).then(|| PluginFind {
                                current: found.get(tools.search_index.min(found.len() - 1)).copied(),
                                lines: &lines,
                                found: &found,
                                scroll_to: &mut tools.scroll_to_line,
                            });
                            if !blocks.is_empty() {
                                let mut graph = GraphUi {
                                    icons: &mut self.icons,
                                    state: &mut self.preview.graph,
                                    menu: &graph_menu,
                                    event: None,
                                    source: grid_source(
                                        &self.plugins,
                                        plugin,
                                        &self.preview.chosen,
                                        &loaded.props.path,
                                        &self.waker,
                                    ),
                                    go,
                                    pictures: Some(&self.preview.shown.inline),
                                };
                                let pressed = graph.buttons(ui, actions);
                                show_plugin_blocks(ui, blocks, &t, find.as_mut(), Some(&mut graph));
                                if let Some(event) = graph.event.take().or(pressed) {
                                    let path = loaded.props.path.clone();
                                    self.preview.graph.chosen = Some((plugin.clone(), path, event));
                                    ui.ctx().request_repaint();
                                }
                            } else if !self.preview.shown.has_frames() && !text.is_empty() {
                                let r = ui.label(RichText::new(text).font(crate::fonts::monospace(ui.ctx(), 12.0)));
                                if let Some(find) = &mut find {
                                    find.mark(ui, 0, r.rect, t.warning);
                                }
                            }
                        }
                        Ok(Body::Core(Preview::Folder { items, entries })) => {
                            action = show_folder_preview(ui, &mut self.icons, &self.sizes, light, *items, entries, &t);
                        }
                        Ok(Body::Core(Preview::Text {
                            language,
                            lines,
                            truncated,
                        })) => {
                            to_plugins = plugin_hint_card(ui, plugin_hint.as_ref(), width);
                            let tools = &mut self.preview_tools;
                            let found = tools
                                .search
                                .as_deref()
                                .map(|q| crate::preview_tools::matches(lines, q))
                                .unwrap_or_default();
                            let current = found
                                .get(tools.search_index.min(found.len().saturating_sub(1)))
                                .copied();
                            let query = tools.search.clone();
                            if crate::preview_tools::text_body(
                                ui,
                                language,
                                lines,
                                *truncated,
                                query.as_deref(),
                                current,
                                &mut tools.scroll_to_line,
                            ) {
                                reload = Some(preview::LoadOptions {
                                    text_limit: self.preview.opts.text_limit.saturating_mul(4),
                                    ..self.preview.opts
                                });
                            }
                        }
                        Ok(Body::Core(Preview::Binary { size, .. })) => {
                            to_plugins = plugin_hint_card(ui, plugin_hint.as_ref(), width);
                            let bytes = self.preview_tools.show_bytes;
                            if !bytes {
                                nothing_to_see(ui, &mut self.icons, &loaded.props, light, width);
                            }
                            let label = if bytes {
                                tr("Hide its bytes")
                            } else {
                                tr("Show its bytes")
                            };
                            ui.allocate_ui(egui::vec2(width, 28.0), |ui| {
                                ui.vertical_centered(|ui| {
                                    let button = Button::new(label).size(Size::Sm).variant(ButtonVariant::Ghost);
                                    if button.show(ui).clicked() {
                                        self.preview_tools.show_bytes = !bytes;
                                    }
                                });
                            });
                            if bytes {
                                crate::preview_tools::hex_view(
                                    ui,
                                    &mut self.icons,
                                    &mut self.preview_tools,
                                    &loaded.props.path,
                                    *size,
                                );
                            }
                        }
                        Ok(Body::Core(Preview::Image(_))) if in_player => {}
                        Ok(Body::Core(Preview::Image(_))) => {
                            if let Some(tex) = &self.preview.texture {
                                let mut room = ui.available_size();
                                if loaded.media.is_some() {
                                    // Its details go right under it.
                                    let size = tex.resolution_vec2();
                                    room.y = room.y.min(size.y * crate::picture::fit(size, room));
                                }
                                let zoom = &mut self.preview.shown.zoom;
                                let shown =
                                    crate::picture::show(ui, tex, tr("Picture"), room, zoom, self.preview.clear);
                                expand |= shown.double_clicked();
                            }
                        }
                        Ok(Body::Core(body)) => show_body(ui, body, t.text_muted),
                    }
                    if let Some(info) = &loaded.media {
                        media_details(ui, &mut self.icons, info, width);
                    }
                });
                if reads {
                    self.preview.shown.end_scroll(out.inner_rect, out.state);
                }
            });
        if expand {
            commands.push(Command::TogglePreviewLightbox);
        }
        if let Some(tab) = to_plugins {
            if tab == PluginTab::Marketplace {
                commands.push(Command::OpenMarketplace);
            } else {
                self.settings_open = true;
                self.settings_page = crate::app::SettingsPage::Plugins;
                self.plugin_catalog.tab = tab;
            }
        }
        match action {
            Some(PreviewAction::OpenFile(target)) => commands.push(Command::Open(target)),
            Some(PreviewAction::LaunchFolder { path, label, rect }) => {
                let now = ui.input(|i| i.time);
                self.anim.ripple(rect.center(), t.accent, now);
                self.anim.start_window_launch(path, label, rect, now);
            }
            None => {}
        }
        ui.add_space(8.0);
        egui::Grid::new("preview-meta")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                let row = |ui: &mut egui::Ui, k: &str, v: String| {
                    ui.label(
                        RichText::new(k)
                            .color(t.text_muted)
                            .size(crate::fonts::size(ui.ctx(), 12.0)),
                    );
                    let text = RichText::new(v).size(crate::fonts::size(ui.ctx(), 12.0));
                    ui.scope(|ui| {
                        ui.set_max_width((panel_rect.width() - 110.0).max(80.0));
                        ui.add(egui::Label::new(text).wrap());
                    });
                    ui.end_row();
                };
                if p.read_only {
                    row(ui, tr("Changes"), tr("Read only").into());
                }
                if let Some(m) = p.modified {
                    row(ui, tr("Modified"), format::absolute(m));
                }
                if let Some(target) = &p.link_target {
                    row(ui, tr("Link to"), target.display().to_string());
                }
            });
        let path = p.path.clone();
        let copy_target = path.clone();
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if Button::new(tr("Details"))
                .size(Size::Sm)
                .variant(ButtonVariant::Secondary)
                .show(ui)
                .clicked()
            {
                commands.push(Command::Details);
            }
            if Button::new(tr("Copy path"))
                .size(Size::Sm)
                .variant(ButtonVariant::Secondary)
                .show(ui)
                .clicked()
            {
                ui.ctx().copy_text(copy_target.display().to_string());
                self.toasts.add(Toast::new(ToastKind::Success, tr("Path copied")));
            }
            if Button::new(tr("Open"))
                .size(Size::Sm)
                .variant(ButtonVariant::Primary)
                .show(ui)
                .clicked()
            {
                commands.push(Command::Open(path));
            }
        });
        if let Some(opts) = reload {
            self.reload_preview(opts);
        }
        if let Some((control, value)) = chosen_now {
            self.choose_in_preview(control, value);
        }
        commands
    }

    pub fn ui_preview_lightbox(&mut self, ctx: &egui::Context) -> Vec<Command> {
        let mut commands = Vec::new();
        if !self.preview.lightbox_open || self.ui_image_lightbox(ctx) {
            return commands;
        }
        let Some(loaded) = self.preview.loaded.clone() else {
            self.preview.lightbox_open = false;
            return commands;
        };
        let t = theme::current(ctx);
        let light = !self.is_dark();
        let headings = match &loaded.body {
            Ok(Body::Plugin { blocks, .. }) => crate::contents::of_blocks(blocks),
            _ => Vec::new(),
        };
        let mut open = true;
        let width = (ctx.content_rect().width() - 80.0).clamp(480.0, 1040.0);
        let height = (ctx.content_rect().height() - 140.0).clamp(320.0, 720.0);
        let title = loaded.props.name.clone();
        let is_folder_preview = matches!(&loaded.body, Ok(Body::Core(Preview::Folder { .. })));
        let mut action: Option<PreviewAction> = None;
        let graph_menu = self.preview_graph_menu(&loaded);
        Dialog::new("ferret-preview-lightbox", &title, &mut open)
            .close(tr("Close"))
            .width(width)
            .show(ctx, |ui| {
                ui.set_max_height(height);
                let go = crate::contents::menu(ui, &mut self.icons, &headings, None).map(|i| i as usize);
                let scroll = if is_folder_preview {
                    egui::ScrollArea::vertical()
                } else {
                    egui::ScrollArea::both()
                };
                scroll
                    .max_height(height - 16.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match &loaded.body {
                        Err(e) => {
                            ui.label(RichText::new(e).color(t.text_muted));
                        }
                        Ok(Body::Plugin {
                            plugin,
                            actions,
                            name,
                            text,
                            blocks,
                            ..
                        }) => {
                            ui.label(
                                RichText::new(trf!("via {name}", name = name))
                                    .size(crate::fonts::size(ui.ctx(), 11.0))
                                    .color(t.text_muted),
                            );
                            ui.add_space(4.0);
                            let more = !blocks.is_empty();
                            let still = self.settings.reduced_motion;
                            let mut floor = !self.preview.no_floor;
                            let around = crate::solid::Around {
                                icons: &mut self.icons,
                                waker: &self.waker,
                                floor: &mut floor,
                                still,
                                dark: !light,
                            };
                            self.preview.shown.ui_frames(ui, more, still, around);
                            self.preview.no_floor = !floor;
                            if !blocks.is_empty() {
                                let mut graph = GraphUi {
                                    icons: &mut self.icons,
                                    state: &mut self.preview.graph,
                                    menu: &graph_menu,
                                    event: None,
                                    source: grid_source(
                                        &self.plugins,
                                        plugin,
                                        &self.preview.chosen,
                                        &loaded.props.path,
                                        &self.waker,
                                    ),
                                    go,
                                    pictures: Some(&self.preview.shown.inline),
                                };
                                let pressed = graph.buttons(ui, actions);
                                show_plugin_blocks(ui, blocks, &t, None, Some(&mut graph));
                                if let Some(event) = graph.event.take().or(pressed) {
                                    let path = loaded.props.path.clone();
                                    self.preview.graph.chosen = Some((plugin.clone(), path, event));
                                    ui.ctx().request_repaint();
                                }
                            } else if !self.preview.shown.has_frames() && !text.is_empty() {
                                ui.label(RichText::new(text).font(crate::fonts::monospace(ui.ctx(), 12.0)));
                            }
                        }
                        Ok(Body::Core(Preview::Folder { items, entries })) => {
                            action = show_folder_preview(ui, &mut self.icons, &self.sizes, light, *items, entries, &t);
                        }
                        Ok(Body::Core(body)) => {
                            show_body(ui, body, t.text_muted);
                        }
                    });
            });
        match action {
            Some(PreviewAction::OpenFile(target)) => {
                self.preview.lightbox_open = false;
                commands.push(Command::Open(target));
            }
            Some(PreviewAction::LaunchFolder { path, .. }) => {
                self.preview.lightbox_open = false;
                commands.push(Command::Go(crate::tab::Location::Dir(path)));
            }
            None => {}
        }
        if !open {
            self.preview.lightbox_open = false;
        }
        commands
    }
}

/// Who has the rows of the tables of a preview.
fn grid_source<'a>(
    plugins: &'a [ferret_plugins::Plugin],
    plugin: &str,
    chosen: &'a super::Chosen,
    path: &'a std::path::Path,
    waker: &'a ferret_core::worker::Waker,
) -> Option<crate::data_grid::GridSource<'a>> {
    static NONE: ferret_plugins::Options = ferret_plugins::Options::new();
    Some(crate::data_grid::GridSource {
        plugin: plugins.iter().find(|p| p.manifest.id == plugin)?,
        path,
        options: if chosen.plugin == plugin { &chosen.values } else { &NONE },
        waker,
    })
}

fn show_body(ui: &mut egui::Ui, body: &Preview, muted: Color32) {
    match body {
        Preview::Text {
            language,
            lines,
            truncated,
        } => {
            ui.label(
                RichText::new(language)
                    .size(crate::fonts::size(ui.ctx(), 11.0))
                    .color(muted),
            );
            let mut job = egui::text::LayoutJob::default();
            for (i, line) in lines.iter().enumerate() {
                if i > 0 {
                    job.append(
                        "\n",
                        0.0,
                        egui::TextFormat::simple(crate::fonts::monospace(ui.ctx(), 12.0), muted),
                    );
                }
                for span in line {
                    let mut format = egui::TextFormat::simple(
                        crate::fonts::monospace(ui.ctx(), 12.0),
                        Color32::from_rgb(span.color[0], span.color[1], span.color[2]),
                    );
                    format.italics = span.italic;
                    job.append(&span.text, 0.0, format);
                }
            }
            ui.add(
                egui::Label::new(job)
                    .wrap_mode(egui::TextWrapMode::Extend)
                    .selectable(true),
            );
            if *truncated {
                ui.label(
                    RichText::new(tr("… preview truncated"))
                        .color(muted)
                        .size(crate::fonts::size(ui.ctx(), 11.0)),
                );
            }
        }
        // Drawn by `picture::show`.
        Preview::Image(_) => {}
        Preview::Binary { .. } => {
            ui.label(RichText::new(tr("There is no preview for this kind of file.")).color(muted));
        }
        Preview::Folder { .. } | Preview::Audio => {}
    }
}

/// The plugin that would show it better, with a button to the place where it is. Gives
/// the tab to open when it is pressed.
fn plugin_hint_card(ui: &mut egui::Ui, hint: Option<&(String, PluginTab)>, width: f32) -> Option<PluginTab> {
    let (hint, tab) = hint?;
    let t = theme::current(ui.ctx());
    let mut pressed = false;
    egui::Frame::new()
        .fill(t.surface)
        .stroke(egui::Stroke::new(1.0, t.border))
        .corner_radius(crisol::style::get(ui.ctx()).control())
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(80.0));
            let text = RichText::new(hint).size(crate::fonts::size(ui.ctx(), 12.0));
            ui.add(egui::Label::new(text).wrap());
            pressed = Button::new(tr("Settings › Plugins"))
                .size(Size::Sm)
                .variant(ButtonVariant::Outline)
                .show(ui)
                .clicked();
        });
    ui.add_space(6.0);
    pressed.then_some(*tab)
}

/// The icon of a file that only its program understands.
fn nothing_to_see(ui: &mut egui::Ui, icons: &mut crisol::Icons, props: &Properties, light: bool, width: f32) {
    let t = theme::current(ui.ctx());
    ui.allocate_ui(egui::vec2(width, 150.0), |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(20.0);
            if let Some(tex) = crate::views::color_icon(icons, ui.ctx(), &props.path, false, light, 64.0) {
                ui.image((tex.id(), egui::vec2(64.0, 64.0)));
            }
            ui.add_space(8.0);
            let text = RichText::new(tr("There is no preview for this kind of file.")).color(t.text_muted);
            ui.add(egui::Label::new(text).wrap());
        });
    });
}

fn extract_copyable_text(body: &Body) -> Option<String> {
    match body {
        Body::Core(Preview::Text { lines, .. }) => Some(
            lines
                .iter()
                .map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Body::Plugin { text, blocks, .. } => {
            if !text.is_empty() {
                return Some(text.replace(PAGE_BREAK, ""));
            }
            if blocks.is_empty() {
                return None;
            }
            let out: Vec<String> = plugin_lines(text, blocks).into_iter().map(|(_, l)| l).collect();
            Some(out.join("\n"))
        }
        _ => None,
    }
}
