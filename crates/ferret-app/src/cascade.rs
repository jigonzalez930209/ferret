//! Folders that open while files are dragged: hold them over a folder and what is inside
//! opens beside it, and so on, to drop them many folders deep in one gesture.
use std::path::{Path, PathBuf};

use crisol::egui::{self, Context, CornerRadius, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};
use crisol::{Icons, theme};
use ferret_core::entry::{Entry, SortDir, SortKey, sort_entries};
use ferret_core::i18n::tr;
use ferret_core::worker::{self, Job, Waker};

use crate::dnd::{DropAction, DropTarget, PRIORITY_CASCADE};

const WIDTH: f32 = 230.0;
const ROW: f32 = 28.0;
const PAD: f32 = 5.0;
/// Folders seen at once; the rest by going to the edge.
const ROWS: usize = 12;
/// How near the edge the list moves, and how fast, in points a second.
const EDGE: f32 = 22.0;
const SPEED: f32 = 420.0;
/// The time to come back after leaving the open folders.
const GRACE: f64 = 0.45;

/// An open folder, beside the row it came from.
struct Level {
    dir: PathBuf,
    /// The row it opened from.
    from: Rect,
    /// Its folders, or `None` while they are read.
    folders: Option<Vec<Entry>>,
    job: Option<Job<Vec<Entry>>>,
    rect: Rect,
    offset: f32,
}

impl Level {
    fn row(&self, i: usize) -> Rect {
        let top = self.rect.top() + PAD + i as f32 * ROW - self.offset;
        Rect::from_min_size(
            pos2(self.rect.left() + PAD, top),
            vec2(self.rect.width() - PAD * 2.0, ROW),
        )
    }

    fn inside(&self) -> Rect {
        self.rect.shrink(PAD)
    }

    /// The folder of this level at a point.
    fn at(&self, point: Pos2) -> Option<(PathBuf, Rect)> {
        if !self.inside().contains(point) {
            return None;
        }
        let i = ((point.y - self.rect.top() - PAD + self.offset) / ROW).floor().max(0.0) as usize;
        let folder = self.folders.as_ref()?.get(i)?;
        Some((folder.path.clone(), self.row(i)))
    }
}

#[derive(Default)]
pub(crate) struct Cascade {
    levels: Vec<Level>,
    /// The folder waited on, how many levels are open before it, and since when.
    waiting: Option<(PathBuf, usize, f64)>,
    left: Option<f64>,
}

/// Where a list of `height` goes: beside `from`, on the side with room, inside `screen`.
fn place(from: Rect, height: f32, screen: Rect, first: bool, wide_row: bool) -> Rect {
    let size = vec2(WIDTH, height);
    // From a row as wide as the list, below the pointer's side; from others, beside.
    let mut x = if first && wide_row {
        from.left() + 40.0
    } else {
        from.right() + 2.0
    };
    if x + WIDTH > screen.right() - 4.0 {
        x = (from.left() - WIDTH - 2.0).max(screen.left() + 4.0);
    }
    let mut y = if first && wide_row {
        from.bottom() + 1.0
    } else {
        from.top() - PAD
    };
    if y + height > screen.bottom() - 4.0 {
        y = if first && wide_row {
            from.top() - height - 1.0
        } else {
            screen.bottom() - 4.0 - height
        };
    }
    Rect::from_min_size(pos2(x, y.max(screen.top() + 4.0)), size)
}

impl Cascade {
    pub(crate) fn close(&mut self) {
        self.levels.clear();
        self.waiting = None;
        self.left = None;
    }

    /// The folders that are open, the first one first.
    pub(crate) fn open(&self) -> Vec<&Path> {
        self.levels.iter().map(|l| l.dir.as_path()).collect()
    }

    /// The middle of the row of a folder in the open lists.
    pub(crate) fn place_of(&self, folder: &Path) -> Option<Pos2> {
        self.levels.iter().find_map(|level| {
            let i = level.folders.as_ref()?.iter().position(|f| f.path == folder)?;
            let row = level.row(i).center();
            level.inside().contains(row).then_some(row)
        })
    }

    /// `below` is the folder of the window under the pointer, when no open list covers it.
    pub(crate) fn follow(
        &mut self,
        ctx: &Context,
        pointer: Pos2,
        below: Option<(PathBuf, Rect)>,
        dragged: &[PathBuf],
        wait: f64,
        waker: &Waker,
    ) {
        let now = ctx.input(|i| i.time);
        for level in &mut self.levels {
            if let Some(found) = level.job.as_ref().and_then(|job| job.drain().pop()) {
                level.folders = Some(found);
                level.job = None;
            }
        }
        let depth = self.levels.iter().rposition(|l| l.rect.contains(pointer));
        let (found, depth) = match depth {
            Some(i) => (self.levels[i].at(pointer), i + 1),
            None => (below, 0),
        };
        // Back over the row of the list that is open: it stays.
        let home = self.levels.iter().any(|l| l.from.contains(pointer));
        if found.is_none() && depth == 0 && !home {
            self.waiting = None;
            if self.levels.is_empty() {
                return;
            }
            let since = *self.left.get_or_insert(now);
            if now - since > GRACE {
                self.close();
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        self.left = None;
        let Some((dir, from)) = found.filter(|(dir, _)| !dragged.iter().any(|d| dir.starts_with(d))) else {
            self.waiting = None;
            return;
        };
        if self.levels.get(depth).is_some_and(|l| l.dir == dir) {
            self.waiting = None;
            // What was open further in, from another row, closes when another one opens.
            return;
        }
        let since = match &self.waiting {
            Some((path, at, since)) if *path == dir && *at == depth => *since,
            _ => {
                self.waiting = Some((dir.clone(), depth, now));
                now
            }
        };
        // Once a folder is open, the next ones do not make wait so long.
        let wait = if self.levels.is_empty() { wait } else { wait.min(0.3) };
        if now - since < wait {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
            return;
        }
        self.waiting = None;
        self.levels.truncate(depth);
        let listed = dir.clone();
        let job = worker::spawn("cascade", waker.clone(), move |out, _| {
            let mut folders: Vec<Entry> = ferret_core::entry::list_dir(&listed, false)
                .unwrap_or_default()
                .into_iter()
                .filter(Entry::is_dir)
                .collect();
            sort_entries(&mut folders, SortKey::Name, SortDir::Asc);
            out.send(folders);
        });
        self.levels.push(Level {
            dir,
            from,
            folders: None,
            job: Some(job),
            rect: Rect::NOTHING,
            offset: 0.0,
        });
        ctx.request_repaint();
    }

    /// Paints what is open and tells where files can be dropped in it.
    pub(crate) fn show(
        &mut self,
        ctx: &Context,
        icons: &mut Icons,
        light: bool,
        pointer: Pos2,
        dragged: &[PathBuf],
    ) -> Vec<DropTarget> {
        let t = theme::current(ctx);
        let screen = ctx.content_rect();
        let seconds = ctx.input(|i| i.stable_dt).min(0.1);
        let mut targets = Vec::new();
        let layer = LayerId::new(Order::Foreground, egui::Id::unique("ferret-cascade"));
        let front = self.levels.iter().rposition(|l| l.rect.contains(pointer));
        let open: Vec<PathBuf> = self.levels.iter().map(|l| l.dir.clone()).collect();
        for (i, level) in self.levels.iter_mut().enumerate() {
            // An empty folder, or one being read, has room for a line that says so.
            let count = level.folders.as_ref().map_or(1, |f| f.len().max(1));
            let height = count.min(ROWS) as f32 * ROW + PAD * 2.0;
            let wide_row = level.from.width() > WIDTH * 1.5;
            level.rect = place(level.from, height, screen, i == 0, wide_row);
            let hidden = (count as f32 * ROW - (level.rect.height() - PAD * 2.0)).max(0.0);
            if front == Some(i) && hidden > 0.0 {
                let step = if pointer.y < level.rect.top() + EDGE {
                    -SPEED
                } else if pointer.y > level.rect.bottom() - EDGE {
                    SPEED
                } else {
                    0.0
                };
                let to = (level.offset + step * seconds).clamp(0.0, hidden);
                if to != level.offset {
                    level.offset = to;
                    ctx.request_repaint();
                }
            }
            let painter = ctx.layer_painter(layer);
            painter.rect(
                level.rect,
                CornerRadius::same(8),
                t.surface_raised,
                Stroke::new(1.0, t.border),
                StrokeKind::Outside,
            );
            let label = level
                .dir
                .file_name()
                .map_or_else(|| level.dir.display().to_string(), |n| n.to_string_lossy().into_owned());
            targets.push(DropTarget::rect(
                level.rect,
                DropAction::MoveInto(level.dir.clone()),
                PRIORITY_CASCADE,
                CornerRadius::same(8),
                label,
            ));
            let painter = painter.with_clip_rect(level.inside());
            let font = crate::fonts::proportional(ctx, 13.0);
            let Some(folders) = level.folders.as_ref().filter(|f| !f.is_empty()) else {
                let text = if level.folders.is_some() {
                    tr("No folders inside: drop here")
                } else {
                    tr("Reading…")
                };
                let at = pos2(level.rect.left() + 14.0, level.rect.center().y);
                painter.text(at, egui::Align2::LEFT_CENTER, text, font, t.text_muted);
                continue;
            };
            for (n, folder) in folders.iter().enumerate() {
                let row = level.row(n);
                let seen = row.intersect(level.inside());
                if seen.height() < 1.0 {
                    continue;
                }
                let over = front == Some(i) && seen.contains(pointer);
                if over || open.get(i + 1) == Some(&folder.path) {
                    painter.rect_filled(row, 5, if over { t.selection } else { t.hover });
                }
                if let Some((tex, tint)) = crate::views::file_icon(icons, ctx, folder, light, 16.0) {
                    let at = Rect::from_center_size(pos2(row.left() + 15.0, row.center().y), Vec2::splat(16.0));
                    painter.image(tex.id(), at, crisol::FULL_UV, tint);
                }
                let mine = dragged.iter().any(|d| folder.path.starts_with(d));
                let color = if mine { t.text_muted } else { t.text };
                let galley = painter.layout_no_wrap(folder.name.clone(), font.clone(), color);
                let at = pos2(row.left() + 30.0, row.center().y - galley.size().y / 2.0);
                painter
                    .with_clip_rect(
                        Rect::from_min_max(row.min, pos2(row.right() - 6.0, row.bottom())).intersect(level.inside()),
                    )
                    .galley(at, galley, color);
                if !mine {
                    targets.push(DropTarget::rect(
                        seen,
                        DropAction::MoveInto(folder.path.clone()),
                        PRIORITY_CASCADE,
                        CornerRadius::same(5),
                        folder.name.clone(),
                    ));
                }
            }
        }
        targets
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_opens_inside_the_window() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        for from in [
            Rect::from_min_size(pos2(250.0, 100.0), vec2(740.0, 28.0)),
            Rect::from_min_size(pos2(250.0, 570.0), vec2(740.0, 28.0)),
            Rect::from_min_size(pos2(0.0, 570.0), vec2(200.0, 28.0)),
            Rect::from_min_size(pos2(860.0, 300.0), vec2(110.0, 118.0)),
        ] {
            for first in [true, false] {
                let wide = from.width() > WIDTH * 1.5;
                let rect = place(from, 340.0, screen, first, wide);
                assert!(screen.contains_rect(rect), "{from:?} {first} → {rect:?}");
            }
        }
    }
}
