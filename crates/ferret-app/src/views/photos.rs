//! The photos view: the pictures and videos of a folder, whole, in rows that fill the width,
//! under the month, year or day they were taken.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crisol::components::prelude::*;
use crisol::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, pos2, vec2};
use crisol::theme;
use ferret_core::entry::Entry;
use ferret_core::group::Group;
use ferret_core::i18n::tr;
use ferret_core::photos::{self, Period, Photo};
use ferret_core::trf;
use ferret_core::worker::{self, Job};

use crate::app::App;
use crate::button::Button;
use crate::commands::Command;
use crate::dnd::PRIORITY_BACKGROUND;
use crate::tab::Location;

use super::{list_row, marquee, touch_scroll};

const GAP: f32 = 4.0;
/// Photos read before the window hears of them.
const BATCH: usize = 64;
/// How tall the rows can be.
pub const HEIGHTS: std::ops::RangeInclusive<u16> = 90..=280;

type Stamp = Option<SystemTime>;

/// What is known of the photos that were seen.
#[derive(Default)]
pub struct PhotoState {
    known: HashMap<PathBuf, (Stamp, Photo)>,
    job: Option<Job<Vec<(PathBuf, Stamp, Photo)>>>,
    /// How many are being read and how many have been.
    asked: usize,
    read: usize,
    /// Grows when more is known.
    turn: u64,
    /// Where each photo was drawn the last time, for the arrow keys.
    pub(crate) places: Vec<Rect>,
    /// The group to go to.
    go_to: Option<usize>,
    /// The picture that stands for each folder inside, when it has one.
    covers: HashMap<PathBuf, Option<PathBuf>>,
    cover_job: Option<Job<(PathBuf, Option<PathBuf>)>>,
}

/// The first picture or video of a folder, by name. Only so many of its files are looked at.
fn cover_of(folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .take(500)
        .map(|e| e.path())
        .filter(|p| ferret_core::media::has_thumbnail(p) && p.is_file())
        .min()
}

impl PhotoState {
    /// The photo above or below another one.
    pub(crate) fn step(&self, from: usize, down: bool) -> Option<usize> {
        let here = self.places.get(from)?;
        let further = |r: &Rect| {
            if down {
                r.top() > here.bottom()
            } else {
                r.bottom() < here.top()
            }
        };
        let apart = |r: &Rect| {
            let y = (r.center().y - here.center().y).abs();
            (y.round() as i64, (r.center().x - here.center().x).abs().round() as i64)
        };
        let near = self.places.iter().enumerate().filter(|(_, r)| further(r));
        near.min_by_key(|(_, r)| apart(r)).map(|(i, _)| i)
    }
}

impl App {
    pub(crate) fn poll_photos(&mut self) {
        let Some(job) = &self.photos.job else { return };
        for batch in job.drain() {
            self.photos.read += batch.len();
            self.photos.turn += 1;
            let news = batch.into_iter().map(|(path, stamp, photo)| (path, (stamp, photo)));
            self.photos.known.extend(news);
        }
        if self.photos.read >= self.photos.asked {
            self.photos.job = None;
        }
    }

    /// Reads the photos that are not known. True when none is left.
    fn read_photos(&mut self) -> bool {
        if self.photos.job.is_some() {
            return false;
        }
        let tab = self.tab();
        let new: Vec<(PathBuf, Stamp)> = tab
            .shown()
            .iter()
            .filter(|e| ferret_core::media::has_thumbnail(&e.path))
            .filter(|e| {
                self.photos
                    .known
                    .get(&e.path)
                    .is_none_or(|(stamp, _)| *stamp != e.modified)
            })
            .map(|e| (e.path.clone(), e.modified))
            .collect();
        if new.is_empty() {
            return true;
        }
        if self.photos.known.len() > 50_000 {
            self.photos.known.clear();
        }
        self.photos.asked = new.len();
        self.photos.read = 0;
        self.photos.job = Some(worker::spawn("photos", self.waker.clone(), move |out, cancel| {
            for batch in new.chunks(BATCH) {
                if cancel.is_cancelled() {
                    return;
                }
                out.send(photos::read_all(batch));
            }
        }));
        false
    }

    /// Puts the photos of the tab in order, the newest first, with their headings.
    fn arrange_photos(&mut self) {
        let period = self.settings.photo_period;
        let key = (self.photos.turn, period);
        if self.tab().photos == Some(key) {
            return;
        }
        // From the files as the filter leaves them.
        self.tab_mut().refilter();
        let known = &self.photos.known;
        let tab = self.tab();
        let mut order: Vec<(Photo, usize)> = tab
            .visible
            .iter()
            .filter_map(|&i| {
                let (_, photo) = known.get(&tab.shown().get(i)?.path)?;
                Some((*photo, i))
            })
            .collect();
        order.sort_by_key(|(photo, _)| std::cmp::Reverse(photo.taken));
        let mut groups: Vec<Group> = Vec::new();
        for (row, (photo, _)) in order.iter().enumerate() {
            let label = photos::heading(photo.taken, period);
            match groups.last_mut() {
                Some(group) if group.label == label => group.count += 1,
                _ => groups.push(Group {
                    label,
                    start: row,
                    count: 1,
                }),
            }
        }
        let tab = self.tab_mut();
        tab.visible = order.into_iter().map(|(_, i)| i).collect();
        tab.groups = groups;
        tab.photos = Some(key);
        // The cursor stays on its photo.
        let chosen = tab.selected.iter().next().cloned();
        tab.cursor = chosen.and_then(|path| tab.row_of(&path));
    }

    pub(super) fn photos_view(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let ready = self.read_photos();
        self.arrange_photos();
        self.photo_bar(ui, ready, commands);
        self.photo_folders(ui, commands);
        let rect = ui.available_rect_before_wrap();
        let none = ready && self.tab().visible.is_empty();
        let called = if none {
            tr("No pictures or videos here")
        } else {
            tr("Photos")
        };
        let bg = self.background_area(ui, "ferret-photos-bg", called);
        if let Some(action) = self.drop_here() {
            let label = self.tab().location.label();
            let square = egui::CornerRadius::ZERO;
            self.dnd
                .register_rect(ui, bg.rect, action, PRIORITY_BACKGROUND, square, label);
        }
        if self.tab().visible.is_empty() {
            if ready {
                let (title, hint) = (
                    tr("No pictures or videos here"),
                    tr("Another view shows the rest of the files."),
                );
                crate::states::empty_state(ui, &mut self.icons, rect, "image", title, hint);
            }
            self.background_menu(&bg, commands);
            return;
        }
        self.thumbs.set_size(crate::thumbs::GALLERY_SIZE);
        let heading = list_row(ui.ctx()) + 4.0;
        let width = (rect.width() - 14.0).max(80.0);
        let (places, headings, height) = self.photo_places(width, heading);
        let mut scroll = touch_scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false]));
        let cursor = self.tab().cursor.and_then(|c| places.get(c)).copied();
        if std::mem::take(&mut self.tab_mut().scroll_to_cursor)
            && let Some(at) = cursor
        {
            scroll = scroll.vertical_scroll_offset((at.center().y - rect.height() / 2.0).max(0.0));
        }
        if let Some(top) = self.photos.go_to.take().and_then(|g| headings.get(g)) {
            scroll = scroll.vertical_scroll_offset(*top);
        }
        let side = ui.scope_id();
        let scroll = self.marquee_scrolled(side, scroll);
        let groups = self.tab().groups.clone();
        let output = scroll.show_viewport(ui, |ui, view| {
            ui.set_height(height);
            ui.set_width(ui.available_width());
            let origin = ui.max_rect().min.to_vec2();
            for (group, top) in groups.iter().zip(&headings) {
                let end = group.start + group.count;
                let bottom = places.get(end - 1).map_or(*top, |r| r.bottom());
                if bottom < view.top() || *top > view.bottom() {
                    continue;
                }
                let line = Rect::from_min_size(pos2(0.0, *top), vec2(width, heading)).translate(origin);
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(line).scope_id(side.with("photos")),
                    |ui| {
                        self.group_heading(ui, group, heading);
                    },
                );
                for (row, place) in places.iter().enumerate().take(end).skip(group.start) {
                    if place.bottom() < view.top() || place.top() > view.bottom() {
                        continue;
                    }
                    if let Some(entry) = self.tab().visible_entry(row).cloned() {
                        self.photo(ui, side, row, &entry, place.translate(origin), commands);
                    }
                }
            }
        });
        if self.marquee.is_some() {
            let mut layout = marquee::Layout::rows(width, heading);
            layout.places.clone_from(&places);
            self.follow_marquee(ui, side, layout, &output);
        }
        if !self.drawing_other {
            self.photos.places = places;
        }
        self.background_menu(&bg, commands);
    }

    /// Where each photo goes, where each heading, and how tall it all is.
    fn photo_places(&self, width: f32, heading: f32) -> (Vec<Rect>, Vec<f32>, f32) {
        let tab = self.tab();
        let asked = f32::from(self.settings.photo_height.clamp(*HEIGHTS.start(), *HEIGHTS.end()));
        let ratio = |row: usize| {
            let known = tab.visible_entry(row).and_then(|e| self.photos.known.get(&e.path));
            known.map_or(1.0, |(_, photo)| photo.ratio)
        };
        let (mut places, mut headings, mut top) = (Vec::with_capacity(tab.visible.len()), Vec::new(), 0.0);
        for group in &tab.groups {
            headings.push(top);
            top += heading;
            let ratios: Vec<f32> = (group.start..group.start + group.count).map(ratio).collect();
            for row in photos::rows(&ratios, width, asked, GAP) {
                let mut left = 0.0;
                for ratio in &ratios[row.first..row.first + row.count] {
                    let size = vec2(ratio * row.height, row.height);
                    places.push(Rect::from_min_size(pos2(left, top), size));
                    left += size.x + GAP;
                }
                top += row.height + GAP;
            }
            top += 6.0;
        }
        (places, headings, top)
    }

    fn photo(
        &mut self,
        ui: &mut egui::Ui,
        side: egui::Id,
        row: usize,
        entry: &Entry,
        rect: Rect,
        commands: &mut Vec<Command>,
    ) {
        let t = theme::current(ui.ctx());
        let response = ui.interact(rect, side.with(("photo", &entry.path)), Sense::click_and_drag());
        let selected = self.tab().selected.contains(&entry.path);
        ui.painter().rect_filled(rect, 3, t.surface);
        if let Some(tex) = self.thumbs.get(&entry.path) {
            // It fills its place; one whose shape was not known is shown whole.
            let size = tex.resolution_vec2();
            let scale = (rect.width() / size.x).min(rect.height() / size.y);
            let whole = Rect::from_center_size(rect.center(), size * scale);
            let near = (whole.width() - rect.width()).abs() < 3.0 && (whole.height() - rect.height()).abs() < 3.0;
            let at = if near { rect } else { whole };
            ui.painter().image(tex.id(), at, crisol::FULL_UV, Color32::WHITE);
        } else {
            self.icons.paint(ui, "image", rect.center(), 22.0, t.text_muted);
        }
        if ferret_core::media::is_video(&entry.path) {
            super::grid::paint_video_marks(ui, rect, self.thumbs.duration(&entry.path));
        }
        let accent = |width: f32| egui::Stroke::new(width, t.accent);
        if selected {
            ui.painter().rect_filled(rect, 3, t.accent.gamma_multiply(0.22));
            ui.painter().rect_stroke(rect, 3, accent(3.0), egui::StrokeKind::Inside);
        } else if response.hovered() {
            ui.painter().rect_stroke(rect, 3, accent(1.5), egui::StrokeKind::Inside);
        }
        if self.tab().cursor == Some(row) {
            crate::states::paint_focus_ring(ui, rect, 3);
        }
        self.paint_label_dot(ui, &entry.path, rect.min + vec2(9.0, 9.0), 4.5);
        super::tell_item(&response, selected, &entry.name);
        let response = response.on_hover_text(&entry.name);
        self.row_interaction(ui, row, entry, &response, commands);
    }

    /// By year, month or day, the month to go to, and the size.
    fn photo_bar(&mut self, ui: &mut egui::Ui, ready: bool, commands: &mut Vec<Command>) {
        let t = theme::current(ui.ctx());
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let periods = [
                (Period::Year, tr("Years")),
                (Period::Month, tr("Months")),
                (Period::Day, tr("Days")),
            ];
            for (period, name) in periods {
                let on = self.settings.photo_period == period;
                if Button::new(name)
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .selected(on)
                    .show(ui)
                    .clicked()
                {
                    commands.push(Command::PhotosBy(period));
                }
            }
            let groups = self.tab().groups.clone();
            if groups.len() > 1 {
                let button = Button::new(tr("Go to…"))
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui);
                egui::Popup::menu(&button).show(|ui| {
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for (i, group) in groups.iter().enumerate() {
                            let text = format!("{}  ({})", group.label, group.count);
                            if ui.button(text).clicked() {
                                self.photos.go_to = Some(i);
                                ui.close();
                            }
                        }
                    });
                });
            }
            if !ready {
                let (n, total) = (self.photos.read, self.photos.asked);
                let text = trf!("Reading photos: {n} of {total}", n = n, total = total);
                ui.label(RichText::new(text).color(t.text_muted));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(10.0);
                ui.spacing_mut().slider_width = 110.0;
                let slider = ui.add(egui::Slider::new(&mut self.settings.photo_height, HEIGHTS).show_value(false));
                slider.widget_info(|| {
                    egui::WidgetInfo::slider(true, f64::from(self.settings.photo_height), tr("Size of the photos"))
                });
                let slider = slider.on_hover_text(tr("Size of the photos"));
                if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                    self.save_settings();
                }
            });
        });
        // Ctrl and the wheel, as in other programs of photos.
        let over = ui.rect_contains_pointer(ui.max_rect());
        let zoom = ui.input(|i| i.zoom_delta());
        if over && zoom != 1.0 {
            let height = f32::from(self.settings.photo_height) * zoom;
            self.settings.photo_height = (height.round() as u16).clamp(*HEIGHTS.start(), *HEIGHTS.end());
        }
    }

    /// Looks for the covers of the folders that have not been looked into.
    fn read_covers(&mut self, folders: &[(String, PathBuf)]) {
        if let Some(job) = &self.photos.cover_job {
            let found = job.drain();
            self.photos.covers.extend(found);
            if folders.iter().all(|(_, p)| self.photos.covers.contains_key(p)) {
                self.photos.cover_job = None;
            }
            return;
        }
        let new: Vec<PathBuf> = folders
            .iter()
            .map(|(_, p)| p.clone())
            .filter(|p| !self.photos.covers.contains_key(p))
            .collect();
        if new.is_empty() {
            return;
        }
        if self.photos.covers.len() > 5_000 {
            self.photos.covers.clear();
        }
        self.photos.cover_job = Some(worker::spawn("covers", self.waker.clone(), move |out, cancel| {
            for folder in new {
                if cancel.is_cancelled() {
                    return;
                }
                let cover = cover_of(&folder);
                out.send((folder, cover));
            }
        }));
    }

    /// The folders inside, that are not photos, each with its cover: a click opens them in this
    /// view.
    fn photo_folders(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        let folders: Vec<(String, PathBuf)> = self
            .tab()
            .shown()
            .iter()
            .filter(|e| e.is_dir())
            .take(200)
            .map(|e| (e.name.clone(), e.path.clone()))
            .collect();
        if folders.is_empty() {
            return;
        }
        // Not on a server or in an archive: looking inside would bring them.
        if self.current_dir().is_some() {
            self.read_covers(&folders);
        }
        egui::ScrollArea::horizontal()
            .id_salt("ferret-photo-folders")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    for (name, path) in folders {
                        if self.folder_tile(ui, &name, &path) {
                            commands.push(Command::Go(Location::Dir(path)));
                        }
                    }
                });
            });
        ui.add_space(8.0);
    }

    fn folder_tile(&mut self, ui: &mut egui::Ui, name: &str, path: &Path) -> bool {
        let t = theme::current(ui.ctx());
        let size = vec2(132.0, 112.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        if !ui.is_rect_visible(rect) {
            return response.clicked();
        }
        let corners = crisol::style::get(ui.ctx()).container();
        let cover = Rect::from_min_size(rect.min, vec2(size.x, 88.0));
        ui.painter().rect_filled(cover, corners, t.surface);
        let picture = self.photos.covers.get(path).cloned().flatten();
        if let Some(tex) = picture.and_then(|p| self.thumbs.get(&p)) {
            // Cut to the shape of the tile.
            let of = tex.resolution_vec2();
            let scale = (cover.width() / of.x).max(cover.height() / of.y);
            let part = cover.size() / (of * scale);
            let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
            egui::Image::new(&tex).uv(uv).corner_radius(corners).paint_at(ui, cover);
            let mark = pos2(cover.left() + 14.0, cover.bottom() - 13.0);
            ui.painter().circle_filled(mark, 10.0, Color32::from_black_alpha(150));
            self.icons.paint(ui, "folder", mark, 12.0, Color32::WHITE);
        } else {
            self.icons.paint(ui, "folder", cover.center(), 34.0, t.accent);
        }
        if response.hovered() {
            let stroke = egui::Stroke::new(1.5, t.accent);
            ui.painter()
                .rect_stroke(cover, corners, stroke, egui::StrokeKind::Inside);
        }
        let font = crate::fonts::proportional(ui.ctx(), 12.0);
        let text = crate::fonts::one_line(ui, name, font, t.text, size.x - 4.0);
        let at = pos2(rect.center().x - text.size().x / 2.0, cover.bottom() + 4.0);
        ui.painter().galley(at, text, t.text);
        response.on_hover_text(name).clicked()
    }
}
