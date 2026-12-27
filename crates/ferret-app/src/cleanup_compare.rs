//! The copies of a file side by side, inside Clean Up: how it looks or starts, and where
//! and from when each copy is, to choose which one stays without leaving the window.
use ferret_core::i18n::tr;
use ferret_core::preview::{self, LoadOptions, Preview};
use ferret_core::trf;
use std::path::{Path, PathBuf};

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::dupes::Group;
use ferret_core::format;
use ferret_core::props::{self, Properties};
use ferret_core::worker::{self, Job, Waker};

use crate::app::App;

/// Copies shown side by side; the rest are only in the list.
const MAX_COPIES: usize = 12;
/// How much of a text is shown.
const TEXT_BYTES: usize = 4 * 1024;
const TEXT_LINES: usize = 8;
const COLUMN: f32 = 230.0;
/// More than a column ever needs.
const MAX_HEIGHT: f32 = 1000.0;
const PICTURE: egui::Vec2 = egui::vec2(COLUMN - 10.0, 130.0);

enum Loaded {
    Copy(usize, Option<Properties>),
    /// The first lines. The copies are equal: one is read.
    Text(Vec<String>),
}

pub struct Compare {
    hash: String,
    job: Job<Loaded>,
    pub copies: Vec<Option<Properties>>,
    pub text: Option<Vec<String>>,
    /// Copies read so far, and whether the window moved to show them once all were.
    read: usize,
    in_view: bool,
}

impl Compare {
    fn start(group: &Group, waker: Waker) -> Self {
        let paths: Vec<PathBuf> = group.files.iter().take(MAX_COPIES).map(|f| f.path.clone()).collect();
        let copies = vec![None; paths.len()];
        let job = worker::spawn("compare-copies", waker, move |out, cancel| {
            for (n, path) in paths.iter().enumerate() {
                out.send(Loaded::Copy(n, props::properties(path).ok()));
            }
            let Some(first) = paths.first().filter(|p| !has_picture(p)) else {
                return;
            };
            let opts = LoadOptions {
                text_limit: TEXT_BYTES,
                source: true,
            };
            if let Ok(Preview::Text { lines, .. }) = preview::load_with(first, true, 64, opts, cancel) {
                let line = |spans: Vec<preview::Span>| spans.into_iter().map(|s| s.text).collect::<String>();
                out.send(Loaded::Text(lines.into_iter().take(TEXT_LINES).map(line).collect()));
            }
        });
        Self {
            hash: group.hash.clone(),
            job,
            copies,
            text: None,
            read: 0,
            in_view: false,
        }
    }

    pub fn is_of(&self, group: &Group) -> bool {
        self.hash == group.hash
    }

    pub fn poll(&mut self) {
        for loaded in self.job.drain() {
            match loaded {
                Loaded::Copy(n, props) => {
                    self.read += 1;
                    if let Some(slot) = self.copies.get_mut(n) {
                        *slot = props;
                    }
                }
                Loaded::Text(lines) => self.text = Some(lines),
            }
        }
    }
}

fn has_picture(path: &Path) -> bool {
    preview::is_image(path) || ferret_core::media::is_video(path)
}

/// Whether the copies do not all say the same.
fn differ<T: PartialEq>(copies: &[Option<Properties>], what: impl Fn(&Properties) -> T) -> bool {
    let mut all = copies.iter().flatten().map(what);
    let first = all.next();
    all.any(|x| Some(x) != first)
}

impl App {
    /// Shows or hides the copies of `group` side by side.
    pub(crate) fn compare_button(&mut self, ui: &mut egui::Ui, group: &Group) {
        let shown = self.cleanup.compare.as_ref().is_some_and(|c| c.is_of(group));
        let label = if shown {
            tr("Hide comparison")
        } else {
            tr("Compare copies")
        };
        let clicked = Button::new(label)
            .size(Size::Sm)
            .variant(ButtonVariant::Ghost)
            .show(ui)
            .on_hover_text(tr("See them side by side to choose which one stays"))
            .clicked();
        if clicked {
            self.cleanup.compare = (!shown).then(|| Compare::start(group, self.waker.clone()));
        }
    }

    /// The copies of the group number `number`, one per column. `show` gets the one to
    /// show in its folder.
    pub(crate) fn compare_copies(
        &mut self,
        ui: &mut egui::Ui,
        number: usize,
        group: &Group,
        show: &mut Option<PathBuf>,
    ) {
        let Some(mut compare) = self.cleanup.compare.take() else {
            return;
        };
        let t = theme::current(ui.ctx());
        ui.label(RichText::new(tr("The content is identical. What differs is in bold.")).color(t.text_muted));
        // As tall as it needs: the list around it scrolls. Otherwise it would be cut to
        // what is left of the window.
        let room = egui::vec2(ui.available_width(), MAX_HEIGHT);
        let columns = ui.allocate_ui(room, |ui| {
            egui::ScrollArea::horizontal()
                .id_salt(("compare-copies", number))
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        for (n, file) in group.files.iter().take(MAX_COPIES).enumerate() {
                            let kept = self.cleanup.keep.get(number) == Some(&n);
                            let edge = if kept { t.success } else { t.border };
                            egui::Frame::new()
                                .stroke(egui::Stroke::new(1.0, edge))
                                .corner_radius(crisol::style::get(ui.ctx()).control())
                                .inner_margin(6)
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(COLUMN);
                                        self.copy_column(ui, &compare, n, &file.path);
                                        ui.horizontal(|ui| {
                                            if ui.radio(kept, tr("Keep this copy")).clicked()
                                                && let Some(k) = self.cleanup.keep.get_mut(number)
                                            {
                                                *k = n;
                                            }
                                            if IconButton::new("folder-open", tr("Show in folder"))
                                                .size(IconButtonSize::Small)
                                                .show(ui, &mut self.icons)
                                                .clicked()
                                            {
                                                *show = Some(file.path.clone());
                                            }
                                        });
                                    });
                                });
                        }
                    });
                });
        });
        if !compare.in_view && compare.read == compare.copies.len() {
            compare.in_view = true;
            columns.response.scroll_to_me(None);
        }
        if group.files.len() > MAX_COPIES {
            let more = group.files.len() - MAX_COPIES;
            ui.label(RichText::new(trf!("{n} more copies are not shown here", n = more)).color(t.text_muted));
        }
        self.cleanup.compare = Some(compare);
    }

    fn copy_column(&mut self, ui: &mut egui::Ui, compare: &Compare, n: usize, path: &Path) {
        let t = theme::current(ui.ctx());
        let light = !self.is_dark();
        ui.allocate_ui_with_layout(PICTURE, egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.set_min_size(PICTURE);
            if let Some(lines) = &compare.text {
                let font = crate::fonts::monospace(ui.ctx(), 10.5);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    for line in lines {
                        let line = RichText::new(line.trim_end()).font(font.clone()).color(t.text_muted);
                        ui.add(egui::Label::new(line).truncate());
                    }
                });
            } else if let Some(tex) = has_picture(path).then(|| self.thumbs.get(path)).flatten() {
                let size = tex.resolution_vec2();
                let scale = (PICTURE.x / size.x).min(PICTURE.y / size.y).min(1.0);
                ui.image((tex.id(), size * scale));
            } else {
                let icon = self.icons.material.file_icon(path, light);
                if let Some(tex) = self.icons.material.texture_sized(ui.ctx(), &icon, light, 48.0) {
                    ui.add_space(36.0);
                    ui.image((tex.id(), egui::vec2(48.0, 48.0)));
                }
            }
        });
        let all = &compare.copies;
        let line = |ui: &mut egui::Ui, text: String, bold: bool| {
            let text = RichText::new(text).size(crate::fonts::size(ui.ctx(), 12.0));
            let text = if bold { text.strong() } else { text.color(t.text_muted) };
            ui.add(egui::Label::new(text).truncate())
        };
        let name = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        line(ui, name(path), differ(all, |p| p.name.clone())).on_hover_text(path.display().to_string());
        let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
        let elsewhere = differ(all, |p| p.path.parent().map(Path::to_path_buf));
        line(ui, folder.clone(), elsewhere).on_hover_text(folder);
        let Some(props) = all.get(n).and_then(Option::as_ref) else {
            return;
        };
        if let Some(time) = props.modified {
            let text = trf!("Modified {when}", when = format::absolute(time));
            line(ui, text, differ(all, |p| p.modified));
        }
        if let Some(time) = props.created {
            let text = trf!("Created {when}", when = format::absolute(time));
            line(ui, text, differ(all, |p| p.created));
        }
        if props.read_only {
            line(ui, tr("Read only").to_owned(), differ(all, |p| p.read_only));
        }
    }
}
