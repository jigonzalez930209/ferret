//! Full-window picture viewer (Shift+Space on an image or video): the full-size
//! picture, arrow keys through the folder's pictures, wheel zoom and drag to pan,
//! fit / fill, and a slideshow. Sound and video are played here too.
use ferret_core::i18n::tr;
use std::path::{Path, PathBuf};

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, Key, Rect, RichText, Sense, TextureHandle, TextureOptions, Vec2, pos2, vec2};
use ferret_core::media;
use ferret_core::preview::Image;
use ferret_core::worker::{self, Job};

use crate::app::App;
use crate::picture::Fit;

/// Longest side of the full-size picture.
const FULL_SIZE: u32 = 2560;

#[derive(Default)]
pub struct Lightbox {
    open_when_listed: Option<PathBuf>,
    path: Option<PathBuf>,
    job: Option<Job<Image>>,
    texture: Option<TextureHandle>,
    pub zoom: f32,
    pub pan: Vec2,
    /// Fill the window (crop) instead of fitting the whole picture.
    pub fill: bool,
    pub slideshow: bool,
    next_at: f64,
    /// Measures what is on screen.
    pub ruler: crate::ruler::Ruler,
    /// The texts found in it.
    pub texts: crate::ruler::Texts,
    /// What an action has found in a picture, until the picture is on screen.
    pub(crate) found: Option<(PathBuf, crate::ruler::Texts)>,
    /// The width and height of the file.
    pixels: Option<[f64; 2]>,
    /// How far the keys have moved a document.
    keys: Vec2,
}

/// The bar over what is shown.
const BAR: f32 = 44.0;

/// Moves a picture so that the point under the pointer stays there when it grows `by` times.
/// `at` is the pointer from the middle of the window.
fn anchored(pan: Vec2, at: Vec2, by: f32) -> Vec2 {
    at + (pan - at) * by
}

/// Pictures the lightbox can show.
pub fn viewable(path: &Path) -> bool {
    media::has_thumbnail(path)
}

/// Sound and video that can be played here.
fn playable(path: &Path) -> bool {
    ferret_core::player::can_play(path).is_ok()
}

/// Ctrl+C, which arrives as an event of its own.
fn copies(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
}

fn same_kind(a: &Path, b: &Path) -> bool {
    let kind = |p: &Path| p.extension().map(|e| e.to_ascii_lowercase());
    kind(a).is_some() && kind(a) == kind(b)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    In,
    Out,
    Back,
}

/// The keys of the size, with Ctrl or without it.
fn zoom_keys(ctx: &egui::Context) -> Option<Way> {
    let keys = [
        (Key::Plus, Way::In),
        (Key::Equals, Way::In),
        (Key::Minus, Way::Out),
        (Key::Num0, Way::Back),
    ];
    let with = [egui::Modifiers::NONE, egui::Modifiers::COMMAND];
    ctx.input_mut(|i| {
        let pressed = |&(key, _): &(Key, Way)| with.iter().any(|m| i.consume_key(*m, key));
        keys.into_iter().find(pressed).map(|(_, way)| way)
    })
}

impl App {
    /// The image lightbox is open on a picture.
    pub fn image_lightbox_active(&self) -> bool {
        let Some(path) = self.preview.path.as_deref().filter(|_| self.preview.lightbox_open) else {
            return false;
        };
        // On the way to another file of the same kind, what there is to see is not known yet.
        let next = || self.preview.loading() && self.lightbox.path.as_deref().is_some_and(|p| same_kind(p, path));
        viewable(path) || playable(path) || self.preview.shown.has_frames() || next()
    }

    /// Pictures of the current folder in view order; for a document, those of its kind.
    fn lightbox_items(&self) -> Vec<PathBuf> {
        let tab = self.tab();
        let current = self.preview.path.as_deref().unwrap_or(Path::new(""));
        let wanted = |p: &Path| {
            if media::is_audio(current) {
                media::is_audio(p)
            } else if viewable(current) {
                viewable(p)
            } else {
                same_kind(p, current)
            }
        };
        (0..tab.visible.len())
            .filter_map(|row| tab.visible_entry(row))
            .filter(|e| !e.is_dir() && wanted(&e.path))
            .map(|e| e.path.clone())
            .collect()
    }

    /// Shows picture `step` places away (wrapping), selecting it in the list.
    pub fn lightbox_step(&mut self, step: isize) {
        let items = self.lightbox_items();
        let Some(current) = self.preview.path.clone() else {
            return;
        };
        if items.is_empty() {
            return;
        }
        let i = items.iter().position(|p| *p == current).unwrap_or(0) as isize;
        let n = items.len() as isize;
        let next = items[((i + step).rem_euclid(n)) as usize].clone();
        let playing = self.playback.is_playing();
        self.select_only(&next);
        self.lightbox.zoom = 1.0;
        self.lightbox.pan = Vec2::ZERO;
        // One song after another; a picture in between stays quiet.
        if playing && next != current && playable(&next) {
            self.preview_follow_selection();
            self.toggle_play(&next);
        }
    }

    /// A double click on sound, video or a picture: opened here, in the whole window. False
    /// when it is not for Ferret and its application has to open it.
    pub(crate) fn open_here(&mut self, path: &Path) -> bool {
        if !self.opens_here(path) {
            return false;
        }
        let tab = self.tab();
        let listed = tab.shown().iter().any(|e| e.path == path);
        // Out of another folder, as from the recent files: there it is opened, once it is listed.
        if !listed && tab.selected_paths() != [path] {
            if tab.location.dir().is_some_and(|d| path.parent() == Some(d)) || !path.is_file() {
                return false;
            }
            self.go_to_item(path.to_path_buf());
            self.lightbox.open_when_listed = Some(path.to_path_buf());
            return true;
        }
        self.select_only(path);
        self.preview.lightbox_open = true;
        self.lightbox.zoom = 1.0;
        self.lightbox.pan = Vec2::ZERO;
        self.preview_follow_selection();
        if self.preview.path.as_deref() != Some(path) {
            self.preview.lightbox_open = false;
            return false;
        }
        if playable(path) && !self.playback.is_playing() {
            self.toggle_play(path);
        }
        true
    }

    /// Whether opening the file shows it in Ferret instead of in its application.
    pub fn opens_here(&self, path: &Path) -> bool {
        self.settings.open_media_here && (ferret_core::preview::is_image(path) || playable(path))
    }

    /// Opens what was asked for in another folder once that folder has it.
    pub(crate) fn open_listed(&mut self) {
        let Some(path) = self.lightbox.open_when_listed.clone() else {
            return;
        };
        let tab = self.tab();
        let there = tab.location.dir().is_some_and(|d| path.parent() == Some(d));
        if there && tab.shown().iter().any(|e| e.path == path) {
            self.lightbox.open_when_listed = None;
            self.open_here(&path);
        } else if !there || tab.select_after_load.is_none() {
            // Gone somewhere else, or the folder does not show it.
            self.lightbox.open_when_listed = None;
        }
    }

    /// Back to the files; what was playing is paused.
    pub(crate) fn close_lightbox(&mut self) {
        self.preview.lightbox_open = false;
        self.lightbox.slideshow = false;
        self.pause_player();
    }

    fn select_only(&mut self, path: &Path) {
        let tab = self.tab();
        let index = (0..tab.visible.len()).find(|&r| tab.visible_entry(r).is_some_and(|e| e.path == path));
        let tab = self.tab_mut();
        tab.selected.clear();
        tab.selected.insert(path.to_path_buf());
        if let Some(i) = index {
            tab.cursor = Some(i);
            tab.anchor = Some(i);
            tab.scroll_to_cursor = true;
        }
    }

    /// Keys while the lightbox shows a picture; returns true when it took the keyboard.
    pub fn lightbox_keys(&mut self, ctx: &egui::Context) -> bool {
        let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        if !self.image_lightbox_active() {
            // What a plugin has changed is read again, and for a moment there is no picture.
            let between = self.preview.lightbox_open && self.preview.path.is_none();
            if between && pressed(Key::Escape) {
                self.close_lightbox();
            }
            return between;
        }
        // A question over it has the keys.
        if self.plugin_consent.is_some() || self.plugin_ask.is_some() || self.plugin_form.is_some() {
            return true;
        }
        // So does a field of the form over the pages.
        let shown = &self.preview.shown;
        if shown.arrange.as_ref().is_none_or(|a| !a.open) && shown.fill.as_ref().is_some_and(|f| f.is_writing()) {
            return true;
        }
        // And the model, when it was reached with Tab.
        if shown.solid.as_ref().is_some_and(|s| s.focused) {
            if pressed(Key::Escape) {
                self.close_lightbox();
            }
            return true;
        }
        let plays = self.preview.path.clone().filter(|p| playable(p));
        let measures = self.lightbox.ruler.on && self.measurable();
        if let Some((arrange, _)) = self.preview.shown.arranging() {
            arrange.keys(ctx);
        } else if self.lightbox.ruler.is_writing() {
            // The keys are for its field.
            if pressed(Key::Escape) {
                self.lightbox.ruler.back();
            }
        } else if pressed(Key::Escape) {
            if !self.lightbox.ruler.back() {
                self.close_lightbox();
            }
        } else if self.measurable() && pressed(Key::M) {
            self.lightbox.ruler.on = !self.lightbox.ruler.on;
        } else if measures && self.lightbox.ruler.keys(ctx) {
            // The next point.
        } else if !measures && self.lightbox.texts.keys(ctx) {
            // From one text to another.
        } else if self.lightbox.texts.has_boxes() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::A))
        {
            self.lightbox.texts.select_all();
        } else if self.lightbox.texts.has_boxes() && copies(ctx) {
            self.copy_texts(ctx);
        } else if pressed(Key::Space) {
            match plays {
                Some(path) => self.toggle_play(&path),
                None => self.close_lightbox(),
            }
        } else if self.preview.shown.pages() > 0 && self.page_keys(ctx) {
            // Within the document.
        } else if pressed(Key::ArrowRight) || pressed(Key::ArrowDown) || pressed(Key::PageDown) {
            self.lightbox_step(1);
        } else if pressed(Key::ArrowLeft) || pressed(Key::ArrowUp) || pressed(Key::PageUp) {
            self.lightbox_step(-1);
        } else if pressed(Key::Home) {
            let first = self.lightbox_items().first().cloned();
            if let Some(p) = first {
                self.select_only(&p);
            }
        } else if pressed(Key::End) {
            let last = self.lightbox_items().last().cloned();
            if let Some(p) = last {
                self.select_only(&p);
            }
        } else if pressed(Key::F) {
            self.lightbox.fill = !self.lightbox.fill;
            self.lightbox.zoom = 1.0;
            self.lightbox.pan = Vec2::ZERO;
        } else if pressed(Key::S) {
            self.lightbox.slideshow = !self.lightbox.slideshow;
            self.lightbox.next_at = 0.0;
        } else if let Some(way) = zoom_keys(ctx) {
            let lb = &mut self.lightbox;
            let zoom = match way {
                Way::In => (lb.zoom * 1.25).min(16.0),
                Way::Out => (lb.zoom / 1.25).max(0.1),
                Way::Back => 1.0,
            };
            // The middle of the window stays.
            lb.pan = if way == Way::Back {
                Vec2::ZERO
            } else {
                lb.pan * (zoom / lb.zoom)
            };
            lb.zoom = zoom;
        }
        // Other keys must not reach the file list underneath.
        true
    }

    /// A still picture, which has a size to measure.
    fn measurable(&self) -> bool {
        let shown = &self.preview.shown;
        let still = shown.pages() == 0 && shown.solid.is_none() && !shown.is_animated();
        let plays = self.preview.path.as_deref().is_some_and(playable);
        still && !plays
    }

    fn copy_texts(&mut self, ctx: &egui::Context) {
        ctx.copy_text(self.lightbox.texts.text());
        self.toasts.success(tr("Text copied"));
    }

    /// Opens a picture with what an action has found in it.
    pub(crate) fn show_found(&mut self, path: &Path, texts: crate::ruler::Texts) {
        self.select_only(path);
        self.lightbox.found = Some((path.to_path_buf(), texts));
        self.lightbox.path = None;
        self.lightbox.zoom = 1.0;
        self.lightbox.pan = Vec2::ZERO;
        self.preview.lightbox_open = true;
        self.preview_follow_selection();
    }

    /// The keys that move inside a document; left and right go to another file.
    fn page_keys(&mut self, ctx: &egui::Context) -> bool {
        let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        let shown = &mut self.preview.shown;
        let page = shown.current;
        if pressed(Key::ArrowDown) {
            self.lightbox.keys.y += shown.read_on(true).unwrap_or(0.0);
        } else if pressed(Key::ArrowUp) {
            self.lightbox.keys.y += shown.read_on(false).unwrap_or(0.0);
        } else if pressed(Key::PageDown) {
            shown.turn_to(page + 1);
        } else if pressed(Key::PageUp) {
            shown.turn_to(page.saturating_sub(1));
        } else if pressed(Key::Home) {
            shown.turn_to(0);
        } else if pressed(Key::End) {
            shown.turn_to(usize::MAX);
        } else if pressed(Key::F) {
            shown.fit_to(Fit::Page);
        } else if pressed(Key::W) {
            shown.fit_to(Fit::Width);
        } else if let Some(way) = zoom_keys(ctx) {
            shown.zoom = match way {
                Way::In => crate::picture::step(shown.zoom, true),
                Way::Out => crate::picture::step(shown.zoom, false),
                Way::Back => 1.0,
            };
        } else {
            return false;
        }
        true
    }

    /// Draws the picture viewer; returns false when the current item is not a picture.
    pub fn ui_image_lightbox(&mut self, ctx: &egui::Context) -> bool {
        if !self.image_lightbox_active() {
            self.lightbox.slideshow = false;
            return false;
        }
        let Some(path) = self.preview.path.clone() else {
            return false;
        };
        let lb = &mut self.lightbox;
        if lb.path.as_ref() != Some(&path) {
            lb.path = Some(path.clone());
            lb.texture = None;
            lb.pixels = None;
            lb.ruler.forget();
            lb.texts = crate::ruler::Texts::default();
            if lb.zoom == 0.0 {
                lb.zoom = 1.0;
            }
            let p = path.clone();
            let side = FULL_SIZE.min(ctx.input(|i| i.max_texture_side) as u32);
            // What a plugin draws comes only in the size it gives.
            lb.job = viewable(&p).then(|| {
                worker::spawn("lightbox", self.waker.clone(), move |out, _| {
                    if let Ok((img, _)) = media::thumbnail_any(&p, side) {
                        out.send(img);
                    }
                })
            });
        }
        if let Some(img) = lb.job.as_ref().and_then(|j| j.drain().pop()) {
            lb.job = None;
            lb.pixels = Some([f64::from(img.source_width), f64::from(img.source_height)]);
            let color = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
            lb.texture = Some(ctx.load_texture("lightbox", color, TextureOptions::LINEAR));
        }
        // What the action found, or what the previewer of the plugin says.
        if lb.texts.overlay.is_none() {
            if let Some((_, texts)) = lb.found.take_if(|(p, _)| *p == path) {
                lb.texts = texts;
            } else if let Some(loaded) = self.preview.loaded.as_ref().filter(|l| l.props.path == path)
                && let Ok(crate::preview::Body::Plugin {
                    overlay: Some(overlay), ..
                }) = &loaded.body
            {
                lb.texts = crate::ruler::Texts::new(Some((**overlay).clone()));
            }
        }
        let measurable = self.measurable();
        let lb = &mut self.lightbox;
        let now = ctx.input(|i| i.time);
        if lb.slideshow {
            let secs = f64::from(self.settings.slideshow_secs.max(1));
            if lb.next_at == 0.0 {
                lb.next_at = now + secs;
            }
            if now >= lb.next_at {
                lb.next_at = now + secs;
                self.lightbox_step(1);
            }
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                (self.lightbox.next_at - now).max(0.05),
            ));
        }
        let items = self.lightbox_items();
        let index = items.iter().position(|p| *p == path);
        // The full-size picture once loaded, the preview's meanwhile.
        let still = self.settings.reduced_motion;
        self.preview.shown.animate(ctx, still);
        let moving = self.preview.shown.is_animated();
        let full = self.lightbox.texture.clone().filter(|_| !moving);
        let texture = full.or_else(|| self.preview_texture());
        let pages = self.preview.shown.pages() > 0;
        let is_solid = self.preview.shown.solid.is_some();
        let plays = playable(&path);
        if plays {
            self.playback.follow(ctx);
        }
        let video = self.playback.picture_of(&path).cloned();
        let in_video = video.is_some();
        let sound = media::is_audio(&path);
        let texture = video.or(texture).filter(|_| !sound);
        let screen = ctx.content_rect();
        let mut close = false;
        let mut toggle = false;
        let mut asked = None;
        // The plugin and the action that save its pages in another order.
        let arrange = self.preview.loaded.as_ref().and_then(|l| match &l.body {
            Ok(crate::preview::Body::Plugin {
                plugin,
                arrange: Some(action),
                ..
            }) => Some((plugin.clone(), action.clone())),
            _ => None,
        });
        let can_arrange = arrange.is_some();
        let arranging = self.preview.shown.arranging().is_some();
        let mut save = None;
        let mut save_form = false;
        let mut step = 0isize;
        let song = self
            .preview
            .loaded
            .as_ref()
            .and_then(|l| l.media.as_ref())
            .and_then(|m| {
                let tag = |name: &str| {
                    let row = m.rows.iter().find(|(_, k, _)| k.eq_ignore_ascii_case(name));
                    row.map(|(_, _, v)| v.clone())
                };
                let title = tag("title")?;
                Some(match tag("artist") {
                    Some(artist) => format!("{title} · {artist}"),
                    None => title,
                })
            });
        // Over the files, and under the notices and the questions.
        let area = egui::Area::new(egui::Id::unique("ferret-image-lightbox"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                let theme = crisol::theme::current(ui.ctx());
                // A document is on a desk of the colors of the theme; a picture, in the dark.
                let back = if pages {
                    theme.sunken
                } else {
                    Color32::from_black_alpha(250)
                };
                ui.painter().rect_filled(rect, 0, back);
                let lb = &mut self.lightbox;
                let keys = std::mem::take(&mut lb.keys);
                if pages {
                    // From side to side, and from the bar to the bottom.
                    let area = Rect::from_min_max(pos2(rect.left(), rect.top() + BAR), rect.max);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                        match self.preview.shown.arranging() {
                            Some((arrange, pages)) => arrange.show(ui, pages),
                            None => self.preview.shown.ui_full(ui, keys),
                        }
                    });
                } else if let Some(solid) = &mut self.preview.shown.solid {
                    let area = rect.shrink2(vec2(60.0, 52.0));
                    let mut floor = !self.preview.no_floor;
                    let around = crate::solid::Around {
                        icons: &mut self.icons,
                        waker: &self.waker,
                        floor: &mut floor,
                        still,
                        dark: true,
                    };
                    let zoom = &mut self.preview.shown.zoom;
                    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                        solid.show(ui, area.size(), zoom, around)
                    });
                    self.preview.no_floor = !floor;
                } else if let Some(tex) = &texture {
                    let size = tex.resolution_vec2();
                    let mut area = rect.shrink2(vec2(24.0, 56.0));
                    if plays {
                        area.max.y -= 60.0;
                    }
                    let fit = (area.width() / size.x).min(area.height() / size.y);
                    let cover = (area.width() / size.x).max(area.height() / size.y);
                    let base = match (lb.fill, in_video) {
                        (true, false) => cover,
                        // A video is as large as it fits, not as its frames were read.
                        (_, true) => fit,
                        _ => fit.min(1.0),
                    };
                    // The wheel, with Ctrl or not, zooms where the pointer is; dragging moves.
                    let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
                    let by = pinch * (scroll * 0.0015).exp();
                    if by != 1.0
                        && let Some(at) = resp.hover_pos()
                    {
                        let before = lb.zoom;
                        lb.zoom = (before * by).clamp(0.1, 16.0);
                        lb.pan = anchored(lb.pan, at - area.center(), lb.zoom / before);
                    }
                    let mut shown = Rect::from_center_size(area.center() + lb.pan, size * base * lb.zoom);
                    let measures = lb.ruler.on && measurable;
                    let on_text = lb.texts.has_boxes() && lb.texts.is_over(ui, shown);
                    let selects = !measures && (lb.texts.is_selecting() || (resp.drag_started() && on_text));
                    if resp.dragged() && !selects {
                        lb.pan += resp.drag_delta();
                        shown = shown.translate(resp.drag_delta());
                    }
                    if plays && resp.clicked() {
                        toggle = true;
                    }
                    if resp.double_clicked() && !plays && !measures && !on_text {
                        lb.zoom = if (lb.zoom - 1.0).abs() < 0.01 {
                            (1.0 / base).max(1.0)
                        } else {
                            1.0
                        };
                        lb.pan = Vec2::ZERO;
                        shown = Rect::from_center_size(area.center(), size * base * lb.zoom);
                    }
                    ui.painter()
                        .with_clip_rect(rect)
                        .image(tex.id(), shown, crisol::FULL_UV, Color32::WHITE);
                    if let Some(said) = self.playback.said().filter(|_| in_video) {
                        crate::player_ui::subtitle_over(ui, shown.intersect(rect), said);
                    }
                    let over = crate::ruler::Over {
                        scale: lb.texts.overlay.as_ref().and_then(|o| o.scale.as_ref()),
                        pixels: lb.pixels.unwrap_or([f64::from(size.x), f64::from(size.y)]),
                    };
                    // What the keys do is told too.
                    let told = if measures { lb.ruler.told(over) } else { lb.texts.told() };
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                    let name = name.into_iter().chain(told).collect::<Vec<_>>().join(". ");
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
                    ui.ctx().accesskit_node_builder(resp.id, |node| {
                        node.set_live(egui::accesskit::Live::Polite);
                    });
                    if measures {
                        lb.ruler.show(ui, &resp, shown, over);
                        let middle = pos2(rect.center().x, rect.bottom() - 52.0);
                        lb.ruler.bar(ui, middle, &mut self.icons, over);
                    } else if lb.texts.has_boxes() {
                        lb.texts.show(ui, &resp, shown);
                        asked = lb.texts.bar(ui, pos2(rect.center().x, rect.bottom() - 52.0));
                    }
                } else if sound {
                    self.icons.paint(
                        ui,
                        "music",
                        rect.center() - vec2(0.0, 40.0),
                        120.0,
                        Color32::from_gray(150),
                    );
                    if let Some(title) = &song {
                        ui.painter().text(
                            rect.center() + vec2(0.0, 60.0),
                            egui::Align2::CENTER_CENTER,
                            title,
                            crate::fonts::proportional(ui.ctx(), 17.0),
                            Color32::WHITE,
                        );
                    }
                } else {
                    ui.put(
                        Rect::from_center_size(rect.center(), vec2(40.0, 40.0)),
                        egui::Spinner::new(),
                    );
                }
                // Top bar.
                let bar = Rect::from_min_size(rect.min, vec2(rect.width(), BAR));
                let (strong, weak) = if pages {
                    (theme.text, theme.text_muted)
                } else {
                    (Color32::WHITE, Color32::from_gray(170))
                };
                if pages {
                    // What is pressed on the bar is not for the page under it.
                    ui.interact(bar, ui.scope_id().with("lb-bar"), crate::states::BEHIND);
                    ui.painter().rect_filled(bar, 0, theme.surface);
                    let line = egui::Stroke::new(1.0, theme.border);
                    ui.painter().hline(bar.x_range(), bar.bottom(), line);
                } else {
                    ui.painter().rect_filled(bar, 0, Color32::from_black_alpha(120));
                }
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let counter = index
                    .map(|i| format!("{} / {}", i + 1, items.len()))
                    .unwrap_or_default();
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(12.0, 6.0))), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.add(egui::Label::new(RichText::new(&name).color(strong).strong()).truncate());
                        ui.label(RichText::new(&counter).color(weak));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if Button::new(tr("Close"))
                                .size(Size::Sm)
                                .variant(ButtonVariant::Ghost)
                                .text_color(strong)
                                .show(ui)
                                .clicked()
                            {
                                close = true;
                            }
                            if pages {
                                let shown = &mut self.preview.shown;
                                ui.separator();
                                if let Some((arrange, _)) = shown.arranging() {
                                    if arrange.bar(ui, &mut self.icons) {
                                        save = Some(arrange.order());
                                    }
                                    return;
                                }
                                if can_arrange
                                    && IconButton::new("layout-grid", tr("Put the pages in order"))
                                        .show(ui, &mut self.icons)
                                        .clicked()
                                {
                                    shown.start_arranging();
                                }
                                if let Some(fill) = &mut shown.fill {
                                    save_form = fill.bar(ui, &mut self.icons);
                                    ui.separator();
                                }
                                shown.ui_fit(ui, &mut self.icons);
                                shown.ui_zoom(ui, &mut self.icons);
                                ui.separator();
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    shown.ui_page_bar(ui, &mut self.icons);
                                });
                                return;
                            }
                            if plays || is_solid {
                                return;
                            }
                            let show = if lb.slideshow {
                                tr("Pause slideshow")
                            } else {
                                tr("Slideshow")
                            };
                            if Button::new(show)
                                .size(Size::Sm)
                                .variant(ButtonVariant::Ghost)
                                .text_color(Color32::WHITE)
                                .show(ui)
                                .clicked()
                            {
                                lb.slideshow = !lb.slideshow;
                                lb.next_at = 0.0;
                            }
                            if measurable
                                && Button::new(tr("Measure"))
                                    .size(Size::Sm)
                                    .variant(ButtonVariant::Ghost)
                                    .text_color(if lb.ruler.on {
                                        crisol::theme::current(ui.ctx()).accent
                                    } else {
                                        Color32::WHITE
                                    })
                                    .show(ui)
                                    .clicked()
                            {
                                lb.ruler.on = !lb.ruler.on;
                            }
                            let mode = if lb.fill { tr("Fit") } else { tr("Fill") };
                            if Button::new(mode)
                                .size(Size::Sm)
                                .variant(ButtonVariant::Ghost)
                                .text_color(Color32::WHITE)
                                .show(ui)
                                .clicked()
                            {
                                lb.fill = !lb.fill;
                                lb.zoom = 1.0;
                                lb.pan = Vec2::ZERO;
                            }
                            let now = format!("{}%", (lb.zoom * 100.0).round() as u32);
                            let sizes = [
                                ("+", tr("Zoom in"), (lb.zoom * 1.25).min(16.0)),
                                (now.as_str(), tr("Back to 100%"), 1.0),
                                ("−", tr("Zoom out"), (lb.zoom / 1.25).max(0.1)),
                            ];
                            for (text, tip, zoom) in sizes {
                                let button = Button::new(text).size(Size::Sm).variant(ButtonVariant::Ghost);
                                let button = button.text_color(Color32::WHITE).show(ui).on_hover_text(tip);
                                crate::states::name(ui, &button, tip);
                                if button.clicked() {
                                    lb.pan = if text == now {
                                        Vec2::ZERO
                                    } else {
                                        lb.pan * (zoom / lb.zoom)
                                    };
                                    lb.zoom = zoom;
                                }
                            }
                        });
                    });
                });
                if plays {
                    let width = (rect.width() - 140.0).clamp(200.0, 760.0);
                    let at = pos2(rect.center().x, rect.bottom() - 74.0);
                    let area = Rect::from_center_size(at, vec2(width, 72.0));
                    // Clicks on the controls are not for the picture behind.
                    ui.interact(area, ui.scope_id().with("lb-player"), crate::states::BEHIND);
                    let t = crisol::theme::current(ui.ctx());
                    ui.painter().rect_filled(area, 10, t.surface);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(area.shrink2(vec2(14.0, 8.0))), |ui| {
                        self.player_controls(ui, &path);
                    });
                }
                // Side arrows.
                let pointer = ui.ctx().pointer_latest_pos();
                let covered = pages && self.preview.shown.is_wider_than(rect.width() - 120.0);
                for (dir, x) in [(-1isize, rect.left() + 28.0), (1, rect.right() - 28.0)] {
                    // Not over the text, unless the pointer goes for them.
                    let near = pointer.is_some_and(|p| (p.x - x).abs() < 60.0);
                    if items.len() < 2 || arranging || (covered && !near) {
                        continue;
                    }
                    let r = Rect::from_center_size(pos2(x, rect.center().y), vec2(40.0, 64.0));
                    let hit = ui.interact(r, ui.scope_id().with(("lb-arrow", dir)), Sense::click());
                    let tip = if dir < 0 {
                        tr("Previous (Left)")
                    } else {
                        tr("Next (Right)")
                    };
                    hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                    let alpha = if hit.hovered() { 200 } else { 90 };
                    ui.painter().rect_filled(r, 8, Color32::from_black_alpha(alpha));
                    let c = r.center();
                    let s = 8.0 * dir as f32;
                    ui.painter().line_segment(
                        [pos2(c.x - s * 0.5, c.y - 10.0), pos2(c.x + s * 0.5, c.y)],
                        egui::Stroke::new(2.5, Color32::WHITE),
                    );
                    ui.painter().line_segment(
                        [pos2(c.x + s * 0.5, c.y), pos2(c.x - s * 0.5, c.y + 10.0)],
                        egui::Stroke::new(2.5, Color32::WHITE),
                    );
                    if hit.on_hover_text(tip).clicked() {
                        step = dir;
                    }
                }
                let hint = if plays {
                    tr("Space pause · Left / Right other files · Esc close")
                } else if is_solid {
                    tr("Drag to turn · wheel to zoom · right button to move · Left / Right other files · Esc close")
                } else if pages {
                    // The buttons of the bar say it, and nothing is over the page.
                    ""
                } else {
                    tr("Left / Right browse · wheel zoom · drag pan · F fit/fill · M measure · S slideshow · Esc close")
                };
                ui.painter().text(
                    pos2(rect.center().x, rect.bottom() - 18.0),
                    egui::Align2::CENTER_CENTER,
                    hint,
                    crate::fonts::proportional(ui.ctx(), 11.0),
                    Color32::from_gray(150),
                );
            });
        ctx.move_to_top(area.response.layer_id);
        if step != 0 {
            self.lightbox_step(step);
        }
        if toggle {
            self.toggle_play(&path);
        }
        if let (Some(order), Some((plugin, action))) = (save, arrange) {
            let mut call = crate::plugin_v3::Pending::new(&plugin, &action, vec![path.clone()]);
            call.input = Some(order);
            self.handle(ctx, crate::commands::Command::RunPluginOn(Box::new(call)));
        }
        if let (true, Some(fill)) = (save_form, &self.preview.shown.fill)
            && let Some(loaded) = &self.preview.loaded
        {
            let (action, form) = fill.answer();
            let mut call = crate::plugin_v3::Pending::new(&loaded.asked, &action, vec![path.clone()]);
            call.form = Some(form);
            self.handle(ctx, crate::commands::Command::RunPluginOn(Box::new(call)));
        }
        match asked {
            Some(crate::ruler::Asked::Copy) => self.copy_texts(ctx),
            Some(crate::ruler::Asked::Run(call)) => self.handle(ctx, crate::commands::Command::RunPluginOn(call)),
            None => {}
        }
        if close {
            self.close_lightbox();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_grows_under_the_pointer() {
        // The point that was 100 to the right of the middle of the picture stays at `at`.
        let (pan, at) = (vec2(20.0, 10.0), vec2(120.0, 10.0));
        let after = anchored(pan, at, 2.0);
        assert_eq!(after + vec2(200.0, 0.0), at);
        assert_eq!(anchored(after, at, 0.5), pan);
    }
}
