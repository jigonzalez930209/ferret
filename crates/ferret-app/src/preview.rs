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
use ferret_plugins::{Plugin, PreviewBlock, StyledSpan};

use crate::app::App;
use crate::commands::Command;

const MAX_PLUGIN_FRAMES: usize = 60;

pub struct DecodedFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub delay_ms: u32,
    pub label: Option<String>,
}

pub enum Body {
    Core(Preview),
    Plugin {
        name: String,
        text: String,
        blocks: Vec<PreviewBlock>,
        frames: Vec<DecodedFrame>,
        total_pages: Option<u32>,
    },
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
    plugin_textures: Vec<(TextureHandle, u32, Option<String>)>,
    frame_index: usize,
    anim_started: f64,
}

fn decode_frames(frames: Vec<ferret_plugins::ImageFrame>) -> Vec<DecodedFrame> {
    frames
        .into_iter()
        .take(MAX_PLUGIN_FRAMES)
        .filter_map(|frame| {
            let img = image::open(&frame.path).ok()?.to_rgba8();
            let (width, height) = img.dimensions();
            Some(DecodedFrame {
                rgba: img.into_raw(),
                width,
                height,
                delay_ms: frame.delay_ms,
                label: frame.label,
            })
        })
        .collect()
}

fn load(path: PathBuf, dark: bool, plugin: Option<Plugin>, cancel: &worker::Cancel) -> Option<Loaded> {
    let props = props::properties(&path).ok()?;
    let body = match plugin {
        Some(p) if !props.is_dir => p
            .render_preview(&path, dark, Duration::from_secs(15))
            .map(|r| Body::Plugin {
                name: p.manifest.name.clone(),
                text: r.text.unwrap_or_default(),
                blocks: r.blocks,
                frames: decode_frames(r.frames),
                total_pages: r.total_pages,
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
        self.preview.plugin_textures.clear();
        self.preview.frame_index = 0;
        self.preview.anim_started = 0.0;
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
        self.preview.plugin_textures.clear();
        self.preview.frame_index = 0;
        match &loaded.body {
            Ok(Body::Core(Preview::Image(img))) => {
                let color = ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
                self.preview.texture = Some(ctx.load_texture("ferret-preview", color, TextureOptions::LINEAR));
            }
            Ok(Body::Plugin { frames, .. }) => {
                for (i, frame) in frames.iter().enumerate() {
                    let color =
                        ColorImage::from_rgba_unmultiplied([frame.width as usize, frame.height as usize], &frame.rgba);
                    let tex = ctx.load_texture(format!("ferret-plugin-frame-{i}"), color, TextureOptions::LINEAR);
                    self.preview
                        .plugin_textures
                        .push((tex, frame.delay_ms, frame.label.clone()));
                }
                self.preview.anim_started = ctx.input(|i| i.time);
            }
            _ => {}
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
                    Ok(Body::Plugin {
                        name,
                        text,
                        blocks,
                        total_pages,
                        ..
                    }) => {
                        ui.label(
                            RichText::new(format!("via {name}"))
                                .size(crate::fonts::size(ui.ctx(), 11.0))
                                .color(t.text_muted),
                        );
                        ui.add_space(4.0);
                        show_plugin_frames(
                            ui,
                            &self.preview.plugin_textures,
                            &mut self.preview.frame_index,
                            self.preview.anim_started,
                            *total_pages,
                            self.settings.reduced_motion,
                            t.text_muted,
                        );
                        if !blocks.is_empty() {
                            show_plugin_blocks(ui, blocks, t.text, t.text_muted, t.surface);
                        } else if self.preview.plugin_textures.is_empty() && !text.is_empty() {
                            ui.label(RichText::new(text).font(crate::fonts::monospace(ui.ctx(), 12.0)));
                        }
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

fn parse_hex_color(hex: &str) -> Option<Color32> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

fn append_styled_spans(
    job: &mut egui::text::LayoutJob,
    spans: &[StyledSpan],
    font: egui::FontId,
    default_color: Color32,
) {
    for span in spans {
        let color = span.color.as_deref().and_then(parse_hex_color).unwrap_or(default_color);
        let mut format = egui::TextFormat::simple(font.clone(), color);
        format.italics = span.italic;
        if span.bold {
            format.color = color;
        }
        job.append(&span.text, 0.0, format);
    }
}

fn show_plugin_frames(
    ui: &mut egui::Ui,
    textures: &[(TextureHandle, u32, Option<String>)],
    frame_index: &mut usize,
    anim_started: f64,
    total_pages: Option<u32>,
    reduced_motion: bool,
    muted: Color32,
) {
    if textures.is_empty() {
        return;
    }
    let is_animated = textures.len() > 1 && textures.iter().any(|(_, d, _)| *d > 0);
    if is_animated && !reduced_motion {
        let total_ms: u64 = textures.iter().map(|(_, d, _)| u64::from((*d).max(16))).sum();
        if total_ms > 0 {
            let elapsed_ms = ((ui.input(|i| i.time) - anim_started).max(0.0) * 1000.0) as u64 % total_ms;
            let mut acc = 0u64;
            for (idx, (_, d, _)) in textures.iter().enumerate() {
                acc += u64::from((*d).max(16));
                if elapsed_ms < acc {
                    *frame_index = idx;
                    break;
                }
            }
            let current_delay = textures[*frame_index].1.max(16);
            ui.ctx()
                .request_repaint_after(Duration::from_millis(u64::from(current_delay)));
        }
    } else if textures.len() > 1 {
        let total = total_pages.unwrap_or(textures.len() as u32);
        ui.horizontal(|ui| {
            if Button::new("Prev").show(ui).clicked() && *frame_index > 0 {
                *frame_index -= 1;
            }
            ui.label(
                RichText::new(format!("Page {} of {total}", *frame_index + 1))
                    .size(crate::fonts::size(ui.ctx(), 11.0))
                    .color(muted),
            );
            if Button::new("Next").show(ui).clicked() && *frame_index + 1 < textures.len() {
                *frame_index += 1;
            }
        });
        ui.add_space(4.0);
    }

    let idx = (*frame_index).min(textures.len() - 1);
    let (tex, _, label) = &textures[idx];
    let size = tex.size_vec2();
    if size.x > 0.0 && size.y > 0.0 {
        let scale = (ui.available_width() / size.x).min(1.0);
        ui.image((tex.id(), size * scale));
    }
    if let Some(label) = label {
        ui.label(
            RichText::new(label)
                .size(crate::fonts::size(ui.ctx(), 11.0))
                .color(muted),
        );
    }
    ui.add_space(6.0);
}

fn show_plugin_blocks(
    ui: &mut egui::Ui,
    blocks: &[PreviewBlock],
    text_color: Color32,
    muted: Color32,
    surface: Color32,
) {
    for (idx, block) in blocks.iter().enumerate() {
        match block {
            PreviewBlock::Heading { level, text } => {
                let size = match level {
                    1 => 20.0,
                    2 => 17.0,
                    _ => 15.0,
                };
                ui.label(RichText::new(text).strong().size(crate::fonts::size(ui.ctx(), size)));
            }
            PreviewBlock::Paragraph { spans } => {
                let mut job = egui::text::LayoutJob::default();
                let font = egui::FontId::proportional(crate::fonts::size(ui.ctx(), 13.0));
                append_styled_spans(&mut job, spans, font, text_color);
                ui.add(egui::Label::new(job).selectable(true));
            }
            PreviewBlock::Code { language, lines } => {
                if let Some(lang) = language {
                    ui.label(
                        RichText::new(lang)
                            .size(crate::fonts::size(ui.ctx(), 11.0))
                            .color(muted),
                    );
                }
                let mut job = egui::text::LayoutJob::default();
                let font = crate::fonts::monospace(ui.ctx(), 12.0);
                for (i, line) in lines.iter().enumerate() {
                    if i > 0 {
                        job.append("\n", 0.0, egui::TextFormat::simple(font.clone(), muted));
                    }
                    append_styled_spans(&mut job, line, font.clone(), text_color);
                }
                ui.add(
                    egui::Label::new(job)
                        .wrap_mode(egui::TextWrapMode::Extend)
                        .selectable(true),
                );
            }
            PreviewBlock::Table { title, headers, rows } => {
                if let Some(title) = title {
                    ui.label(RichText::new(title).strong());
                }
                egui::Grid::new(("plugin-table", idx))
                    .striped(true)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        if !headers.is_empty() {
                            for h in headers {
                                ui.label(RichText::new(h).strong());
                            }
                            ui.end_row();
                        }
                        for row in rows {
                            for cell in row {
                                ui.label(cell);
                            }
                            ui.end_row();
                        }
                    });
            }
            PreviewBlock::Slide {
                number,
                title,
                lines,
                notes,
            } => {
                egui::Frame::new()
                    .fill(surface)
                    .corner_radius(4.0)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        let heading = match title {
                            Some(t) if !t.is_empty() => format!("Slide {number}: {t}"),
                            _ => format!("Slide {number}"),
                        };
                        ui.label(RichText::new(heading).strong());
                        for line in lines {
                            ui.label(format!("• {line}"));
                        }
                        if let Some(notes) = notes
                            && !notes.is_empty()
                        {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(notes)
                                    .italics()
                                    .size(crate::fonts::size(ui.ctx(), 11.0))
                                    .color(muted),
                            );
                        }
                    });
            }
            PreviewBlock::Quote { text } => {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new(text).italics().color(muted));
                });
            }
            PreviewBlock::Item {
                ordered,
                index,
                checked,
                spans,
            } => {
                ui.horizontal_wrapped(|ui| {
                    let prefix = match checked {
                        Some(true) => "☑ ".to_string(),
                        Some(false) => "☐ ".to_string(),
                        None if *ordered => format!("{}. ", index.unwrap_or(1)),
                        None => "• ".to_string(),
                    };
                    ui.label(prefix);
                    let mut job = egui::text::LayoutJob::default();
                    let font = egui::FontId::proportional(crate::fonts::size(ui.ctx(), 13.0));
                    append_styled_spans(&mut job, spans, font, text_color);
                    ui.add(egui::Label::new(job).selectable(true));
                });
            }
            PreviewBlock::Rule => {
                ui.separator();
            }
        }
        ui.add_space(4.0);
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
