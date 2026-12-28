//! Documents whose pages a plugin draws when they are looked at (`preview/page`, API 4):
//! there is no limit of pages, and what is enlarged is drawn again at that size, in tiles.
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use crisol::components::prelude::*;
use crisol::egui::{self, Color32, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, pos2, vec2};
use ferret_core::i18n::tr;
use ferret_core::trf;
use ferret_core::worker::{self, Job, Waker};
use ferret_plugins::{Options, Part, Plugin};

use crate::button::Button;
use crate::picture::{GAP, Pages};
use crate::preview::DecodedFrame;

/// A whole page is not drawn wider or higher than this: from there on, in tiles.
const MAX_WIDTH: f32 = 2048.0;
const MAX_HEIGHT: f32 = 4096.0;
/// Of a page of which only tiles are drawn.
const MAX_LEVEL: f32 = 16384.0;
const TILE: u32 = 1024;
/// Pixels kept of whole pages, and of tiles: 160 MB of each.
const MAX_PIXELS: usize = 40_000_000;
/// Pages whose text is asked for each time, to search in it.
const TEXTS: usize = 20;
const MAX_TEXT_BYTES: usize = 32 << 20;
const TIMEOUT: Duration = Duration::from_secs(20);

/// Where the pages come from.
#[derive(Clone)]
pub struct LazySource {
    pub plugin: Plugin,
    pub path: std::path::PathBuf,
    pub dark: bool,
    pub options: Options,
    /// Width and height of every page, in any unit.
    pub sizes: Vec<[u32; 2]>,
}

impl LazySource {
    /// The sizes of `total` pages, of which the plugin may know only some. `first` is that of
    /// the first picture it gave.
    pub fn sizes(total: u32, mut known: Vec<[u32; 2]>, first: Option<[u32; 2]>) -> Vec<[u32; 2]> {
        // As paper is, when nobody knows.
        const PAPER: [u32; 2] = [1000, 1414];
        let real = |s: &[u32; 2]| (1..=1_000_000).contains(&s[0]) && (1..=1_000_000).contains(&s[1]);
        let usual = known.first().copied().or(first).filter(real).unwrap_or(PAPER);
        known.resize(total.min(ferret_plugins::MAX_PAGES) as usize, usual);
        for size in &mut known {
            if !real(size) {
                *size = usual;
            }
            // A strip without end would hide the rest of the document.
            size[1] = size[1].min(size[0].saturating_mul(50)).max(size[0] / 50).max(1);
        }
        known
    }
}

/// A tile of a page that is seen larger than it is drawn whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Tile {
    page: usize,
    /// How wide the whole page is at this size.
    level: u32,
    column: u32,
    row: u32,
}

impl Tile {
    /// Left, top, width and height in a page `level` wide and `height` high.
    fn area(self, height: u32) -> [u32; 4] {
        let (x, y) = (self.column * TILE, self.row * TILE);
        [
            x,
            y,
            TILE.min(self.level.saturating_sub(x)),
            TILE.min(height.saturating_sub(y)),
        ]
    }
}

struct Whole {
    picture: TextureHandle,
    /// The width that was asked for: a plugin may draw it smaller.
    asked: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wanted {
    Whole { page: usize, width: u32 },
    Tile(Tile),
}

enum Answer {
    Pictures(Vec<(Wanted, Option<DecodedFrame>)>),
    /// What was asked for, and why there is nothing.
    Failed(Vec<Wanted>, String),
    Texts(Option<Vec<String>>),
}

/// A document that is being read.
pub struct LazyPages {
    source: Arc<LazySource>,
    waker: Waker,
    /// The height above each page, without the gaps, and that of all of them.
    tops: Vec<f64>,
    widest: f32,
    whole: BTreeMap<usize, Whole>,
    tiles: BTreeMap<Tile, TextureHandle>,
    /// Pages that could not be drawn, and why.
    failed: BTreeMap<usize, String>,
    /// The pages on screen, and where.
    pub(crate) placed: Vec<(usize, Rect)>,
    job: Option<Job<Answer>>,
    texts: Vec<String>,
    text_bytes: usize,
    /// No more text will come.
    all_text: bool,
    query: String,
    /// Pages searched so far.
    searched: usize,
    /// The page of every line with the query.
    found: Vec<usize>,
}

/// The width in pixels to draw a whole page with, seen `needed` pixels wide. `side` is the
/// longest that the graphics of this computer take.
fn whole_width([w, h]: [u32; 2], needed: f32, side: f32) -> u32 {
    let highest = MAX_HEIGHT.min(side);
    let most = MAX_WIDTH.min(side).min(highest * w as f32 / h as f32).max(16.0);
    // By steps, so that a panel that grows does not ask for it again each time.
    ((needed / 256.0).ceil() * 256.0).clamp(16.0, most) as u32
}

/// The width of the page of which to draw tiles, when it is seen larger than it is drawn
/// whole.
fn level([w, h]: [u32; 2], needed: f32, side: f32) -> Option<u32> {
    let base = whole_width([w, h], f32::MAX, side) as f32;
    if needed <= base * 1.2 {
        return None;
    }
    let mut level = base;
    while level < needed * 0.8 && level * 2.0 <= MAX_LEVEL {
        level *= 2.0;
    }
    (level > base).then_some(level as u32)
}

fn height_at([w, h]: [u32; 2], width: u32) -> u32 {
    (f64::from(width) * f64::from(h) / f64::from(w)).round().max(1.0) as u32
}

impl LazyPages {
    pub(crate) fn new(source: Arc<LazySource>, text: &str, waker: Waker) -> Self {
        let mut tops = Vec::with_capacity(source.sizes.len() + 1);
        let mut top = 0.0;
        for [_, h] in &source.sizes {
            tops.push(top);
            top += f64::from(*h);
        }
        tops.push(top);
        let widest = source.sizes.iter().map(|s| s[0]).max().unwrap_or(1) as f32;
        let mut pages = Self {
            source,
            waker,
            tops,
            widest,
            whole: BTreeMap::new(),
            tiles: BTreeMap::new(),
            failed: BTreeMap::new(),
            placed: Vec::new(),
            job: None,
            texts: Vec::new(),
            text_bytes: 0,
            all_text: false,
            query: String::new(),
            searched: 0,
            found: Vec::new(),
        };
        if !text.trim().is_empty() {
            let mut first: Vec<String> = text.split('\u{c}').map(str::to_owned).collect();
            // The last one may have been cut: it is asked for again.
            if first.len() < pages.len() {
                first.pop();
            }
            pages.add_texts(first);
        }
        pages
    }

    /// The pages that came with the answer.
    pub(crate) fn begin_with(&mut self, ctx: &egui::Context, frames: &[DecodedFrame]) {
        for (page, frame) in frames.iter().enumerate().take(self.len()) {
            self.keep(
                ctx,
                Wanted::Whole {
                    page,
                    width: frame.width,
                },
                frame,
            );
        }
    }

    pub fn len(&self) -> usize {
        self.source.sizes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.source.sizes.is_empty()
    }

    /// Nothing is being drawn or read.
    pub fn is_quiet(&self) -> bool {
        self.job.is_none()
    }

    /// Pages that are drawn now, and tiles.
    pub fn kept(&self) -> (Vec<usize>, usize) {
        (self.whole.keys().copied().collect(), self.tiles.len())
    }

    fn keep(&mut self, ctx: &egui::Context, what: Wanted, frame: &DecodedFrame) {
        let color = picture_of(frame, ctx.input(|i| i.max_texture_side) as u32);
        let picture = ctx.load_texture("ferret-page", color, TextureOptions::LINEAR);
        match what {
            Wanted::Whole { page, width } => {
                self.failed.remove(&page);
                self.whole.insert(page, Whole { picture, asked: width });
            }
            Wanted::Tile(tile) => {
                self.tiles.insert(tile, picture);
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(answer) = self.job.as_ref().and_then(|j| j.drain().pop()) else {
            return;
        };
        self.job = None;
        let page_of = |w: &Wanted| match w {
            Wanted::Whole { page, .. } => *page,
            Wanted::Tile(tile) => tile.page,
        };
        match answer {
            Answer::Pictures(pictures) => {
                for (what, frame) in pictures {
                    match frame {
                        Some(frame) => self.keep(ctx, what, &frame),
                        None => {
                            self.failed.insert(page_of(&what), String::new());
                        }
                    }
                }
            }
            Answer::Failed(wanted, why) => {
                for what in &wanted {
                    self.failed.insert(page_of(what), why.clone());
                }
            }
            Answer::Texts(Some(texts)) => self.add_texts(texts),
            Answer::Texts(None) => self.all_text = true,
        }
        ctx.request_repaint();
    }

    fn add_texts(&mut self, texts: Vec<String>) {
        let room = self.len() - self.texts.len();
        for text in texts.into_iter().take(room) {
            self.text_bytes += text.len();
            self.texts.push(text);
        }
        self.all_text |= self.texts.len() == self.len() || self.text_bytes > MAX_TEXT_BYTES;
    }

    /// The page, from 0, of every line with the query. The text of the rest of the document
    /// is brought meanwhile.
    pub(crate) fn search(&mut self, query: &str) -> &[usize] {
        let query = query.to_lowercase();
        if query != self.query {
            self.query = query;
            self.searched = 0;
            self.found.clear();
        }
        if !self.query.is_empty() {
            for page in self.searched..self.texts.len() {
                let lines = self.texts[page].to_lowercase();
                let lines = lines.lines().filter(|l| l.contains(&self.query)).count();
                self.found.extend(std::iter::repeat_n(page, lines));
            }
            self.searched = self.texts.len();
        }
        &self.found
    }

    /// How many pages have been searched, while there are more.
    pub(crate) fn searching(&self) -> Option<usize> {
        (!self.query.is_empty() && !self.all_text).then_some(self.texts.len())
    }

    /// Asks for one thing at a time: what is seen now is what is asked for next.
    fn ask(&mut self, wanted: Vec<Wanted>) {
        if self.job.is_some() {
            return;
        }
        let source = self.source.clone();
        if wanted.is_empty() {
            if self.searching().is_none() {
                return;
            }
            let first = self.texts.len();
            let count = TEXTS.min(self.len() - first);
            self.job = Some(worker::spawn("page-text", self.waker.clone(), move |out, cancel| {
                let LazySource {
                    plugin, path, options, ..
                } = &*source;
                let mut watch = |_| !plugin.manifest.session || !cancel.is_cancelled();
                let texts = plugin.page_texts(path, options, first as u32 + 1, count as u32, TIMEOUT, &mut watch);
                if let Err(e) = &texts {
                    log::warn!("the text of {}: {e}", path.display());
                }
                out.send(Answer::Texts(texts.ok()));
            }));
            return;
        }
        self.job = Some(worker::spawn("pages", self.waker.clone(), move |out, cancel| {
            let parts: Vec<Part> = wanted
                .iter()
                .map(|what| match *what {
                    Wanted::Whole { page, width } => Part {
                        page: page as u32 + 1,
                        width,
                        area: None,
                    },
                    Wanted::Tile(tile) => Part {
                        page: tile.page as u32 + 1,
                        width: tile.level,
                        area: Some(tile.area(height_at(source.sizes[tile.page], tile.level))),
                    },
                })
                .collect();
            let LazySource {
                plugin,
                path,
                dark,
                options,
                ..
            } = &*source;
            let mut watch = |_| !plugin.manifest.session || !cancel.is_cancelled();
            out.send(
                match plugin.render_parts(path, *dark, options, &parts, TIMEOUT, &mut watch) {
                    Ok(frames) => {
                        let decode = |f| crate::preview::decode_frame(f, true);
                        let frames = frames.into_iter().map(|f| f.and_then(decode));
                        Answer::Pictures(wanted.into_iter().zip(frames).collect())
                    }
                    Err(e) => Answer::Failed(wanted, e.to_string()),
                },
            );
        }));
    }

    /// Forgets the pages that are farther from `current`, and the tiles not in use.
    fn forget(&mut self, current: usize, seen: impl Fn(usize) -> bool, used: &[Tile]) {
        let pixels = |t: &TextureHandle| t.resolution()[0] * t.resolution()[1];
        let mut all: usize = self.whole.values().map(|w| pixels(&w.picture)).sum();
        while all > MAX_PIXELS {
            let far = self.whole.keys().filter(|p| !seen(**p));
            let Some(page) = far.max_by_key(|p| p.abs_diff(current)).copied() else {
                break;
            };
            all -= self.whole.remove(&page).map_or(0, |w| pixels(&w.picture));
        }
        let mut all: usize = self.tiles.values().map(pixels).sum();
        while all > MAX_PIXELS {
            let Some(tile) = self.tiles.keys().find(|t| !used.contains(t)).copied() else {
                break;
            };
            all -= self.tiles.remove(&tile).map_or(0, |t| pixels(&t));
        }
    }

    /// Brings these pages, that are seen `width` points wide in any order.
    pub(crate) fn small(&mut self, ctx: &egui::Context, pages: &[usize], width: f32) {
        self.poll(ctx);
        let side = ctx.input(|i| i.max_texture_side) as f32;
        let needed = width * ctx.pixels_per_point();
        let missing = pages
            .iter()
            .filter(|p| !self.whole.contains_key(p) && !self.failed.contains_key(p));
        let wanted = missing.take(8).map(|page| Wanted::Whole {
            page: *page,
            width: whole_width(self.source.sizes[*page], needed, side),
        });
        let wanted: Vec<_> = wanted.collect();
        let near = pages.first().copied().unwrap_or(0);
        self.forget(near, |page| pages.contains(&page), &[]);
        if !wanted.is_empty() {
            self.ask(wanted);
        }
    }

    pub(crate) fn picture(&self, page: usize) -> Option<egui::TextureId> {
        self.whole.get(&page).map(|w| w.picture.id())
    }

    pub(crate) fn size(&self, page: usize) -> [f32; 2] {
        self.source.sizes.get(page).map_or([1.0, 1.0], |s| s.map(|v| v as f32))
    }

    /// Draws what is seen and asks for what is missing. True when a page is double-clicked.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, at: Pages<'_>) -> bool {
        let Pages {
            current,
            go,
            zoom,
            room: base,
            top,
            stage,
            ..
        } = at;
        self.poll(ui.ctx());
        let total = self.len();
        let room = ui.available_width();
        let scale = base * zoom / self.widest;
        // In 64 bits: a long document is millions of points high.
        let top_of = |page: usize| self.tops[page] * f64::from(scale) + page as f64 * f64::from(GAP) + f64::from(top);
        let whole_size = vec2(room.max(self.widest * scale), top_of(total) as f32);
        let (_, area) = ui.allocate_space(whole_size);
        // Under the pages and what they have to press.
        let over = ui.interact(area, ui.scope_id().with("pages"), Sense::drag());
        let sizes = &self.source.sizes;
        let rect_of = |page: usize| {
            let size = vec2(sizes[page][0] as f32, sizes[page][1] as f32) * scale;
            let top = (f64::from(area.top()) + top_of(page)) as f32;
            Rect::from_min_size(pos2(area.center().x - size.x / 2.0, top), size)
        };
        let view = ui.clip_rect();
        // The first page that ends under a height.
        let at = |y: f32| {
            let y = f64::from(y) - f64::from(area.top());
            let (mut low, mut high) = (0, total);
            while low < high {
                let middle = usize::midpoint(low, high);
                if top_of(middle + 1) <= y {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            low
        };
        let seen = at(view.top())..(at(view.bottom()) + 1).min(total);
        stage.moved(ui, total);
        match go.take() {
            Some(page) => {
                let page = page.min(total.saturating_sub(1));
                crate::picture::go_to(ui, rect_of(page).top() - top);
                *current = page;
                stage.landed = Some(page);
                ui.ctx().request_repaint();
            }
            None => {
                let middle = || at(view.center().y).min(total.saturating_sub(1));
                *current = stage.landed.unwrap_or_else(middle);
            }
        }

        stage.wide = self.widest * scale;
        stage.high = whole_size.y;
        stage.fixed = top + total as f32 * GAP;
        stage.page = rect_of(*current).size();
        let ends = |page| (rect_of(page).bottom() - area.top(), top + page as f32 * GAP);
        stage.seen = seen.clone().map(ends).collect();

        self.placed = seen.clone().map(|page| (page, rect_of(page))).collect();

        let dense = ui.ctx().pixels_per_point();
        let side = ui.ctx().input(|i| i.max_texture_side) as f32;
        let mut opened = false;
        let mut again = None;
        let mut wanted = Vec::new();
        let mut used = Vec::new();
        for page in seen.clone() {
            let rect = rect_of(page);
            let name = trf!("Page {x} of {total}", x = page + 1, total = total);
            let resp = ui.interact(rect, ui.scope_id().with(("page", page)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
            opened |= resp.double_clicked();
            let needed = rect.width() * dense;
            let width = whole_width(sizes[page], needed, side);
            let failed = self.failed.get(&page);
            let painter = ui.painter();
            match self.whole.get(&page) {
                Some(whole) => {
                    painter.image(whole.picture.id(), rect, crisol::FULL_UV, Color32::WHITE);
                }
                None => {
                    painter.rect_filled(rect, 0, ui.visuals().extreme_bg_color);
                    if failed.is_none() {
                        let font = crate::fonts::proportional(ui.ctx(), 13.0);
                        let at = middle_seen(rect, view);
                        painter.text(
                            at,
                            egui::Align2::CENTER_CENTER,
                            &name,
                            font,
                            ui.visuals().weak_text_color(),
                        );
                    }
                }
            }
            if failed.is_none() && self.whole.get(&page).is_none_or(|w| w.asked < width) {
                wanted.push(Wanted::Whole { page, width });
            }
            if let Some(level) = level(sizes[page], needed, side) {
                let height = height_at(sizes[page], level);
                let place = |tile: &Tile| {
                    let [x, y, w, h] = tile.area(height_at(sizes[page], tile.level)).map(|v| v as f32);
                    let by = rect.width() / tile.level as f32;
                    Rect::from_min_size(rect.min + vec2(x, y) * by, vec2(w, h) * by)
                };
                let part = rect.intersect(view);
                if part.is_positive() {
                    let by = level as f32 / rect.width() / TILE as f32;
                    let first = (part.min - rect.min) * by;
                    let last = (part.max - rect.min) * by;
                    let most = [level.div_ceil(TILE), height.div_ceil(TILE)];
                    for row in first.y as u32..(last.y.ceil() as u32).min(most[1]) {
                        for column in first.x as u32..(last.x.ceil() as u32).min(most[0]) {
                            used.push(Tile {
                                page,
                                level,
                                column,
                                row,
                            });
                        }
                    }
                }
                // Those of another size stay under the new ones until they come.
                let (now, before): (Vec<_>, Vec<_>) = self
                    .tiles
                    .iter()
                    .filter(|(t, _)| t.page == page)
                    .partition(|(t, _)| t.level == level);
                for (tile, picture) in before.into_iter().chain(now) {
                    painter.image(picture.id(), place(tile), crisol::FULL_UV, Color32::WHITE);
                }
            }
            let line = Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
            ui.painter().rect_stroke(rect, 0, line, egui::StrokeKind::Outside);
            if let Some(why) = failed
                && !self.whole.contains_key(&page)
            {
                let room = Rect::from_center_size(middle_seen(rect, view), vec2(rect.width().min(320.0), 90.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(tr("This page could not be shown."));
                        if !why.is_empty() {
                            ui.weak(why);
                        }
                        if Button::new(tr("Try again")).size(Size::Sm).show(ui).clicked() {
                            again = Some(page);
                        }
                    });
                });
            }
        }
        let missing = |t: &&Tile| !self.tiles.contains_key(t) && !self.failed.contains_key(&t.page);
        let tiles: Vec<Wanted> = used.iter().filter(missing).map(|t| Wanted::Tile(*t)).collect();
        if tiles.is_empty() {
            self.tiles
                .retain(|t, _| used.iter().any(|u| (u.page, u.level) == (t.page, t.level)));
        }
        // First what is seen, then sharper, and then the pages around, as they will be seen.
        wanted.sort_by_key(|w| match w {
            Wanted::Whole { page, .. } => self.whole.contains_key(page),
            Wanted::Tile(_) => true,
        });
        wanted.extend(tiles);
        // Not when they would be forgotten at once for lack of room.
        let pixels = |w: &Whole| w.picture.resolution()[0] * w.picture.resolution()[1];
        let room = self.whole.values().map(pixels).sum::<usize>() < MAX_PIXELS / 2;
        if wanted.is_empty() && self.job.is_none() && room {
            let around = [seen.end, seen.end + 1, seen.start.wrapping_sub(1)];
            let missing = |p: &usize| *p < total && !self.whole.contains_key(p) && !self.failed.contains_key(p);
            wanted.extend(around.into_iter().filter(missing).map(|page| Wanted::Whole {
                page,
                width: whole_width(sizes[page], sizes[page][0] as f32 * scale * dense, side),
            }));
        }
        // A program that is ready costs nothing to ask again, so the first one is seen sooner.
        wanted.truncate(if self.source.plugin.manifest.session { 2 } else { 4 });
        if let Some(page) = again {
            self.failed.remove(&page);
            ui.ctx().request_repaint();
        }
        self.forget(*current, |page| seen.contains(&page), &used);
        self.ask(wanted);
        crate::picture::drag(ui, &over, area);
        opened
    }
}

/// A picture as the graphics take it: one that is too large is made smaller.
fn picture_of(frame: &DecodedFrame, side: u32) -> egui::ColorImage {
    let of = |w: u32, h: u32, rgba: &[u8]| egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba);
    let (w, h) = (frame.width, frame.height);
    if w.max(h) > side
        && let Some(large) = image::RgbaImage::from_raw(w, h, frame.rgba.clone())
    {
        let by = f64::from(side) / f64::from(w.max(h));
        let less = |v: u32| ((f64::from(v) * by) as u32).max(1);
        let small = image::imageops::thumbnail(&large, less(w), less(h));
        return of(small.width(), small.height(), &small);
    }
    of(w, h, &frame.rgba)
}

/// The middle of the part of a page that is on screen.
fn middle_seen(page: Rect, view: Rect) -> Pos2 {
    let seen = page.intersect(view);
    if seen.is_positive() {
        seen.center()
    } else {
        page.center()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_that_are_missing_or_absurd() {
        assert_eq!(LazySource::sizes(2, Vec::new(), None), [[1000, 1414]; 2]);
        assert_eq!(LazySource::sizes(2, Vec::new(), Some([10, 20])), [[10, 20]; 2]);
        let known = vec![[100, 200], [0, 5], [1, u32::MAX], [1, 900]];
        assert_eq!(
            LazySource::sizes(5, known, None),
            [[100, 200], [100, 200], [100, 200], [1, 50], [100, 200]]
        );
        assert_eq!(LazySource::sizes(u32::MAX, Vec::new(), None).len(), 20_000);
    }

    #[test]
    fn a_picture_that_is_too_large_is_made_smaller() {
        let frame = DecodedFrame {
            rgba: vec![255; 300 * 100 * 4],
            width: 300,
            height: 100,
            delay_ms: 0,
            label: None,
        };
        assert_eq!(picture_of(&frame, 150).resolution(), [150, 50]);
        assert_eq!(picture_of(&frame, 300).resolution(), [300, 100]);
    }

    #[test]
    fn whole_until_it_is_too_large_and_then_in_tiles() {
        let paper = [1000, 1414];
        assert_eq!(whole_width(paper, 300.0, 16384.0), 512);
        assert_eq!(whole_width(paper, 9000.0, 16384.0), 2048);
        // A long one is not wider than its height allows.
        assert_eq!(whole_width([100, 1000], 9000.0, 16384.0), 409);
        assert_eq!(level(paper, 2000.0, 16384.0), None);
        assert_eq!(level(paper, 4000.0, 16384.0), Some(4096));
        assert_eq!(level(paper, 1e9, 16384.0), Some(16384));
        // With graphics that take less.
        assert_eq!(whole_width(paper, 9000.0, 2048.0), 1448);
        // The last ones have what is left.
        let tile = |column, row| Tile {
            page: 0,
            level: 4096,
            column,
            row,
        };
        assert_eq!(tile(3, 0).area(5792), [3072, 0, 1024, 1024]);
        assert_eq!(tile(0, 5).area(5792), [0, 5120, 1024, 672]);
    }
}
