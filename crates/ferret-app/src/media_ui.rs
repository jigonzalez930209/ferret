//! Image quick actions on the selection (rotate, flip, strip metadata, resize,
//! convert), run as one batch on a worker with a progress card in the bottom-left.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::PathBuf;

use crisol::egui::{self, RichText, Sense, Stroke, pos2, vec2};
use crisol::theme;
use ferret_core::image_ops::{self, ImageOp};
use ferret_core::worker::{self, Job};

use crate::app::{App, Prompt, PromptKind};

pub enum ImageMsg {
    Progress(usize, usize),
    Done {
        ok: usize,
        failed: Vec<String>,
        written: Vec<PathBuf>,
    },
}

pub struct ImageBatch {
    pub title: String,
    pub job: Job<ImageMsg>,
    pub done: usize,
    pub total: usize,
    sources: Vec<PathBuf>,
}

impl App {
    /// Selected files the image actions can edit.
    pub fn selected_images(&self) -> Vec<PathBuf> {
        self.tab()
            .selected_paths()
            .into_iter()
            .filter(|p| p.is_file() && image_ops::editable(p))
            .collect()
    }

    pub fn run_image_op(&mut self, op: ImageOp) {
        let sources = self.selected_images();
        if sources.is_empty() {
            self.toasts
                .info(tr("Select one or more images (PNG, JPEG, WebP, BMP, TIFF, GIF)"));
            return;
        }
        let total = sources.len();
        let title = if total == 1 {
            trf!("{what} · 1 image", what = op.label())
        } else {
            trf!("{what} · {total} images", what = op.label(), total = total)
        };
        let work = sources.clone();
        let job = worker::spawn("images", self.waker.clone(), move |out, cancel| {
            let (mut ok, mut failed, mut written) = (0, Vec::new(), Vec::new());
            for (i, path) in work.iter().enumerate() {
                if cancel.is_cancelled() {
                    break;
                }
                match image_ops::apply(path, &op) {
                    Ok(p) => {
                        ok += 1;
                        written.push(p);
                    }
                    Err(e) => failed.push(format!(
                        "{}: {e}",
                        path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
                    )),
                }
                out.send(ImageMsg::Progress(i + 1, work.len()));
            }
            out.send(ImageMsg::Done { ok, failed, written });
        });
        self.image_jobs.push(ImageBatch {
            title,
            job,
            done: 0,
            total,
            sources,
        });
    }

    /// Asks for the size for Resize… (longest side in pixels).
    pub fn resize_images_prompt(&mut self) {
        if self.selected_images().is_empty() {
            self.toasts.info(tr("Select one or more images to resize"));
            return;
        }
        self.prompt = Some(Prompt {
            kind: PromptKind::ResizeImages,
            text: "1920".into(),
            error: None,
        });
    }

    pub fn convert_images_prompt(&mut self) {
        if self.selected_images().is_empty() {
            self.toasts.info(tr("Select one or more images to convert"));
            return;
        }
        self.prompt = Some(Prompt {
            kind: PromptKind::ConvertImages,
            text: "png".into(),
            error: None,
        });
    }

    pub fn submit_resize(&mut self, text: &str) {
        match text.trim().trim_end_matches("px").trim().parse::<u32>() {
            Ok(max) if (16..=20_000).contains(&max) => self.run_image_op(ImageOp::Resize { max }),
            _ => {
                self.prompt = Some(Prompt {
                    kind: PromptKind::ResizeImages,
                    text: text.to_owned(),
                    error: Some(tr("Type a size between 16 and 20000 pixels").into()),
                });
            }
        }
    }

    pub fn submit_convert(&mut self, text: &str) {
        let ext = text.trim().trim_start_matches('.').to_ascii_lowercase();
        let ext = if ext == "jpeg" { "jpg".to_owned() } else { ext };
        if image_ops::WRITABLE.contains(&ext.as_str()) {
            self.run_image_op(ImageOp::Convert { ext });
        } else {
            self.prompt = Some(Prompt {
                kind: PromptKind::ConvertImages,
                text: text.to_owned(),
                error: Some(trf!("Choose one of: {join}", join = image_ops::WRITABLE.join(", "))),
            });
        }
    }

    pub fn poll_image_jobs(&mut self) {
        let mut finished = Vec::new();
        for (i, j) in self.image_jobs.iter_mut().enumerate() {
            for msg in j.job.drain() {
                match msg {
                    ImageMsg::Progress(d, t) => (j.done, j.total) = (d, t),
                    ImageMsg::Done { ok, failed, written } => finished.push((i, ok, failed, written)),
                }
            }
        }
        if finished.is_empty() {
            return;
        }
        for (i, ok, failed, written) in finished.into_iter().rev() {
            let job = self.image_jobs.remove(i);
            for p in job.sources.iter().chain(&written) {
                self.thumbs.invalidate(p);
            }
            if failed.is_empty() {
                self.toasts.success(trf!("{title} done", title = job.title));
            } else {
                self.toasts.warning(trf!(
                    "{ok} done, {n} failed: {join}",
                    ok = ok,
                    n = failed.len(),
                    join = failed.join("; ")
                ));
            }
        }
        self.preview.clear_cache();
        self.preview.path = None;
        self.reload_all();
    }

    pub fn ui_image_jobs(&mut self, ctx: &egui::Context) {
        let t = theme::current(ctx);
        let below = self.copies.iter().filter(|c| c.hidden && !c.closed).count() as f32 * 70.0
            + self.archives.jobs.len() as f32 * 60.0;
        let mut stop = None;
        for (slot, j) in self.image_jobs.iter().enumerate() {
            const W: f32 = 268.0;
            const H: f32 = 52.0;
            let offset = vec2(10.0, -34.0 - below - slot as f32 * (H + 8.0));
            egui::Area::new(egui::Id::unique(("ferret-image-job", slot)))
                .anchor(egui::Align2::LEFT_BOTTOM, offset)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(W, H), Sense::hover());
                    let radius = crisol::style::get(ui.ctx()).container();
                    ui.painter().rect_filled(rect, radius, t.surface_raised);
                    ui.painter()
                        .rect_stroke(rect, radius, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                    self.icons.paint(
                        ui,
                        "image",
                        pos2(rect.left() + 20.0, rect.center().y - 6.0),
                        16.0,
                        t.accent,
                    );
                    ui.painter().text(
                        pos2(rect.left() + 36.0, rect.top() + 14.0),
                        egui::Align2::LEFT_CENTER,
                        &j.title,
                        crate::fonts::proportional(ui.ctx(), 12.0),
                        t.text,
                    );
                    ui.painter().text(
                        pos2(rect.left() + 36.0, rect.top() + 31.0),
                        egui::Align2::LEFT_CENTER,
                        trf!("{done} of {total}", done = j.done, total = j.total),
                        crate::fonts::proportional(ui.ctx(), 11.0),
                        t.text_muted,
                    );
                    let bar =
                        egui::Rect::from_min_size(pos2(rect.left() + 10.0, rect.bottom() - 9.0), vec2(W - 20.0, 4.0));
                    ui.painter().rect_filled(bar, 2, t.hover);
                    let frac = if j.total == 0 {
                        0.0
                    } else {
                        j.done as f32 / j.total as f32
                    };
                    let mut fill = bar;
                    fill.set_width(bar.width() * frac);
                    ui.painter().rect_filled(fill, 2, t.accent);
                    let x =
                        egui::Rect::from_center_size(pos2(rect.right() - 16.0, rect.top() + 16.0), vec2(18.0, 18.0));
                    if ui
                        .put(x, egui::Button::new(RichText::new("x").size(11.0)).frame(false))
                        .on_hover_text(tr("Stop"))
                        .clicked()
                    {
                        stop = Some(slot);
                    }
                });
        }
        if let Some(i) = stop
            && let Some(j) = self.image_jobs.get(i)
        {
            j.job.cancel.cancel();
        }
    }
}
