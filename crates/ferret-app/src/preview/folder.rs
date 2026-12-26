//! Folder listing preview and EXIF / media stream details under the previewer.
use std::path::PathBuf;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText};
use crisol::theme;
use ferret_core::format;
use ferret_core::i18n::tr;
use ferret_core::preview;
use ferret_core::trf;

pub(super) enum PreviewAction {
    OpenFile(PathBuf),
    LaunchFolder {
        path: PathBuf,
        label: String,
        rect: egui::Rect,
    },
}

/// EXIF or stream details under the preview, with Copy all and a map link for GPS.
pub(super) fn media_details(
    ui: &mut egui::Ui,
    icons: &mut crisol::Icons,
    info: &ferret_core::media::MediaInfo,
    width: f32,
) {
    let t = theme::current(ui.ctx());
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Details")).strong());
        ui.spacing_mut().item_spacing.x = 2.0;
        if IconButton::new("copy", tr("Copy all"))
            .size(IconButtonSize::Small)
            .show(ui, icons)
            .clicked()
        {
            ui.ctx().copy_text(info.to_text());
        }
        if let Some(url) = info.map_link()
            && IconButton::new("map", tr("Open map"))
                .size(IconButtonSize::Small)
                .show(ui, icons)
                .on_hover_text(&url)
                .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    });
    let mut section = "";
    egui::Grid::new("media-details")
        .num_columns(2)
        .spacing([10.0, 2.0])
        .show(ui, |ui| {
            for (s, k, v) in &info.rows {
                if s != section {
                    section = s;
                    ui.label(
                        RichText::new(s)
                            .color(t.accent)
                            .size(crate::fonts::size(ui.ctx(), 11.0)),
                    );
                    ui.end_row();
                }
                ui.label(
                    RichText::new(k)
                        .color(t.text_muted)
                        .size(crate::fonts::size(ui.ctx(), 11.0)),
                );
                let text = RichText::new(v).size(crate::fonts::size(ui.ctx(), 11.5));
                ui.scope(|ui| {
                    // Long values go on under themselves, not out of the panel.
                    ui.set_max_width((width - 130.0).max(80.0));
                    ui.add(egui::Label::new(text).wrap());
                });
                ui.end_row();
            }
        });
}

pub(super) fn show_folder_preview(
    ui: &mut egui::Ui,
    icons: &mut crisol::Icons,
    sizes: &crate::sizes::Sizes,
    light: bool,
    items: u64,
    entries: &[preview::FolderEntry],
    t: &crisol::Theme,
) -> Option<PreviewAction> {
    let mut action = None;
    let width = ui.available_width();
    let header_h = 18.0f32.max((crate::fonts::size(ui.ctx(), 11.0) * 1.6).round());
    let (hrect, _) = ui.allocate_exact_size(egui::vec2(width, header_h), egui::Sense::hover());
    let small_font = crate::fonts::proportional(ui.ctx(), 11.0);
    let name_hdr = crate::fonts::one_line(ui, tr("Name"), small_font.clone(), t.text_muted, width * 0.5);
    ui.painter().galley(
        egui::pos2(hrect.left() + 24.0, hrect.center().y - name_hdr.size().y * 0.5),
        name_hdr,
        t.text_muted,
    );
    let size_hdr = crate::fonts::one_line(ui, tr("Size"), small_font, t.text_muted, width * 0.4);
    ui.painter().galley(
        egui::pos2(
            hrect.right() - 4.0 - size_hdr.size().x,
            hrect.center().y - size_hdr.size().y * 0.5,
        ),
        size_hdr,
        t.text_muted,
    );
    ui.painter().hline(
        hrect.left()..=hrect.right(),
        hrect.bottom(),
        egui::Stroke::new(1.0, t.border),
    );
    ui.add_space(2.0);
    let row_h = 24.0f32.max((crate::fonts::size(ui.ctx(), 12.5) * 1.9).round());
    let name_font = crate::fonts::proportional(ui.ctx(), 12.5);
    let mono_font = crate::fonts::monospace(ui.ctx(), 11.5);
    let radius = crisol::style::get(ui.ctx()).control();

    for entry in entries {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, row_h), egui::Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, radius, t.hover);
            if entry.is_dir {
                let bar = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 1.0, rect.top() + 4.0),
                    egui::vec2(2.5, rect.height() - 8.0),
                );
                ui.painter().rect_filled(bar, 1.5, t.accent);
            }
        }
        let icon_id = if entry.is_dir {
            icons.material.folder_icon(&entry.name, false, false, light)
        } else {
            icons.material.file_icon(&entry.path, light)
        };
        if let Some(tex) = icons.material.texture_sized(ui.ctx(), &icon_id, light, 16.0) {
            let icon_rect =
                egui::Rect::from_center_size(egui::pos2(rect.left() + 12.0, rect.center().y), egui::vec2(16.0, 16.0));
            ui.painter().image(
                tex.id(),
                icon_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        let hint_w = if resp.hovered() && entry.is_dir { 16.0 } else { 0.0 };
        if hint_w > 0.0 {
            icons.paint(
                ui,
                "external-link",
                egui::pos2(rect.right() - 10.0, rect.center().y),
                12.0,
                t.accent,
            );
        }
        let size_str = if entry.is_dir {
            sizes
                .totals(&entry.path)
                .map(|tot| format::size(tot.bytes))
                .or_else(|| entry.items.map(format::items))
                .unwrap_or_default()
        } else {
            format::size(entry.size)
        };
        let size_g = crate::fonts::one_line(ui, &size_str, mono_font.clone(), t.text_muted, (width * 0.4).max(32.0));
        let size_w = size_g.size().x;
        ui.painter().galley(
            egui::pos2(
                rect.right() - 4.0 - hint_w - size_w,
                rect.center().y - size_g.size().y * 0.5,
            ),
            size_g,
            t.text_muted,
        );
        let name_max = (rect.width() - 34.0 - hint_w - size_w - 8.0).max(20.0);
        let name_g = crate::fonts::one_line(ui, &entry.name, name_font.clone(), t.text, name_max);
        ui.painter().galley(
            egui::pos2(rect.left() + 25.0, rect.center().y - name_g.size().y * 0.5),
            name_g,
            t.text,
        );
        let acc_name = trf!("{name} (preview)", name = entry.name);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &acc_name));
        let resp = if entry.is_dir {
            resp.on_hover_text(tr("Double-click to open in a new window"))
        } else {
            resp
        };
        if resp.double_clicked() {
            action = Some(if entry.is_dir {
                PreviewAction::LaunchFolder {
                    path: entry.path.clone(),
                    label: entry.name.clone(),
                    rect,
                }
            } else {
                PreviewAction::OpenFile(entry.path.clone())
            });
        }
    }

    if items > entries.len() as u64 {
        ui.add_space(4.0);
        ui.label(
            RichText::new(trf!("… and {u64} more", u64 = items - entries.len() as u64))
                .color(t.text_muted)
                .size(crate::fonts::size(ui.ctx(), 11.5)),
        );
    }
    action
}
