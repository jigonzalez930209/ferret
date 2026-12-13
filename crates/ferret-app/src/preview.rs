//! The right-hand previewer. Loading runs on a worker per selection; changing the
//! selection drops (and so cancels) the previous job.
use std::path::PathBuf;
use std::time::Duration;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, ColorImage, RichText, TextureHandle, TextureOptions};
use crisol::theme;
use ferret_core::format;
use ferret_core::preview::{self, MdBlock, Preview};
use ferret_core::props::{self, Properties};
use ferret_core::worker::{self, Job};
use ferret_plugins::Plugin;

use crate::app::App;
use crate::commands::Command;

pub enum Body {
    Core(Preview),
    Plugin { name: String, text: String },
}

pub struct Loaded {
    pub props: Properties,
    pub body: Result<Body, String>,
}

#[derive(Default)]
pub struct PreviewState {
    pub path: Option<PathBuf>,
    pub dark: bool,
    job: Option<Job<Loaded>>,
    pub loaded: Option<Loaded>,
    texture: Option<TextureHandle>,
}

fn load(path: PathBuf, dark: bool, plugin: Option<Plugin>, cancel: &worker::Cancel) -> Option<Loaded> {
    let props = props::properties(&path).ok()?;
    let body = match plugin {
        Some(p) if !props.is_dir => p
            .render_preview(&path, Duration::from_secs(10))
            .map(|r| Body::Plugin {
                name: p.manifest.name.clone(),
                text: r.text.unwrap_or_default(),
            })
            .map_err(|e| e.to_string()),
        _ => preview::load(&path, dark, 600, cancel)
            .map(Body::Core)
            .map_err(|e| e.to_string()),
    };
    Some(Loaded { props, body })
}

impl App {
    /// Starts a preview job when the single selected path changed.
    pub fn preview_follow_selection(&mut self) {
        if !self.settings.show_preview {
            return;
        }
        let target = match self.tab().selected_paths().as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        };
        let dark = self.is_dark();
        if target == self.preview.path && dark == self.preview.dark {
            return;
        }
        self.preview.path = target.clone();
        self.preview.dark = dark;
        self.preview.loaded = None;
        self.preview.texture = None;
        self.preview.job = target.map(|path| {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_owned();
            let plugin = self.enabled_plugins().find(|p| p.previews(&ext)).cloned();
            worker::spawn("preview", self.waker.clone(), move |out, cancel| {
                if let Some(loaded) = load(path, dark, plugin, cancel)
                    && !cancel.is_cancelled()
                {
                    out.send(loaded);
                }
            })
        });
    }

    pub fn preview_poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.preview.job else { return };
        let Some(loaded) = job.drain().pop() else { return };
        self.preview.job = None;
        if let Ok(Body::Core(Preview::Image(img))) = &loaded.body {
            let color = ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
            self.preview.texture = Some(ctx.load_texture("ferret-preview", color, TextureOptions::LINEAR));
        }
        self.preview.loaded = Some(loaded);
    }

    pub fn ui_preview(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let t = theme::current(ui.ctx());
        ui.horizontal(|ui| {
            Label::new("Previewer").strong().show(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new("Space")
                        .font(crate::fonts::monospace(ui.ctx(), 11.0))
                        .color(t.text_muted),
                );
            });
        });
        ui.separator();
        let selection = self.tab().selected.len();
        let Some(loaded) = &self.preview.loaded else {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                if self.preview.job.is_some() {
                    ui.spinner();
                } else {
                    let msg = if selection > 1 {
                        format!("{selection} items selected")
                    } else {
                        "Select a file to preview".into()
                    };
                    ui.label(RichText::new(msg).color(t.text_muted));
                }
            });
            return commands;
        };
        let p = &loaded.props;
        ui.label(RichText::new(&p.name).strong().size(crate::fonts::size(ui.ctx(), 15.0)));
        let kind = if p.is_dir {
            "Folder".to_owned()
        } else {
            format!("{} · {}", format::size(p.size), p.mime)
        };
        ui.label(
            RichText::new(kind)
                .color(t.text_muted)
                .size(crate::fonts::size(ui.ctx(), 12.0)),
        );
        ui.add_space(6.0);
        let body_height = (ui.available_height() - 150.0).max(120.0);
        let mut action: Option<PreviewAction> = None;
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
                scroll.auto_shrink([false, false]).show(ui, |ui| match &loaded.body {
                    Err(e) => {
                        ui.label(RichText::new(e).color(t.text_muted));
                    }
                    Ok(Body::Plugin { name, text }) => {
                        ui.label(
                            RichText::new(format!("via {name}"))
                                .size(crate::fonts::size(ui.ctx(), 11.0))
                                .color(t.text_muted),
                        );
                        ui.label(RichText::new(text).font(crate::fonts::monospace(ui.ctx(), 12.0)));
                    }
                    Ok(Body::Core(Preview::Folder { items, entries })) => {
                        action = show_folder_preview(ui, &mut self.icons, &self.sizes, light, *items, entries, &t);
                    }
                    Ok(Body::Core(body)) => show_body(ui, body, self.preview.texture.as_ref(), t.text_muted),
                });
            });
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
                    ui.label(RichText::new(v).font(crate::fonts::monospace(ui.ctx(), 12.0)));
                    ui.end_row();
                };
                if !p.is_dir {
                    row(ui, "Size", format::size(p.size));
                }
                row(
                    ui,
                    "Permissions",
                    format!(
                        "{} ({:04o})",
                        format::mode_string(p.mode, p.is_dir, p.is_symlink),
                        p.mode
                    ),
                );
                if let Some(m) = p.modified {
                    row(ui, "Modified", format::absolute(m));
                }
                if let Some(target) = &p.link_target {
                    row(ui, "Link to", target.display().to_string());
                }
            });
        ui.add_space(8.0);
        let path = p.path.clone();
        ui.horizontal(|ui| {
            if Button::new("Details")
                .variant(ButtonVariant::Secondary)
                .show(ui)
                .clicked()
            {
                commands.push(Command::Details);
            }
            if Button::new("Open").variant(ButtonVariant::Primary).show(ui).clicked() {
                commands.push(Command::Open(path));
            }
        });
        commands
    }
}

fn show_body(ui: &mut egui::Ui, body: &Preview, texture: Option<&TextureHandle>, muted: Color32) {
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
                    RichText::new("… preview truncated")
                        .color(muted)
                        .size(crate::fonts::size(ui.ctx(), 11.0)),
                );
            }
        }
        Preview::Markdown(blocks) => {
            for block in blocks {
                match block {
                    MdBlock::Heading(level, text) => {
                        let size = match level {
                            1 => 20.0,
                            2 => 17.0,
                            _ => 15.0,
                        };
                        ui.label(RichText::new(text).strong().size(size));
                    }
                    MdBlock::Paragraph(text) => {
                        ui.label(text);
                    }
                    MdBlock::Item(depth, text) => {
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(f32::from(*depth) * 12.0);
                            ui.label(format!("•  {text}"));
                        });
                    }
                    MdBlock::Quote(text) => {
                        ui.label(RichText::new(text).italics().color(muted));
                    }
                    MdBlock::Code(text) => {
                        ui.label(RichText::new(text).font(crate::fonts::monospace(ui.ctx(), 12.0)));
                    }
                    MdBlock::Rule => {
                        ui.separator();
                    }
                }
                ui.add_space(4.0);
            }
        }
        Preview::Image(img) => {
            if let Some(tex) = texture {
                let size = tex.size_vec2();
                let scale = (ui.available_width() / size.x).min(1.0);
                ui.image((tex.id(), size * scale));
            }
            ui.label(
                RichText::new(format!("{} × {} px", img.source_width, img.source_height))
                    .size(crate::fonts::size(ui.ctx(), 11.0))
                    .color(muted),
            );
        }
        Preview::Binary { head } => {
            ui.label(RichText::new("Binary file").color(muted));
            ui.label(RichText::new(head).font(crate::fonts::monospace(ui.ctx(), 11.0)));
        }
        Preview::Folder { .. } => {}
    }
}

enum PreviewAction {
    OpenFile(PathBuf),
    LaunchFolder {
        path: PathBuf,
        label: String,
        rect: egui::Rect,
    },
}

fn show_folder_preview(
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
    let name_hdr = crate::fonts::one_line(ui, "Name", small_font.clone(), t.text_muted, width * 0.5);
    ui.painter().galley(
        egui::pos2(hrect.left() + 24.0, hrect.center().y - name_hdr.size().y * 0.5),
        name_hdr,
        t.text_muted,
    );
    let size_hdr = crate::fonts::one_line(ui, "Size", small_font, t.text_muted, width * 0.4);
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
        let acc_name = format!("{} (preview)", entry.name);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &acc_name));
        let resp = if entry.is_dir {
            resp.on_hover_text("Double-click to open in a new window")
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
            RichText::new(format!("… and {} more", items - entries.len() as u64))
                .color(t.text_muted)
                .size(crate::fonts::size(ui.ctx(), 11.5)),
        );
    }
    action
}
