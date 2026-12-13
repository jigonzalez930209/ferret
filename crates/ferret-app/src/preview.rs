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
        egui::Frame::new()
            .fill(t.sunken)
            .corner_radius(crisol::style::get(ui.ctx()).container())
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(body_height);
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match &loaded.body {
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
                        Ok(Body::Core(body)) => show_body(ui, body, self.preview.texture.as_ref(), t.text_muted),
                    });
            });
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
        Preview::Folder { items, sample } => {
            ui.label(RichText::new(format::items(*items)).color(muted));
            for name in sample {
                ui.label(name);
            }
            if *items > sample.len() as u64 {
                ui.label(RichText::new("…").color(muted));
            }
        }
    }
}
