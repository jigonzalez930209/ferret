//! Windows-style "My PC" workspace: quick-access places, elevated device cards
//! with shadowed storage bars, and a selected-device folder Treemap in Details.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::{Path, PathBuf};

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, CornerRadius, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use crisol::theme;
use ferret_core::format;
use ferret_core::places::{DriveKind, Volume};
use ferret_core::treemap::{Cell, squarify};

use crate::app::App;
use crate::commands::Command;
use crate::dnd::{DropAction, PRIORITY_ITEM};
use crate::map::folder_color;
use crate::menu::Menu;
use crate::tab::Location;

/// Soft two-layer elevation shadow beneath cards.
pub fn paint_card_shadow(painter: &egui::Painter, rect: Rect, radius: impl Into<CornerRadius>, dark: bool) {
    if painter
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::unique("ferret-flat-shadows")))
        .unwrap_or(false)
    {
        return;
    }
    let radius = radius.into();
    let (a1, a2) = if dark { (48, 28) } else { (22, 12) };
    painter.rect_filled(
        rect.translate(vec2(0.0, 2.0)).expand(1.0),
        radius,
        Color32::from_black_alpha(a2),
    );
    painter.rect_filled(rect.translate(vec2(0.0, 1.0)), radius, Color32::from_black_alpha(a1));
}

/// Disk meter: a flat pill. No drop shadow and no gloss — those read as a second
/// bar stuck to the real one.
pub fn paint_storage_bar(ui: &mut egui::Ui, rect: Rect, used_fraction: f32, _dark: bool) {
    let t = theme::current(ui.ctx());
    let used = used_fraction.clamp(0.0, 1.0);
    let radius = CornerRadius::same((rect.height() * 0.5).round().clamp(1.0, 12.0) as u8);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, t.sunken);
    painter.rect_stroke(rect, radius, Stroke::new(1.0, t.border), StrokeKind::Inside);

    let pct = (used * 100.0).round() as u32;
    let id = ui
        .scope_id()
        .with(("storage-bar", rect.left().to_bits(), rect.top().to_bits()));
    ui.interact(rect, id, Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, trf!("{pct}% used", pct = pct)));

    if used <= 0.0 || rect.width() < 2.0 {
        return;
    }
    let fill_w = (rect.width() * used).max(rect.height().min(rect.width()));
    let fill = Rect::from_min_size(rect.min, vec2(fill_w.min(rect.width()), rect.height()));
    let fill_color = if used > 0.90 {
        t.danger
    } else if used > 0.75 {
        t.warning
    } else {
        t.accent
    };
    painter.rect_filled(fill, radius, fill_color);
}

fn quick_places(app: &App) -> Vec<(String, PathBuf, &'static str)> {
    let mut out: Vec<(String, PathBuf, &'static str)> = Vec::new();
    let mut push_unique = |label: String, path: PathBuf, icon: &'static str| {
        if !out.iter().any(|(_, p, _)| p == &path) {
            out.push((label, path, icon));
        }
    };
    if let Some(home) = dirs::home_dir() {
        push_unique(tr("Home").to_owned(), home, "house");
    }
    let default_paths: Vec<PathBuf> = app.user_places.iter().map(|p| p.path.clone()).collect();
    for path in app.settings.ordered_place_paths(&default_paths) {
        if let Some(builtin) = app.user_places.iter().find(|pl| pl.path == path) {
            push_unique(builtin.label.clone(), path, builtin.icon);
        } else {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| path.display().to_string());
            push_unique(name, path, "pin");
        }
    }
    out
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        Label::new(title).size(Size::Sm).tone(Tone::Muted).show(ui);
    });
    ui.add_space(4.0);
}

fn format_pct(used: u64, total: u64) -> String {
    if total == 0 {
        return "0%".to_owned();
    }
    let pct = ((used as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0);
    format!("{pct:.0}%")
}

impl App {
    pub fn ui_mypc(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        let dark = self.is_dark();

        if ui.input(|i| i.key_pressed(egui::Key::Enter))
            && let Some(mount) = self.selected_device.clone()
        {
            commands.push(Command::Go(Location::Dir(mount)));
        }

        let total_bytes: u64 = self.volumes.iter().map(|v| v.total).sum();
        let free_bytes: u64 = self.volumes.iter().map(|v| v.free).sum();
        let places = quick_places(self);
        let volumes = self.volumes.clone();

        egui::ScrollArea::vertical()
            .id_salt("ferret-mypc-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    let icon_rect = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover()).0;
                    ui.painter()
                        .rect_filled(icon_rect, CornerRadius::same(7), t.accent.gamma_multiply(0.16));
                    self.icons.paint(ui, "monitor", icon_rect.center(), 16.0, t.accent);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(
                            RichText::new(tr("My PC"))
                                .strong()
                                .size(crate::fonts::size(ui.ctx(), 16.0))
                                .color(t.text),
                        );
                        let summary = if volumes.is_empty() {
                            tr("Scanning connected devices…").to_owned()
                        } else {
                            trf!(
                                "{n} devices  ·  {size} free of {size2}",
                                n = volumes.len(),
                                size = format::size(free_bytes),
                                size2 = format::size(total_bytes)
                            )
                        };
                        ui.label(
                            RichText::new(summary)
                                .size(crate::fonts::size(ui.ctx(), 11.5))
                                .color(t.text_muted),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if IconButton::new("refresh-cw", tr("Refresh devices (Ctrl+R)"))
                            .show(ui, &mut self.icons)
                            .clicked()
                        {
                            commands.push(Command::Refresh);
                        }
                    });
                });

                ui.add_space(10.0);

                // Quick Access & Folders section.
                if !places.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        Label::new(tr("QUICK ACCESS")).size(Size::Sm).tone(Tone::Muted).show(ui);
                    });
                    ui.add_space(4.0);

                    let avail = (ui.available_width() - 8.0).max(160.0);
                    let gap = 8.0;
                    let cols = ((avail + gap) / (168.0 + gap)).floor().max(1.0) as usize;
                    let card_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor();
                    let card_h = 48.0;

                    for chunk in places.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.add_space(4.0);
                            ui.spacing_mut().item_spacing.x = gap;
                            for (label, path, icon) in chunk {
                                self.mypc_quick_card(ui, label, path, icon, vec2(card_w, card_h), dark, commands);
                            }
                        });
                        ui.add_space(gap);
                    }
                    ui.add_space(6.0);
                }

                self.home_extras(ui, dark, commands);
                // Devices and Drives section.
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    Label::new(tr("DEVICES AND DRIVES"))
                        .size(Size::Sm)
                        .tone(Tone::Muted)
                        .show(ui);
                });
                ui.add_space(4.0);

                if volumes.is_empty() {
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.spinner();
                        ui.label(RichText::new(tr("Detecting drives…")).color(t.text_muted));
                    });
                } else {
                    let avail = (ui.available_width() - 8.0).max(240.0);
                    let gap = 10.0;
                    let cols = ((avail + gap) / (264.0 + gap)).floor().max(1.0) as usize;
                    let card_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor();
                    let card_h = 94.0;

                    for chunk in volumes.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.add_space(4.0);
                            ui.spacing_mut().item_spacing.x = gap;
                            for v in chunk {
                                self.mypc_device_card(ui, v, vec2(card_w, card_h), dark, commands);
                            }
                        });
                        ui.add_space(gap);
                    }
                }
                ui.add_space(12.0);
                self.ui_widgets(ui);
                self.ui_network_locations(ui, commands);
            });
    }

    /// Starred folders, the last files, and the tabs that were saved.
    fn home_extras(&mut self, ui: &mut egui::Ui, dark: bool, commands: &mut Vec<Command>) {
        if !self.settings.home_extras {
            return;
        }
        let starred = self.settings.favorites.clone();
        if !starred.is_empty() {
            section(ui, tr("STARRED"));
            let (gap, avail) = (8.0, (ui.available_width() - 8.0).max(160.0));
            let cols = ((avail + gap) / (168.0 + gap)).floor().max(1.0);
            let size = vec2(((avail - gap * (cols - 1.0)) / cols).floor(), 48.0);
            for chunk in starred.chunks(cols as usize) {
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    ui.spacing_mut().item_spacing.x = gap;
                    for path in chunk {
                        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                        self.mypc_quick_card(ui, &name, path, "star", size, dark, commands);
                    }
                });
                ui.add_space(gap);
            }
        }
        let recent: Vec<PathBuf> = self.history.recent_files().into_iter().take(8).collect();
        if !recent.is_empty() {
            section(ui, tr("RECENT FILES"));
            let (gap, avail) = (8.0, (ui.available_width() - 8.0).max(200.0));
            let cols = ((avail + gap) / (230.0 + gap)).floor().max(1.0);
            let size = vec2(((avail - gap * (cols - 1.0)) / cols).floor(), 48.0);
            for chunk in recent.chunks(cols as usize) {
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    ui.spacing_mut().item_spacing.x = gap;
                    for path in chunk {
                        self.mypc_file_card(ui, path, size, dark, commands);
                    }
                });
                ui.add_space(gap);
            }
        }
        if !self.settings.tab_groups.is_empty() {
            section(ui, tr("SAVED TABS"));
            ui.horizontal_wrapped(|ui| {
                ui.add_space(4.0);
                for group in &self.settings.tab_groups {
                    let button = Button::new(&group.name)
                        .size(Size::Sm)
                        .variant(ButtonVariant::Secondary);
                    if button.show(ui).clicked() {
                        commands.push(Command::OpenTabGroup(Box::new(group.clone())));
                    }
                }
            });
            ui.add_space(8.0);
        }
    }

    /// A recent file: its name over the folder it is in.
    fn mypc_file_card(&mut self, ui: &mut egui::Ui, path: &Path, size: Vec2, dark: bool, commands: &mut Vec<Command>) {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        let folder = path.parent().unwrap_or(path).to_string_lossy();
        let icon = if ferret_core::media::is_audio(path) {
            "music"
        } else if ferret_core::media::is_video(path) {
            "film"
        } else if ferret_core::preview::is_image(path) {
            "image"
        } else {
            "file"
        };
        let response = self.mypc_card(ui, &name, &folder, icon, size, dark);
        if response.on_hover_text(path.to_string_lossy()).clicked() {
            commands.push(Command::Open(path.to_path_buf()));
        }
    }

    /// The card itself: a mark, a name and a line under it.
    fn mypc_card(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        sub: &str,
        icon: &str,
        size: Vec2,
        dark: bool,
    ) -> egui::Response {
        let t = theme::current(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let radius = crisol::style::get(ui.ctx()).container();

        paint_card_shadow(ui.painter(), rect, radius, dark);
        let bg = if response.hovered() { t.hover } else { t.surface_raised };
        let stroke = if response.hovered() {
            Stroke::new(1.0, t.accent.gamma_multiply(0.75))
        } else {
            Stroke::new(1.0, t.border)
        };
        ui.painter().rect(rect, radius, bg, stroke, StrokeKind::Inside);

        let badge = Rect::from_min_size(pos2(rect.left() + 10.0, rect.center().y - 15.0), vec2(30.0, 30.0));
        ui.painter()
            .rect_filled(badge, CornerRadius::same(7), t.accent.gamma_multiply(0.14));
        self.icons.paint(ui, icon, badge.center(), 16.0, t.accent);

        let text_left = badge.right() + 10.0;
        let text_w = (rect.right() - text_left - 8.0).max(20.0);
        let name_galley = crate::fonts::one_line(ui, label, crate::fonts::proportional(ui.ctx(), 13.0), t.text, text_w);
        let sub_galley = crate::fonts::one_line(
            ui,
            sub,
            crate::fonts::proportional(ui.ctx(), 10.5),
            t.text_muted,
            text_w,
        );
        let total_text_h = name_galley.size().y + sub_galley.size().y + 1.0;
        let text_top = rect.center().y - total_text_h * 0.5;
        ui.painter().galley(pos2(text_left, text_top), name_galley, t.text);
        ui.painter().galley(
            pos2(text_left, rect.center().y + total_text_h * 0.5 - sub_galley.size().y),
            sub_galley,
            t.text_muted,
        );
        response
    }

    #[allow(clippy::too_many_arguments)]
    fn mypc_quick_card(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        path: &Path,
        icon: &str,
        size: Vec2,
        dark: bool,
        commands: &mut Vec<Command>,
    ) {
        let response = self.mypc_card(ui, label, &path.to_string_lossy(), icon, size, dark);
        let radius = crisol::style::get(ui.ctx()).container();
        let rect = response.rect;

        self.dnd.register_rect(
            ui,
            rect,
            DropAction::MoveInto(path.to_path_buf()),
            PRIORITY_ITEM,
            radius,
            label,
        );

        if response.clicked() {
            commands.push(Command::Go(Location::Dir(path.to_path_buf())));
        }
        let icons = &mut self.icons;
        response.context_menu(|ui| {
            let menu = Menu::new()
                .item(
                    "folder-open",
                    tr("Open"),
                    "",
                    Command::Go(Location::Dir(path.to_path_buf())),
                )
                .item(
                    "square-plus",
                    tr("Open in New Tab"),
                    "",
                    Command::OpenInNewTab(path.to_path_buf()),
                )
                .item(
                    "terminal",
                    tr("Open in Terminal"),
                    "",
                    Command::OpenInTerminal(Some(path.to_path_buf())),
                );
            commands.extend(menu.show(ui, icons));
        });
    }

    fn mypc_device_card(&mut self, ui: &mut egui::Ui, v: &Volume, size: Vec2, dark: bool, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        let selected = self.selected_device.as_ref() == Some(&v.mount);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let used_label = format_pct(v.used(), v.total);
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                selected,
                trf!("{what}, {used_label} used", what = v.label, used_label = used_label),
            )
        });
        let radius = crisol::style::get(ui.ctx()).container();

        paint_card_shadow(ui.painter(), rect, radius, dark);
        let bg = if selected {
            t.surface_raised
        } else if response.hovered() {
            t.hover
        } else {
            t.surface_raised
        };
        let stroke = if selected {
            Stroke::new(2.0, t.accent)
        } else if response.hovered() {
            Stroke::new(1.0, t.accent.gamma_multiply(0.65))
        } else {
            Stroke::new(1.0, t.border)
        };
        ui.painter().rect(rect, radius, bg, stroke, StrokeKind::Inside);
        if selected {
            ui.painter().rect_filled(rect, radius, t.accent.gamma_multiply(0.08));
        }

        let icon_name = match v.kind {
            DriveKind::Usb => "usb",
            DriveKind::Network => "network",
            _ => "hard-drive",
        };
        let badge = Rect::from_min_size(pos2(rect.left() + 12.0, rect.top() + 12.0), vec2(36.0, 36.0));
        ui.painter().rect_filled(
            badge,
            CornerRadius::same(8),
            if selected {
                t.accent.gamma_multiply(0.22)
            } else {
                t.accent.gamma_multiply(0.12)
            },
        );
        self.icons.paint(ui, icon_name, badge.center(), 20.0, t.accent);

        // FS badge in top-right corner.
        let fs_label = match v.kind {
            DriveKind::Unknown => v.fs_type.clone(),
            kind => format!("{} · {}", kind.label(), v.fs_type),
        };
        let fs_galley = ui
            .painter()
            .layout_no_wrap(fs_label, crate::fonts::proportional(ui.ctx(), 10.5), t.text_muted);
        let pill_w = fs_galley.size().x + 12.0;
        let pill_h = fs_galley.size().y + 4.0;
        let ejectable = matches!(v.kind, DriveKind::Usb | DriveKind::Network) || v.is_removable;
        let eject_room = if ejectable { 28.0 } else { 0.0 };
        let pill_rect = Rect::from_min_size(
            pos2(rect.right() - pill_w - 10.0 - eject_room, rect.top() + 12.0),
            vec2(pill_w, pill_h),
        );
        ui.painter().rect_filled(pill_rect, CornerRadius::same(5), t.hover);
        ui.painter().galley(
            pos2(pill_rect.left() + 6.0, pill_rect.top() + 2.0),
            fs_galley,
            t.text_muted,
        );

        // Drive label & mount path.
        let text_left = badge.right() + 10.0;
        let title_w = (pill_rect.left() - text_left - 6.0).max(24.0);
        let title_galley = crate::fonts::one_line(
            ui,
            &v.label,
            crate::fonts::proportional(ui.ctx(), 13.5),
            t.text,
            title_w,
        );
        ui.painter()
            .galley(pos2(text_left, rect.top() + 11.0), title_galley, t.text);

        let mount_str = v.mount.to_string_lossy();
        let mount_galley = crate::fonts::one_line(
            ui,
            &mount_str,
            crate::fonts::proportional(ui.ctx(), 11.0),
            t.text_muted,
            (rect.right() - text_left - 12.0).max(24.0),
        );
        ui.painter()
            .galley(pos2(text_left, rect.top() + 30.0), mount_galley, t.text_muted);

        // Tall shadowed storage bar + percentage.
        let pct_text = format_pct(v.used(), v.total);
        let pct_galley =
            ui.painter()
                .layout_no_wrap(pct_text, crate::fonts::proportional(ui.ctx(), 11.0), t.text_muted);
        let bar_top = rect.top() + 56.0;
        let bar_w = (rect.width() - 24.0 - pct_galley.size().x - 8.0).max(40.0);
        let bar_rect = Rect::from_min_size(pos2(rect.left() + 12.0, bar_top), vec2(bar_w, 11.0));
        let used_frac = if v.total > 0 {
            v.used() as f32 / v.total as f32
        } else {
            0.0
        };
        paint_storage_bar(ui, bar_rect, used_frac, dark);
        ui.painter().galley(
            pos2(
                rect.right() - 12.0 - pct_galley.size().x,
                bar_rect.center().y - pct_galley.size().y * 0.5,
            ),
            pct_galley,
            t.text_muted,
        );

        // Footer: free of total + used.
        let footer = if v.unmounted {
            trf!(
                "{size} · not mounted, double-click to open",
                size = format::size(v.total)
            )
        } else {
            trf!(
                "{size} free of {size2}",
                size = format::size(v.free),
                size2 = format::size(v.total)
            )
        };
        let footer_galley = crate::fonts::one_line(
            ui,
            &footer,
            crate::fonts::proportional(ui.ctx(), 11.0),
            t.text_muted,
            rect.width() - 24.0,
        );
        ui.painter().galley(
            pos2(rect.left() + 12.0, rect.bottom() - 21.0),
            footer_galley,
            t.text_muted,
        );

        let mut eject_clicked = false;
        if ejectable {
            let center = pos2(rect.right() - 22.0, pill_rect.center().y);
            eject_clicked = crate::chrome::eject_button(ui, &mut self.icons, center, &v.mount);
        }
        if eject_clicked {
            commands.push(Command::Eject(v.mount.clone()));
        }

        // Nothing can be dropped on a device that is not mounted yet.

        if !v.unmounted {
            self.dnd.register_rect(
                ui,
                rect,
                DropAction::MoveInto(v.mount.clone()),
                PRIORITY_ITEM,
                radius,
                &v.label,
            );
        }

        if eject_clicked {
        } else if response.double_clicked() {
            commands.push(Command::Go(Location::Dir(v.mount.clone())));
        } else if response.clicked() && !v.unmounted {
            self.selected_device = Some(v.mount.clone());
            self.sizes.measure(&v.mount, 1, false);
        }

        let icons = &mut self.icons;
        response.context_menu(|ui| {
            let menu = Menu::new()
                .item(
                    "folder-open",
                    tr("Open"),
                    "",
                    Command::Go(Location::Dir(v.mount.clone())),
                )
                .item_if(
                    !v.unmounted,
                    "square-plus",
                    tr("Open in New Tab"),
                    "",
                    Command::OpenInNewTab(v.mount.clone()),
                )
                .item_if(
                    !v.unmounted,
                    "terminal",
                    tr("Open in Terminal"),
                    "",
                    Command::OpenInTerminal(Some(v.mount.clone())),
                )
                .item_if(
                    v.kind == DriveKind::Usb,
                    "eject",
                    tr("Eject"),
                    "",
                    Command::Eject(v.mount.clone()),
                )
                .item_if(
                    ferret_core::drive_tools::offered(v),
                    "pencil",
                    tr("Rename Drive…"),
                    "",
                    Command::DriveTool(crate::drive_ui::Task::Rename, v.mount.clone()),
                )
                .item_if(
                    ferret_core::drive_tools::offered(v),
                    "eraser",
                    tr("Format…"),
                    "",
                    Command::DriveTool(crate::drive_ui::Task::Format, v.mount.clone()),
                )
                .item(
                    "copy",
                    tr("Copy Mount Point"),
                    "",
                    Command::CopyText(v.mount.to_string_lossy().into_owned()),
                )
                .separator()
                .item(
                    "chart-pie",
                    tr("Analyze Disk Usage"),
                    "",
                    Command::AnalyzeUsage(Some(v.mount.clone())),
                );
            commands.extend(menu.show(ui, icons));
        });
    }

    /// Renders the right-hand Details panel when a device is selected in My PC.
    /// Returns `true` if handled.
    pub fn ui_mypc_device_details(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) -> bool {
        if self.tab().location != Location::MyPc {
            return false;
        }
        let Some(mount) = self.selected_device.clone() else {
            return false;
        };
        let Some(vol) = self.volumes.iter().find(|v| v.mount == mount).cloned() else {
            return false;
        };

        let t = theme::current(ui.ctx());
        let dark = self.is_dark();

        ui.horizontal(|ui| {
            Label::new(tr("Device Details")).strong().show(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if IconButton::new("x", tr("Close details"))
                    .show(ui, &mut self.icons)
                    .clicked()
                {
                    self.selected_device = None;
                }
                if IconButton::new("chart-pie", tr("Open full Disk Usage Map"))
                    .show(ui, &mut self.icons)
                    .clicked()
                {
                    commands.push(Command::AnalyzeUsage(Some(vol.mount.clone())));
                }
                if Button::new(tr("Open"))
                    .size(Size::Sm)
                    .variant(ButtonVariant::Primary)
                    .show(ui)
                    .clicked()
                {
                    commands.push(Command::Go(Location::Dir(vol.mount.clone())));
                }
            });
        });
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt("ferret-mypc-details")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                // Summary card.
                let card_w = ui.available_width();
                let (card_rect, _) = ui.allocate_exact_size(vec2(card_w, 86.0), Sense::hover());
                let radius = crisol::style::get(ui.ctx()).container();
                paint_card_shadow(ui.painter(), card_rect, radius, dark);
                ui.painter().rect(
                    card_rect,
                    radius,
                    t.surface_raised,
                    Stroke::new(1.0, t.border),
                    StrokeKind::Inside,
                );

                let icon_name = if vol.is_removable { "usb" } else { "hard-drive" };
                let badge =
                    Rect::from_min_size(pos2(card_rect.left() + 10.0, card_rect.top() + 10.0), vec2(28.0, 28.0));
                ui.painter()
                    .rect_filled(badge, CornerRadius::same(6), t.accent.gamma_multiply(0.15));
                self.icons.paint(ui, icon_name, badge.center(), 16.0, t.accent);

                let name_g = crate::fonts::one_line(
                    ui,
                    &vol.label,
                    crate::fonts::proportional(ui.ctx(), 13.5),
                    t.text,
                    (card_rect.width() - 56.0).max(30.0),
                );
                ui.painter()
                    .galley(pos2(badge.right() + 8.0, card_rect.top() + 8.0), name_g, t.text);
                let sub = format!("{}  ·  {}", vol.mount.display(), vol.fs_type);
                let sub_g = crate::fonts::one_line(
                    ui,
                    &sub,
                    crate::fonts::proportional(ui.ctx(), 11.0),
                    t.text_muted,
                    (card_rect.width() - 56.0).max(30.0),
                );
                ui.painter()
                    .galley(pos2(badge.right() + 8.0, card_rect.top() + 25.0), sub_g, t.text_muted);

                let used_frac = if vol.total > 0 {
                    vol.used() as f32 / vol.total as f32
                } else {
                    0.0
                };
                let bar_rect = Rect::from_min_size(
                    pos2(card_rect.left() + 10.0, card_rect.top() + 46.0),
                    vec2((card_rect.width() - 20.0).max(40.0), 10.0),
                );
                paint_storage_bar(ui, bar_rect, used_frac, dark);

                let stats = trf!(
                    "Used {x}   ·   Free {size}   ·   Total {size2}",
                    x = format::size(vol.used()),
                    size = format::size(vol.free),
                    size2 = format::size(vol.total)
                );
                let stats_g = crate::fonts::one_line(
                    ui,
                    &stats,
                    crate::fonts::proportional(ui.ctx(), 11.0),
                    t.text_muted,
                    card_rect.width() - 20.0,
                );
                ui.painter().galley(
                    pos2(card_rect.left() + 10.0, card_rect.bottom() - 21.0),
                    stats_g,
                    t.text_muted,
                );

                ui.add_space(8.0);
                self.mypc_device_facts(ui, &vol);
                ui.add_space(10.0);
                self.mypc_treemap(ui, &vol.mount, dark, commands);
            });
        true
    }

    fn mypc_treemap(&mut self, ui: &mut egui::Ui, mount: &std::path::Path, dark: bool, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        let measuring = self.sizes.is_measuring(mount);
        if measuring {
            ui.ctx().request_repaint();
        }

        ui.horizontal(|ui| {
            Label::new(tr("FOLDER BREAKDOWN"))
                .size(Size::Sm)
                .tone(Tone::Muted)
                .show(ui);
            if measuring {
                let (dots_rect, _) = ui.allocate_exact_size(vec2(22.0, 14.0), Sense::hover());
                crate::views::loading_dots(ui, dots_rect.center(), t.accent);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if IconButton::new("refresh-cw", tr("Re-measure folders"))
                    .show(ui, &mut self.icons)
                    .clicked()
                {
                    self.sizes.measure(mount, 1, true);
                }
            });
        });
        ui.add_space(4.0);

        let mut items: Vec<(PathBuf, ferret_core::dirsize::Totals)> = self
            .sizes
            .subfolders(mount)
            .into_iter()
            .filter(|(_, tot)| tot.bytes > 0)
            .collect();
        items.sort_by_key(|b| std::cmp::Reverse(b.1.bytes));

        if items.is_empty() {
            let msg = if measuring {
                tr("Measuring folder sizes…")
            } else {
                tr("No folder sizes measured yet")
            };
            ui.label(
                RichText::new(msg)
                    .color(t.text_muted)
                    .size(crate::fonts::size(ui.ctx(), 12.0)),
            );
            return;
        }

        let total_measured: u64 = items.iter().map(|(_, tot)| tot.bytes).sum();
        let values: Vec<f64> = items.iter().map(|(_, tot)| tot.bytes as f64).collect();
        let w = ui.available_width().max(120.0);
        let h = w.clamp(185.0, 265.0);
        let (map_rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        ui.painter().rect_filled(map_rect, CornerRadius::same(6), t.surface);

        let cells = squarify(
            &values,
            Cell {
                x: map_rect.left() + 2.0,
                y: map_rect.top() + 2.0,
                w: (map_rect.width() - 4.0).max(1.0),
                h: (map_rect.height() - 4.0).max(1.0),
            },
        );

        let text_color = if dark {
            Color32::from_rgb(245, 247, 250)
        } else {
            Color32::from_rgb(24, 28, 34)
        };
        for (i, ((path, tot), cell)) in items.iter().zip(cells.iter()).enumerate() {
            let rect = Rect::from_min_size(pos2(cell.x, cell.y), vec2(cell.w, cell.h)).shrink(1.0);
            if rect.width() < 2.0 || rect.height() < 2.0 {
                continue;
            }
            let resp = ui.interact(rect, ui.scope_id().with(("mypc-treemap", i)), Sense::click());
            let base = folder_color(i, dark);
            let selected_cell = self.selected_device.is_some() && resp.has_focus();
            let hover_t = ui.ctx().animate_bool_with_time(
                resp.id.with("hover"),
                resp.hovered() || selected_cell,
                if self.theme.reduced_motion() { 0.0 } else { 0.14 },
            );
            let fill = base.gamma_multiply(1.0 + 0.18 * hover_t);
            ui.painter().rect(
                rect,
                CornerRadius::same(4),
                fill,
                Stroke::new(
                    1.0 + hover_t,
                    if hover_t > 0.0 {
                        t.accent.gamma_multiply(0.4 + 0.6 * hover_t)
                    } else {
                        Color32::from_black_alpha(if dark { 75 } else { 40 })
                    },
                ),
                StrokeKind::Inside,
            );

            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            if rect.width() >= 46.0 && rect.height() >= 22.0 {
                let g_name = crate::fonts::one_line(
                    ui,
                    &name,
                    crate::fonts::proportional(ui.ctx(), 11.0),
                    text_color,
                    rect.width() - 8.0,
                );
                ui.painter()
                    .with_clip_rect(rect)
                    .galley(pos2(rect.left() + 4.0, rect.top() + 3.0), g_name, text_color);
                if rect.height() >= 36.0 {
                    let g_sz = crate::fonts::one_line(
                        ui,
                        &format::size(tot.bytes),
                        crate::fonts::proportional(ui.ctx(), 10.0),
                        text_color.gamma_multiply(0.85),
                        rect.width() - 8.0,
                    );
                    ui.painter().with_clip_rect(rect).galley(
                        pos2(rect.left() + 4.0, rect.top() + 17.0),
                        g_sz,
                        text_color,
                    );
                }
            }
            let pct = if total_measured > 0 {
                (tot.bytes as f64 / total_measured as f64) * 100.0
            } else {
                0.0
            };
            resp.clone().on_hover_text(trf!(
                "{name}\n{size} ({pct}%) · {dirs} items",
                name = name,
                size = format::size(tot.bytes),
                pct = format!("{:.1}", pct),
                dirs = tot.files + tot.dirs
            ));
            if resp.clicked() {
                commands.push(Command::Go(Location::Dir(path.clone())));
            }
        }

        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, (path, tot)) in items.iter().take(8).enumerate() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let pct = if total_measured > 0 {
                (tot.bytes as f64 / total_measured as f64) * 100.0
            } else {
                0.0
            };
            let (row_rect, row_resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
            if row_resp.hovered() {
                ui.painter().rect_filled(row_rect, CornerRadius::same(5), t.hover);
            }
            ui.painter().rect_filled(
                Rect::from_center_size(pos2(row_rect.left() + 10.0, row_rect.center().y), vec2(9.0, 9.0)),
                CornerRadius::same(2),
                folder_color(i, dark),
            );
            let right_txt = format!("{} ({pct:.0}%)", format::size(tot.bytes));
            let right_g =
                ui.painter()
                    .layout_no_wrap(right_txt, crate::fonts::proportional(ui.ctx(), 11.0), t.text_muted);
            let name_w = (row_rect.width() - right_g.size().x - 30.0).max(20.0);
            let name_g = crate::fonts::one_line(ui, &name, crate::fonts::proportional(ui.ctx(), 11.5), t.text, name_w);
            ui.painter().galley(
                pos2(row_rect.left() + 20.0, row_rect.center().y - name_g.size().y * 0.5),
                name_g,
                t.text,
            );
            ui.painter().galley(
                pos2(
                    row_rect.right() - right_g.size().x - 6.0,
                    row_rect.center().y - right_g.size().y * 0.5,
                ),
                right_g,
                t.text_muted,
            );
            if row_resp.clicked() {
                commands.push(Command::Go(Location::Dir(path.clone())));
            }
        }
    }
}

impl App {
    /// The drive's identity and state, each value with a copy button.
    fn mypc_device_facts(&mut self, ui: &mut egui::Ui, vol: &Volume) {
        let t = theme::current(ui.ctx());
        if vol.unmounted || vol.device.is_none() {
            return;
        }
        self.load_device_info(vol);
        let Some((_, info, health)) = self.device_info.clone().filter(|(m, _, _)| *m == vol.mount) else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Reading device details…")).color(t.text_muted));
            });
            return;
        };
        ui.horizontal_wrapped(|ui| {
            let badge = |ui: &mut egui::Ui, text: &str, color: egui::Color32| {
                egui::Frame::new()
                    .fill(color.gamma_multiply(0.15))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(6, 2))
                    .show(ui, |ui| ui.label(RichText::new(text).size(11.0).color(color)));
            };
            badge(
                ui,
                if info.read_only {
                    tr("Read-only")
                } else {
                    tr("Read & write")
                },
                if info.read_only { t.warning } else { t.success },
            );
            if info.encrypted {
                badge(ui, tr("Encrypted"), t.accent);
            }
            if let Some(h) = &health {
                badge(ui, &h.summary(), if h.passed { t.success } else { t.danger });
            }
        });
        ui.add_space(4.0);
        let mut copied = None;
        let facts = [
            (tr("Device"), info.device.clone()),
            (tr("Model"), info.model.clone()),
            (tr("Serial"), info.serial.clone()),
            (tr("Label"), info.label.clone()),
            ("UUID", info.uuid.clone()),
            (tr("File system"), info.fs_type.clone()),
            (tr("Mounted at"), vol.mount.display().to_string()),
            (tr("Options"), info.options.clone()),
        ];
        // Measured once: a row must not widen the panel it sits in.
        let room = (ui.available_width() - 74.0 - 64.0).max(40.0);
        let left = egui::Layout::left_to_right(egui::Align::Center);
        for (name, value) in facts {
            if value.trim().is_empty() {
                continue;
            }
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(74.0, 18.0), left, |ui| {
                    ui.set_min_width(74.0);
                    ui.label(RichText::new(name).color(t.text_muted).size(11.5));
                });
                ui.allocate_ui_with_layout(vec2(room, 18.0), left, |ui| {
                    ui.set_min_width(room);
                    ui.add(egui::Label::new(RichText::new(&value).size(11.5)).truncate())
                        .on_hover_text(&value);
                });
                if IconButton::new("copy", &trf!("Copy {to_lowercase}", to_lowercase = name.to_lowercase()))
                    .show(ui, &mut self.icons)
                    .clicked()
                {
                    ui.ctx().copy_text(value.clone());
                    copied = Some(name);
                }
            });
        }
        if let Some(name) = copied {
            self.toasts.success(trf!("{name} copied", name = name));
        }
    }
}
