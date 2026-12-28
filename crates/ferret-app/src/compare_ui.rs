//! Two files side by side when they are not text: pictures, with a curtain between them or
//! what changes in red, and documents, by paragraphs and rows of their tables.
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crisol::egui::{self, Color32, ColorImage, PointerButton, Rect, RichText, Sense, TextureHandle, Vec2, vec2};
use ferret_core::diff::{self, Pair, Piece, Runs, Style};
use ferret_core::i18n::tr;
use ferret_core::preview::Image;
use ferret_core::trf;
use ferret_core::worker::{self, Job, Waker};
use ferret_plugins::{Options, Plugin, PreviewBlock, StyledSpan};

/// Longest side of the pictures compared.
const SIDE: u32 = 2560;
/// The most rows on screen, not to keep the window busy.
const MAX_ROWS: usize = 4000;
/// What stays around a change.
const CONTEXT: usize = 2;

pub enum Other {
    Pictures(Pictures),
    Documents(Documents),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Curtain,
    Beside,
    Changes,
}

struct Compared {
    pictures: [Image; 2],
    changes: Option<Image>,
    /// How much of the picture changes, from 0 to 1.
    share: f64,
}

pub struct Pictures {
    job: Option<Job<Result<Compared, String>>>,
    /// The two pictures and what changes.
    textures: Vec<TextureHandle>,
    /// The width and height of each file.
    sizes: [[u32; 2]; 2],
    share: f64,
    error: Option<String>,
    pub way: Way,
    /// Where the curtain is, from 0 to 1.
    pub at: f32,
    zoom: f32,
    pan: Vec2,
}

impl Pictures {
    pub fn new(old: &Path, new: &Path, waker: Waker) -> Self {
        let paths = [old.to_path_buf(), new.to_path_buf()];
        let job = worker::spawn("compare-pictures", waker, move |out, _| {
            let read = |p: &Path| ferret_core::media::thumbnail_any(p, SIDE).map(|(i, _)| i);
            let both = read(&paths[0]).and_then(|a| Ok((a, read(&paths[1])?)));
            out.send(both.map(|(a, b)| {
                let (changes, share) = ferret_core::image_ops::differences(&a, &b).unzip();
                Compared {
                    pictures: [a, b],
                    changes,
                    share: share.unwrap_or(0.0),
                }
            }));
        });
        Self {
            job: Some(job),
            textures: Vec::new(),
            sizes: [[0; 2]; 2],
            share: 0.0,
            error: None,
            way: Way::Curtain,
            at: 0.5,
            zoom: 1.0,
            pan: Vec2::ZERO,
        }
    }

    pub fn is_ready(&self) -> bool {
        self.job.is_none()
    }

    fn take(&mut self, ctx: &egui::Context) {
        let Some(done) = self.job.as_ref().and_then(|j| j.drain().pop()) else {
            return;
        };
        self.job = None;
        match done {
            Ok(c) => {
                self.sizes = [&c.pictures[0], &c.pictures[1]].map(|i| [i.source_width, i.source_height]);
                self.share = c.share;
                let load = |i: &Image| {
                    let size = [i.width as usize, i.height as usize];
                    let color = ColorImage::from_rgba_unmultiplied(size, &i.rgba);
                    ctx.load_texture("ferret-compare", color, egui::TextureOptions::LINEAR)
                };
                self.textures = c.pictures.iter().chain(&c.changes).map(load).collect();
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, names: [&str; 2]) {
        self.take(ui.ctx());
        let t = crisol::theme::current(ui.ctx());
        if let Some(e) = &self.error {
            ui.colored_label(t.danger, e);
            return;
        }
        let [one, other, rest @ ..] = self.textures.as_slice() else {
            ui.centered_and_justified(|ui| ui.spinner());
            return;
        };
        ui.horizontal(|ui| {
            let ways = [
                (Way::Curtain, tr("Curtain")),
                (Way::Beside, tr("Side by side")),
                (Way::Changes, tr("Differences")),
            ];
            for (way, name) in ways {
                ui.selectable_value(&mut self.way, way, name);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let [a, b] = self.sizes;
                if a != b {
                    let text = trf!(
                        "Different sizes: {a} and {b}",
                        a = format!("{} × {}", a[0], a[1]),
                        b = format!("{} × {}", b[0], b[1])
                    );
                    ui.colored_label(t.warning, text);
                }
                if self.share == 0.0 {
                    ui.colored_label(t.success, tr("The pictures look the same"));
                } else {
                    let share = format!("{:.*}", if self.share < 0.01 { 2 } else { 1 }, self.share * 100.0);
                    ui.label(trf!("{n}% changes", n = share));
                }
            });
        });
        ui.separator();
        let room = ui.available_size() - vec2(0.0, 20.0);
        let (area, resp) = ui.allocate_exact_size(room.max(Vec2::splat(40.0)), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tr("Two pictures compared")));
        if resp.hovered() {
            let wheel = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta)).y;
            let pinch = ui.input(egui::InputState::zoom_delta);
            let before = self.zoom;
            self.zoom = (self.zoom * pinch * (wheel * 0.004).exp()).clamp(0.5, 32.0);
            // What is under the pointer stays there.
            if let Some(p) = resp.hover_pos() {
                let from = p - area.center() - self.pan;
                self.pan -= from * (self.zoom / before - 1.0);
            }
        }
        let keys = crate::states::moves(ui, &resp).unwrap_or_default();
        if resp.has_focus() {
            self.zoom = (self.zoom * keys.zoom).clamp(0.5, 32.0);
            // The curtain, and with Shift the pictures.
            if self.way == Way::Curtain && !keys.shift {
                self.at = (self.at + keys.by.x * 0.05).clamp(0.0, 1.0);
            } else {
                self.pan -= keys.by * 40.0;
            }
        }
        if resp.double_clicked() || keys.home {
            (self.zoom, self.pan) = (1.0, Vec2::ZERO);
        }
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        let size = one.resolution_vec2();
        let place = |area: Rect, zoom: f32, pan: Vec2| {
            let whole = crate::picture::fit(size, area.size());
            Rect::from_center_size(area.center() + pan, size * whole * zoom)
        };
        let full = |ui: &egui::Ui, tex: &TextureHandle, rect: Rect| {
            ui.painter().image(tex.id(), rect, crisol::FULL_UV, Color32::WHITE);
        };
        if self.way == Way::Curtain {
            let rect = place(area, self.zoom, self.pan);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if (resp.dragged_by(PointerButton::Primary) || resp.clicked())
                && let Some(p) = resp.interact_pointer_pos()
            {
                self.at = ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            } else if resp.dragged() {
                self.pan += resp.drag_delta();
            }
            crate::ruler::curtain(&ui, rect, [one.id(), other.id()], self.at);
        } else {
            if resp.dragged() {
                self.pan += resp.drag_delta();
            }
            match (self.way, rest) {
                (Way::Changes, [changes, ..]) => full(&ui, changes, place(area, self.zoom, self.pan)),
                _ => {
                    // Both move together.
                    let half = vec2(area.width() / 2.0 - 4.0, area.height());
                    let left = Rect::from_min_size(area.min, half);
                    let right = Rect::from_min_size(area.right_top() - vec2(half.x, 0.0), half);
                    for (tex, part) in [(one, left), (other, right)] {
                        ui.set_clip_rect(part);
                        full(&ui, tex, place(part, self.zoom, self.pan));
                    }
                }
            }
        }
        let font = crate::fonts::proportional(ui.ctx(), 12.0);
        ui.set_clip_rect(area.expand(24.0));
        if self.way != Way::Changes {
            let ends = [
                (area.left_bottom(), egui::Align2::LEFT_TOP),
                (area.right_bottom(), egui::Align2::RIGHT_TOP),
            ];
            for (name, (at, align)) in names.into_iter().zip(ends) {
                ui.painter()
                    .text(at + vec2(0.0, 4.0), align, name, font.clone(), t.text_muted);
            }
        }
    }
}

struct Told {
    old: Vec<Piece>,
    new: Vec<Piece>,
    pairs: Vec<Pair>,
}

pub struct Documents {
    job: Option<Job<Result<Told, String>>>,
    told: Option<Told>,
    /// The runs of each pair with a change on both sides, by cell.
    words: std::collections::HashMap<usize, Arc<Vec<(Runs, Runs)>>>,
    error: Option<String>,
    /// All of it, and not only what changes.
    pub all: bool,
}

fn plain(spans: &[StyledSpan]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// The pieces of a document, in order.
fn pieces(text: &str, blocks: &[PreviewBlock]) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut add = |style: Style, cells: Vec<String>| {
        if cells.iter().any(|c| !c.trim().is_empty()) {
            out.push(Piece { style, cells });
        }
    };
    for block in blocks {
        match block {
            PreviewBlock::Heading { text, .. } => add(Style::Heading, vec![text.clone()]),
            PreviewBlock::Quote { text } | PreviewBlock::Picture { text, .. } => add(Style::Text, vec![text.clone()]),
            PreviewBlock::Paragraph { spans } => add(Style::Text, vec![plain(spans)]),
            PreviewBlock::Item { spans, depth, .. } => {
                let dent = "    ".repeat(usize::from((*depth).min(8)));
                add(Style::Text, vec![format!("{dent}• {}", plain(spans))]);
            }
            PreviewBlock::Code { lines, .. } => lines.iter().for_each(|l| add(Style::Code, vec![plain(l)])),
            PreviewBlock::Table { title, headers, rows } => {
                if let Some(title) = title {
                    add(Style::Heading, vec![title.clone()]);
                }
                add(Style::Titles, headers.clone());
                rows.iter().for_each(|r| add(Style::Row, r.clone()));
            }
            PreviewBlock::Slide {
                number, title, lines, ..
            } => {
                let title = title.as_deref().unwrap_or_default();
                add(Style::Heading, vec![format!("{number}. {title}")]);
                lines.iter().for_each(|l| add(Style::Text, vec![l.clone()]));
            }
            _ => {}
        }
    }
    if out.is_empty() {
        out = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| Piece {
                style: Style::Text,
                cells: vec![l.trim_start_matches('\u{c}').to_owned()],
            })
            .collect();
    }
    out
}

/// What the first plugin that can read a document finds in it.
fn read(path: &Path, plugins: &[Plugin], cancel: &worker::Cancel) -> Result<Vec<Piece>, String> {
    let mut why = None;
    for p in plugins {
        let mut watch = |_| !cancel.is_cancelled();
        match p.render_preview_with(path, false, &Options::new(), Duration::from_secs(30), &mut watch) {
            Ok(r) => {
                for file in r.frames.iter().map(|f| &f.path).chain(&r.scene) {
                    crate::preview::forget_frame(file);
                }
                let found = pieces(r.text.as_deref().unwrap_or_default(), &r.blocks);
                if !found.is_empty() {
                    return Ok(found);
                }
            }
            Err(e) => why = Some(e.to_string()),
        }
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Err(why.unwrap_or_else(|| trf!("There is no text to compare in {name}", name = name)))
}

impl Documents {
    /// `plugins` are those that can read each one.
    pub fn new(old: &Path, new: &Path, plugins: [Vec<Plugin>; 2], waker: Waker) -> Self {
        let paths = [old.to_path_buf(), new.to_path_buf()];
        let job = worker::spawn("compare-documents", waker, move |out, cancel| {
            let one = read(&paths[0], &plugins[0], cancel);
            let both = one.and_then(|old| Ok((old, read(&paths[1], &plugins[1], cancel)?)));
            out.send(both.map(|(old, new)| Told {
                pairs: diff::pair(&old, &new),
                old,
                new,
            }));
        });
        Self {
            job: Some(job),
            told: None,
            words: std::collections::HashMap::new(),
            error: None,
            all: false,
        }
    }

    pub fn is_ready(&self) -> bool {
        self.job.is_none()
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(done) = self.job.as_ref().and_then(|j| j.drain().pop()) {
            self.job = None;
            match done {
                Ok(told) => self.told = Some(told),
                Err(e) => self.error = Some(e),
            }
        }
        let t = crisol::theme::current(ui.ctx());
        if let Some(e) = &self.error {
            ui.colored_label(t.danger, e);
            return;
        }
        let Some(told) = &self.told else {
            ui.centered_and_justified(|ui| ui.spinner());
            return;
        };
        let changed = |p: &&Pair| !p.same;
        if !told.pairs.iter().any(|p| !p.same) {
            ui.colored_label(t.success, tr("The documents say the same."));
            return;
        }
        ui.horizontal(|ui| {
            let count = |has: fn(&Pair) -> bool| told.pairs.iter().filter(changed).filter(|p| has(p)).count();
            ui.label(
                RichText::new(format!("+{}", count(|p| p.new.is_some())))
                    .color(t.success)
                    .strong(),
            );
            ui.label(
                RichText::new(format!("-{}", count(|p| p.old.is_some())))
                    .color(t.danger)
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.selectable_value(&mut self.all, true, tr("Everything"));
                ui.selectable_value(&mut self.all, false, tr("Only what changes"));
            });
        });
        ui.separator();
        let rows = wanted(&told.pairs, self.all);
        let (added, removed) = (t.success, t.danger);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut before = None;
            for &i in rows.iter().take(MAX_ROWS) {
                if before.is_some_and(|b| b + 1 != i) {
                    ui.label(RichText::new("⋯").color(t.text_muted));
                }
                before = Some(i);
                let pair = told.pairs[i];
                let sides = [
                    (pair.old.map(|n| &told.old[n]), removed),
                    (pair.new.map(|n| &told.new[n]), added),
                ];
                let runs = (!pair.same).then(|| {
                    self.words
                        .entry(i)
                        .or_insert_with(|| Arc::new(runs(sides[0].0, sides[1].0)))
                        .clone()
                });
                ui.columns(2, |ui| {
                    for (side, (piece, color)) in sides.into_iter().enumerate() {
                        let Some(piece) = piece else { continue };
                        let fill = if pair.same {
                            Color32::TRANSPARENT
                        } else {
                            color.gamma_multiply(0.12)
                        };
                        egui::Frame::new()
                            .fill(fill)
                            .corner_radius(3.0)
                            .inner_margin(4)
                            .show(&mut ui[side], |ui| {
                                ui.set_width(ui.available_width());
                                show_piece(
                                    ui,
                                    piece,
                                    |cell| {
                                        let (a, b) = runs.as_deref()?.get(cell)?;
                                        Some(if side == 0 { a } else { b }.as_slice())
                                    },
                                    color.gamma_multiply(0.4),
                                    &t,
                                );
                            });
                    }
                });
            }
            if rows.len() > MAX_ROWS {
                ui.weak(trf!("Only the first {n} rows are shown.", n = MAX_ROWS));
            }
        });
    }
}

/// The rows to show: all of them, or those that change with a few around.
fn wanted(pairs: &[Pair], all: bool) -> Vec<usize> {
    let mut near = vec![all; pairs.len()];
    for (i, _) in pairs.iter().enumerate().filter(|(_, p)| !p.same) {
        let end = (i + CONTEXT + 1).min(pairs.len());
        near[i.saturating_sub(CONTEXT)..end].fill(true);
    }
    near.iter().enumerate().filter(|(_, n)| **n).map(|(i, _)| i).collect()
}

/// The words that change in each cell; nothing when there is only one side.
fn runs(old: Option<&Piece>, new: Option<&Piece>) -> Vec<(Runs, Runs)> {
    let (Some(old), Some(new)) = (old, new) else {
        return Vec::new();
    };
    let cell = |p: &Piece, i: usize| p.cells.get(i).cloned().unwrap_or_default();
    (0..old.cells.len().max(new.cells.len()))
        .map(|i| diff::words(&cell(old, i), &cell(new, i)))
        .collect()
}

fn show_piece<'a>(
    ui: &mut egui::Ui,
    piece: &'a Piece,
    runs: impl Fn(usize) -> Option<&'a [(bool, String)]>,
    strong: Color32,
    t: &crisol::Theme,
) {
    let font = match piece.style {
        Style::Heading => crate::fonts::proportional(ui.ctx(), 16.0),
        Style::Code => crate::fonts::monospace(ui.ctx(), 12.0),
        _ => crate::fonts::proportional(ui.ctx(), 13.0),
    };
    let color = if piece.style == Style::Titles {
        t.text_muted
    } else {
        t.text
    };
    let job = |i: usize, text: &str| {
        let mut job = egui::text::LayoutJob::default();
        let mut add = |text: &str, changed: bool| {
            let mut format = egui::TextFormat::simple(font.clone(), color);
            if changed {
                format.background = strong;
            }
            job.append(text, 0.0, format);
        };
        match runs(i) {
            Some(runs) => runs.iter().for_each(|(changed, text)| add(text, *changed)),
            None => add(text, false),
        }
        job
    };
    if let [one] = piece.cells.as_slice() {
        ui.add(egui::Label::new(job(0, one)).wrap());
        return;
    }
    // More than these would be unreadable.
    let shown = piece.cells.len().min(12);
    ui.columns(shown, |ui| {
        for (i, (ui, cell)) in ui.iter_mut().zip(&piece.cells).enumerate() {
            ui.add(egui::Label::new(job(i, cell)).wrap());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_in_pieces() {
        let blocks = [
            PreviewBlock::Heading {
                level: 1,
                text: "Title".into(),
            },
            PreviewBlock::Rule,
            PreviewBlock::Table {
                title: None,
                headers: vec!["A".into(), "B".into()],
                rows: vec![vec!["1".into(), "2".into()], vec![String::new(), " ".into()]],
            },
        ];
        let found = pieces("not this", &blocks);
        let styles: Vec<Style> = found.iter().map(|p| p.style).collect();
        assert_eq!(styles, [Style::Heading, Style::Titles, Style::Row]);
        let lines = pieces("one\n\n\u{c}two", &[]);
        assert_eq!(lines[1].cells, ["two"]);
    }

    #[test]
    fn only_what_changes() {
        let pair = |same| Pair {
            old: Some(0),
            new: Some(0),
            same,
        };
        let mut pairs = vec![pair(true); 20];
        pairs[0].same = false;
        pairs[10].same = false;
        assert_eq!(wanted(&pairs, false), [0, 1, 2, 8, 9, 10, 11, 12]);
        assert_eq!(wanted(&pairs, true).len(), 20);
    }
}
