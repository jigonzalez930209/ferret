//! The `datagrid` block of a plugin: a table of any number of rows. Only the rows in sight
//! are asked for, a few hundred at a time, so a table of millions opens and scrolls as fast
//! as a small one.
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::components::prelude::*;
use crisol::egui::{
    self, Align2, CursorIcon, Event, EventFilter, Id, Key, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2,
};
use crisol::{Icons, Theme};
use ferret_core::i18n::tr;
use ferret_core::trf;
use ferret_core::worker::{self, Cancel, Job, Waker};
use ferret_plugins::{Cell, GridColumn, GridData, GridFilter, GridQuery, GridSort, Options, Plugin};

use crate::button::Button;
use crate::fonts;

/// Rows asked for at a time.
const CHUNK: u64 = 200;
/// The most of those kept.
const MOST_CHUNKS: usize = 40;
/// Rows of each request of an export.
const EXPORT_CHUNK: u32 = 2000;
const MOST_COPIED: u64 = 1_000_000;
const TIMEOUT: Duration = Duration::from_secs(60);
const BAR: f32 = 10.0;
const MIN_COLUMN: f32 = 40.0;
/// Letters of a value that are drawn: nobody sees more of them in a cell.
const SHOWN_LETTERS: usize = 300;
/// What to wait after a letter in the filter before looking for it, in seconds.
const PAUSE: f64 = 0.3;

/// The block, as the plugin sent it.
pub struct Grid<'a> {
    pub id: &'a str,
    pub columns: &'a [GridColumn],
    pub rows: u64,
    pub sort: bool,
    pub filter: bool,
}

/// Who has the rows.
pub struct GridSource<'a> {
    pub plugin: &'a Plugin,
    pub path: &'a Path,
    pub options: &'a Options,
    pub waker: &'a Waker,
}

/// How the rows are looked at.
#[derive(Clone, Debug, Default, PartialEq)]
struct View {
    sort: Option<GridSort>,
    filter: Option<GridFilter>,
}

/// What is needed to ask for rows from another thread.
#[derive(Clone)]
struct Asker {
    plugin: Plugin,
    path: PathBuf,
    options: Options,
    grid: String,
    view: View,
}

impl Asker {
    fn rows(&self, first: u64, count: u32, cancel: &Cancel) -> Result<GridData, String> {
        let query = GridQuery {
            grid: self.grid.clone(),
            first,
            count,
            sort: self.view.sort,
            filter: self.view.filter.clone(),
        };
        let mut watch = |_| !cancel.is_cancelled();
        let answer = self
            .plugin
            .query_data(&self.path, &self.options, &query, TIMEOUT, &mut watch);
        answer.map_err(|e| e.to_string())
    }

    /// All the rows between two, piece by piece.
    fn each(
        &self,
        first: u64,
        end: u64,
        cancel: &Cancel,
        mut take: impl FnMut(&[Vec<Cell>], u64) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut at = first;
        while at < end && !cancel.is_cancelled() {
            let count = u32::try_from(end - at).unwrap_or(u32::MAX).min(EXPORT_CHUNK);
            let data = self.rows(at, count, cancel)?;
            if data.rows.is_empty() {
                break;
            }
            at += data.rows.len() as u64;
            take(&data.rows, at)?;
        }
        Ok(())
    }
}

/// All the rows, as they are filtered and sorted, to a CSV file.
pub struct Export {
    ask: Asker,
    titles: Vec<Cell>,
    total: u64,
}

impl Export {
    /// Writes a new file in `folder`. None when it was cancelled: nothing is left then.
    pub fn save(
        &self,
        folder: &Path,
        cancel: &Cancel,
        tell: &mut dyn FnMut(u64, u64),
    ) -> Result<Option<PathBuf>, String> {
        let stem = self.ask.path.file_stem().unwrap_or_default().to_string_lossy();
        let (path, file) = new_file(folder, &format!("{stem}.csv")).map_err(|e| e.to_string())?;
        let mut out = BufWriter::new(file);
        let mut text = String::new();
        delimited(&mut text, &self.titles, ',');
        let done = self.ask.each(0, self.total, cancel, |rows, at| {
            for row in rows {
                delimited(&mut text, row, ',');
            }
            out.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            text.clear();
            tell(at, self.total);
            Ok(())
        });
        // The titles alone, when there are no rows.
        let done = done.and_then(|()| {
            let end = out.write_all(text.as_bytes()).and_then(|()| out.flush());
            end.map_err(|e| e.to_string())
        });
        drop(out);
        if done.is_ok() && !cancel.is_cancelled() {
            return Ok(Some(path));
        }
        if let Err(e) = fs::remove_file(&path) {
            log::warn!("cannot remove {}: {e}", path.display());
        }
        if cancel.is_cancelled() {
            Ok(None)
        } else {
            done.map(|()| None)
        }
    }
}

/// Creates a file with this name, or one with a number, and never writes over another.
fn new_file(folder: &Path, name: &str) -> std::io::Result<(PathBuf, File)> {
    let mut tries = 0;
    loop {
        let path = ferret_core::ops::unique_path(folder, name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            // Made by another program just now.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < 10 => tries += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Adds a line with these values, in quotes those that need them.
fn delimited(out: &mut String, cells: &[Cell], separator: char) {
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            out.push(separator);
        }
        let text = cell.0.as_deref().unwrap_or("");
        if text.contains([separator, '"', '\n', '\r']) {
            out.push('"');
            out.push_str(&text.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(text);
        }
    }
    out.push('\n');
}

struct Asked {
    view: View,
    chunk: u64,
    /// The rows of it that were there already.
    had: u64,
    job: Job<Result<GridData, String>>,
}

/// From one cell to another, both in.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Selection {
    from: (u64, usize),
    to: (u64, usize),
}

impl Selection {
    fn rows(&self) -> (u64, u64) {
        (self.from.0.min(self.to.0), self.from.0.max(self.to.0))
    }

    fn columns(&self) -> (usize, usize) {
        (self.from.1.min(self.to.1), self.from.1.max(self.to.1))
    }

    fn has(&self, row: u64, column: usize) -> bool {
        let ((r0, r1), (c0, c1)) = (self.rows(), self.columns());
        (r0..=r1).contains(&row) && (c0..=c1).contains(&column)
    }

    fn cells(&self) -> u64 {
        let ((r0, r1), (c0, c1)) = (self.rows(), self.columns());
        (r1 - r0 + 1).saturating_mul((c1 - c0 + 1) as u64)
    }
}

#[derive(Default)]
pub struct GridState {
    /// The first row in sight, and how much of it is above. A number of 32 bits has not
    /// enough places for a table of millions of rows.
    top: f64,
    left: f32,
    widths: Vec<f32>,
    /// The columns have the width of what is in them.
    fitted: bool,
    /// How the rows there are were asked for.
    view: View,
    /// How they are wanted.
    wanted: View,
    total: Option<u64>,
    chunks: BTreeMap<u64, Vec<Vec<Cell>>>,
    /// The rows there are may be old: they stay until the new ones come.
    stale: bool,
    asked: Option<Asked>,
    error: Option<String>,
    typed: String,
    typed_at: Option<f64>,
    filter_column: Option<usize>,
    selection: Option<Selection>,
    copying: Option<Job<Result<String, String>>>,
    note: Option<String>,
}

impl GridState {
    /// The data may be different now.
    pub fn renew(&mut self) {
        self.asked = None;
        self.error = None;
        self.stale = true;
    }

    /// Nothing is being asked for.
    pub fn is_quiet(&self) -> bool {
        self.asked.is_none() && self.copying.is_none() && self.typed_at.is_none() && !self.stale
    }

    fn cell(&self, row: u64, column: usize) -> Option<&Cell> {
        self.row(row)?.get(column)
    }

    fn row(&self, row: u64) -> Option<&Vec<Cell>> {
        self.chunks.get(&(row / CHUNK))?.get((row % CHUNK) as usize)
    }

    fn poll(&mut self, ctx: &egui::Context, columns: &[GridColumn]) {
        if let Some(done) = self.copying.as_ref().and_then(|job| job.drain().pop()) {
            self.copying = None;
            match done {
                Ok(text) => self.copied(ctx, text),
                Err(e) => self.note = Some(e),
            }
        }
        let Some(done) = self.asked.as_ref().and_then(|a| a.job.drain().pop()) else {
            return;
        };
        let Some(asked) = self.asked.take() else { return };
        let data = match done {
            Ok(data) => data,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        if asked.view != self.view {
            self.view = asked.view;
            self.top = 0.0;
            self.selection = None;
            self.stale = true;
        }
        if self.stale {
            self.chunks.clear();
            self.stale = false;
        }
        self.total = Some(data.total);
        if self.selection.is_some_and(|s| s.rows().1 >= data.total) {
            self.selection = None;
        }
        if !self.fitted && !data.rows.is_empty() {
            self.fitted = true;
            for (i, width) in self.widths.iter_mut().enumerate() {
                *width = usual_width(columns.get(i), i, data.rows.iter().take(50));
            }
        }
        let mut rows = data.rows;
        if rows.is_empty() {
            // There are none, whatever the total says: they are not asked for again.
            let all = data.total.saturating_sub(asked.chunk * CHUNK).min(CHUNK);
            let missing = all.saturating_sub(asked.had);
            rows.resize(missing as usize, Vec::new());
        }
        self.chunks.entry(asked.chunk).or_default().append(&mut rows);
        while self.chunks.len() > MOST_CHUNKS {
            // The one furthest away from what is being looked at.
            let ends = [self.chunks.first_key_value(), self.chunks.last_key_value()];
            let far = ends.into_iter().flatten().map(|(k, _)| *k);
            let Some(far) = far.max_by_key(|k| k.abs_diff(asked.chunk)) else {
                return;
            };
            self.chunks.remove(&far);
        }
    }

    fn copied(&mut self, ctx: &egui::Context, text: String) {
        ctx.copy_text(text);
        self.note = Some(tr("Copied").to_owned());
    }

    /// Asks for what is missing: first what is in sight, then what comes next.
    fn ask(&mut self, grid: &Grid<'_>, source: &GridSource<'_>, first: u64, last: u64) {
        if self.asked.as_ref().is_some_and(|a| a.view != self.wanted) {
            self.asked = None;
        }
        if self.asked.is_some() || self.error.is_some() {
            return;
        }
        // A plugin can send fewer rows than those asked for: the rest are asked for after.
        let had = |c: u64| self.chunks.get(&c).map_or(0, |rows| rows.len() as u64);
        let chunk = if self.wanted != self.view {
            Some(0)
        } else if self.stale || self.total.is_none() {
            Some(first / CHUNK)
        } else {
            let total = self.total.unwrap_or(0);
            let mut near = first / CHUNK..=last / CHUNK + 1;
            near.find(|c| had(*c) < total.saturating_sub(c * CHUNK).min(CHUNK))
        };
        let Some(chunk) = chunk else { return };
        let anew = self.wanted != self.view || self.stale;
        let had = if anew { 0 } else { had(chunk) };
        let asker = self.asker(grid, source, self.wanted.clone());
        let job = worker::spawn("plugin-rows", source.waker.clone(), move |out, cancel| {
            out.send(asker.rows(chunk * CHUNK + had, (CHUNK - had) as u32, cancel));
        });
        self.asked = Some(Asked {
            view: self.wanted.clone(),
            chunk,
            had,
            job,
        });
    }

    fn asker(&self, grid: &Grid<'_>, source: &GridSource<'_>, view: View) -> Asker {
        Asker {
            plugin: source.plugin.clone(),
            path: source.path.to_path_buf(),
            options: source.options.clone(),
            grid: grid.id.to_owned(),
            view,
        }
    }

    /// The cells that are selected, as text that a spreadsheet can take.
    fn copy(&mut self, ctx: &egui::Context, grid: &Grid<'_>, source: &GridSource<'_>) {
        let Some(selection) = self.selection else { return };
        if selection.cells() > MOST_COPIED {
            self.note = Some(tr("Too many cells to copy: export them instead.").to_owned());
            return;
        }
        if selection.from == selection.to
            && let Some(cell) = self.cell(selection.from.0, selection.from.1)
        {
            let text = cell.0.clone().unwrap_or_default();
            self.copied(ctx, text);
            return;
        }
        let ((r0, r1), (c0, c1)) = (selection.rows(), selection.columns());
        let part = move |row: &[Cell], out: &mut String| {
            let end = row.len().min(c1 + 1);
            delimited(out, row.get(c0..end).unwrap_or_default(), '\t');
        };
        let mut text = String::new();
        let here = (r0..=r1).all(|r| self.row(r).map(|row| part(row, &mut text)).is_some());
        if here {
            self.copied(ctx, text);
            return;
        }
        let asker = self.asker(grid, source, self.view.clone());
        self.copying = Some(worker::spawn(
            "plugin-copy",
            source.waker.clone(),
            move |out, cancel| {
                let mut text = String::new();
                let done = asker.each(r0, r1 + 1, cancel, |rows, _| {
                    rows.iter().for_each(|row| part(row, &mut text));
                    Ok(())
                });
                out.send(done.map(|()| text));
            },
        ));
    }

    /// Moves the cursor, and what is in sight with it.
    fn go(&mut self, row: u64, column: usize, extend: bool, fits: f64) {
        let to = (row, column);
        let from = self.selection.filter(|_| extend).map_or(to, |s| s.from);
        self.selection = Some(Selection { from, to });
        let row = row as f64;
        if row < self.top {
            self.top = row;
        } else if row + 1.0 > self.top + fits {
            self.top = row + 1.0 - fits;
        }
    }
}

/// The width for the title of a column and its first values.
fn usual_width<'a>(column: Option<&GridColumn>, index: usize, rows: impl Iterator<Item = &'a Vec<Cell>>) -> f32 {
    let title = column.map_or(0, |c| c.title.chars().count() + 3);
    let values = rows.filter_map(|r| r.get(index)?.0.as_ref());
    let longest = values.map(|v| v.chars().take(60).count()).max().unwrap_or(0);
    (title.max(longest) as f32 * 7.5 + 16.0).clamp(60.0, 340.0)
}

/// 1234567 as 1 234 567, which is read the same in every language.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(digit);
    }
    out
}

/// A bar to move along something. Gives the new place, from 0 to 1.
fn scroll_bar(ui: &Ui, id: Id, bar: Rect, across: bool, part: f64, at: f64, t: &Theme) -> Option<f64> {
    if part >= 1.0 {
        return None;
    }
    let length = if across { bar.width() } else { bar.height() };
    let handle = (length * part as f32).clamp(24.0f32.min(length), length);
    let free = (length - handle).max(1.0);
    let begin = free * at.clamp(0.0, 1.0) as f32;
    let shown = if across {
        Rect::from_min_size(bar.min + vec2(begin, 2.0), vec2(handle, bar.height() - 4.0))
    } else {
        Rect::from_min_size(bar.min + vec2(2.0, begin), vec2(bar.width() - 4.0, handle))
    };
    // The table itself has the keyboard, and its arrows move it.
    let response = ui.interact(bar, id, Sense::CLICK | Sense::DRAG);
    let color = if response.dragged() || response.hovered() {
        t.text_muted
    } else {
        t.text_muted.gamma_multiply(0.5)
    };
    ui.painter().rect_filled(shown, 3.0, color);
    let pointer = response.interact_pointer_pos()?;
    let place = |p: Pos2| if across { p.x - bar.left() } else { p.y - bar.top() };
    if response.drag_started() || response.clicked() {
        // Taken by where it is touched; elsewhere, by its middle.
        let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
        let hold = if shown.contains(press) {
            place(press) - begin
        } else {
            handle / 2.0
        };
        ui.data_mut(|d| d.insert_temp(id, hold));
    }
    if !response.dragged() && !response.clicked() {
        return None;
    }
    let hold = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(handle / 2.0);
    Some((f64::from(place(pointer) - hold) / f64::from(free)).clamp(0.0, 1.0))
}

/// Draws the table. Returns what is to be exported when it is asked for.
pub fn show(
    ui: &mut Ui,
    icons: &mut Icons,
    grid: &Grid<'_>,
    state: &mut GridState,
    source: &GridSource<'_>,
    t: &Theme,
) -> Option<Export> {
    if grid.columns.is_empty() {
        return None;
    }
    if state.widths.len() != grid.columns.len() {
        let width = |(i, c)| usual_width(Some(c), i, std::iter::empty());
        state.widths = grid.columns.iter().enumerate().map(width).collect();
        state.fitted = false;
        state.selection = None;
        state.filter_column = None;
    }
    state.poll(ui.ctx(), grid.columns);
    let id = ui.scope_id().with(("ferret-datagrid", grid.id));
    // Inside an area that scrolls sideways there is no end of the room.
    let width = ui.available_width().min(ui.clip_rect().width() - 8.0).max(200.0);
    if grid.filter {
        filter_bar(ui, id, grid, state, width);
    }
    let row_height = (fonts::size(ui.ctx(), 12.5) + 10.0).round();
    let total = state.total.unwrap_or(grid.rows);
    let above = ui.cursor().top() - ui.min_rect().top();
    let room = (ui.clip_rect().height() - above - 44.0).max(220.0);
    let needs = (total.min(1000) as f32 + 1.0) * row_height + BAR + 2.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, needs.max(120.0).min(room)), Sense::hover());
    table(ui, icons, id, rect, row_height, total, grid, state, source, t);
    footer(ui, total, grid, state, source, t)
}

fn filter_bar(ui: &mut Ui, id: Id, grid: &Grid<'_>, state: &mut GridState, width: f32) {
    let now = ui.input(|i| i.time);
    ui.horizontal(|ui| {
        let hint = tr("Filter rows");
        let field = fonts::field(&mut state.typed)
            .hint_text(hint)
            .desired_width((width - 190.0).clamp(90.0, 260.0));
        let field = ui.add(field);
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, hint));
        if field.changed() {
            state.typed_at = Some(now);
        }
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let before = state.filter_column;
        let all = tr("All columns");
        let name = |c: Option<usize>| c.and_then(|c| grid.columns.get(c)).map_or(all, |c| c.title.as_str());
        let choice = egui::ComboBox::from_id_salt(id.with("column"))
            .width(130.0)
            .selected_text(name(before))
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.filter_column, None, all);
                for (i, column) in grid.columns.iter().enumerate() {
                    ui.selectable_value(&mut state.filter_column, Some(i), &column.title);
                }
            });
        ui.ctx()
            .accesskit_node_builder(choice.response.id, |node| node.set_label(tr("Column to filter")));
        let waited = state.typed_at.is_some_and(|at| now - at >= PAUSE);
        if entered || waited || before != state.filter_column {
            state.typed_at = None;
            state.wanted.filter = (!state.typed.is_empty()).then(|| GridFilter {
                text: state.typed.clone(),
                column: state.filter_column,
            });
            state.error = None;
        } else if state.typed_at.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    });
    ui.add_space(4.0);
}

#[allow(clippy::too_many_arguments)]
fn table(
    ui: &mut Ui,
    icons: &mut Icons,
    id: Id,
    rect: Rect,
    row_height: f32,
    total: u64,
    grid: &Grid<'_>,
    state: &mut GridState,
    source: &GridSource<'_>,
    t: &Theme,
) {
    let font = fonts::proportional(ui.ctx(), 12.5);
    let gutter = grouped(total).chars().count() as f32 * 6.5 + 16.0;
    let body = Rect::from_min_max(
        pos2(rect.left() + gutter, rect.top() + row_height),
        rect.max - Vec2::splat(BAR),
    );
    let fits = f64::from(body.height() / row_height);
    let most_top = (total as f64 - fits).max(0.0);
    let all_columns: f32 = state.widths.iter().sum();
    let most_left = (all_columns - body.width()).max(0.0);

    // The wheel moves this, and what is around it only when this is at its end.
    if ui.rect_contains_pointer(rect) {
        let wheel = ui.input(|i| i.smooth_scroll_delta);
        let top = (state.top - f64::from(wheel.y / row_height)).clamp(0.0, most_top);
        let left = (state.left - wheel.x).clamp(0.0, most_left);
        ui.input_mut(|i| {
            if top != state.top {
                i.smooth_scroll_delta.y = 0.0;
            }
            if left != state.left {
                i.smooth_scroll_delta.x = 0.0;
            }
        });
        (state.top, state.left) = (top, left);
    }
    state.top = state.top.clamp(0.0, most_top);
    state.left = state.left.clamp(0.0, most_left);

    let cells = Rect::from_min_max(pos2(rect.left(), body.top()), body.max);
    let response = ui.interact(cells, id, Sense::click_and_drag());
    let last_column = grid.columns.len() - 1;
    let place_of = |state: &GridState, pos: Pos2| -> Option<(u64, Option<usize>)> {
        let row = state.top + f64::from((pos.y - body.top()) / row_height);
        let row = (row.max(0.0) as u64).min(total.checked_sub(1)?);
        if pos.x < body.left() {
            return Some((row, None));
        }
        let mut x = body.left() - state.left;
        let column = state.widths.iter().position(|w| {
            x += w;
            pos.x < x
        });
        Some((row, Some(column.unwrap_or(last_column))))
    };
    let shift = ui.input(|i| i.modifiers.shift);
    let pressed = response.drag_started() || response.clicked();
    if let Some(pointer) = response.interact_pointer_pos()
        && (pressed || response.dragged())
    {
        // Where it was pressed: a fast movement could be somewhere else already.
        let begin = ui
            .input(|i| i.pointer.press_origin())
            .filter(|_| response.drag_started());
        if pressed && let Some((row, column)) = place_of(state, begin.unwrap_or(pointer)) {
            response.request_focus();
            state.note = None;
            let to = (row, column.unwrap_or(last_column));
            let from = state.selection.filter(|_| shift).map(|s| s.from);
            let from = from.unwrap_or((row, column.unwrap_or(0)));
            state.selection = Some(Selection { from, to });
        }
        if response.dragged() {
            // Past an edge, the table moves.
            let out = (pointer.y - body.bottom()).max(0.0) + (pointer.y - body.top()).min(0.0);
            if out != 0.0 {
                state.top = (state.top + f64::from(out / row_height) * 0.3).clamp(0.0, most_top);
                ui.ctx().request_repaint();
            }
            if let Some((row, column)) = place_of(state, pointer)
                && let Some(s) = &mut state.selection
            {
                s.to = (row, column.unwrap_or(last_column));
            }
        }
    }
    if response.has_focus() && total > 0 {
        // Reached with the keys, they start from a cell that is seen.
        if state.selection.is_none() {
            let first = (state.top as u64, 0);
            state.selection = Some(Selection { from: first, to: first });
        }
        let arrows = EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
        keys(ui, grid, state, source, total, fits, body);
        state.top = state.top.clamp(0.0, most_top);
        state.left = state.left.clamp(0.0, most_left);
    }

    let first = state.top as u64;
    let last = ((state.top + fits).ceil() as u64).min(total).max(1) - 1;
    state.ask(grid, source, first, last);

    // From here on, only drawing, except for the titles and the bars.
    let old = state.wanted != state.view || state.stale;
    let ink = if old { t.text_muted } else { t.text };
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 4.0, t.surface);
    let mut seen: Vec<(usize, f32)> = Vec::new();
    let mut x = body.left() - state.left;
    for (i, width) in state.widths.iter().enumerate() {
        if x < body.right() && x + width > body.left() {
            seen.push((i, x));
        }
        x += width;
    }
    let hovered = response.hover_pos().and_then(|p| place_of(state, p));
    let mut tip = None;
    let in_body = painter.with_clip_rect(body.intersect(ui.clip_rect()));
    if total > 0 {
        for row in first..=last {
            let y = body.top() + ((row as f64 - state.top) * f64::from(row_height)) as f32;
            let line = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width() - BAR, row_height));
            let in_rows = painter.with_clip_rect(cells.intersect(ui.clip_rect()));
            if row % 2 == 1 {
                in_rows.rect_filled(line, 0.0, t.text.gamma_multiply(0.03));
            }
            in_rows.text(
                pos2(body.left() - 8.0, line.center().y),
                Align2::RIGHT_CENTER,
                grouped(row + 1),
                fonts::proportional(ui.ctx(), 11.0),
                t.text_muted,
            );
            for (column, x) in &seen {
                let (column, width) = (*column, state.widths[*column]);
                let area = Rect::from_min_size(pos2(*x, y), vec2(width, row_height));
                if state.selection.is_some_and(|s| s.has(row, column)) {
                    in_body.rect_filled(area, 0.0, t.accent.gamma_multiply(0.22));
                }
                let (text, color) = match state.cell(row, column) {
                    Some(Cell(Some(text))) => (text.as_str(), ink),
                    Some(Cell(None)) => ("null", t.text_muted.gamma_multiply(0.7)),
                    // On its way, or the plugin sent a short row.
                    None if state.row(row).is_none() => ("…", t.text_muted),
                    None => continue,
                };
                let line: String = text.chars().take(SHOWN_LETTERS).map(one_line).collect();
                let galley = fonts::one_line(ui, &line, font.clone(), color, width - 12.0);
                if hovered == Some((row, Some(column))) && (galley.elided || text.contains('\n')) {
                    tip = Some(text.chars().take(2000).collect::<String>());
                }
                let right = grid.columns[column].number;
                let x = if right {
                    area.right() - 6.0 - galley.size().x
                } else {
                    area.left() + 6.0
                };
                in_body.galley(pos2(x, area.center().y - galley.size().y / 2.0), galley, color);
            }
        }
        if let Some(s) = state.selection
            && let Some((_, x)) = seen.iter().find(|(c, _)| *c == s.to.1)
            && (first..=last).contains(&s.to.0)
        {
            let y = body.top() + ((s.to.0 as f64 - state.top) * f64::from(row_height)) as f32;
            let area = Rect::from_min_size(pos2(*x, y), vec2(state.widths[s.to.1], row_height));
            let stroke = Stroke::new(if response.has_focus() { 1.5 } else { 1.0 }, t.accent);
            in_body.rect_stroke(area, 0.0, stroke, egui::StrokeKind::Inside);
        }
    } else if state.asked.is_none() && state.error.is_none() {
        painter.text(
            cells.center(),
            Align2::CENTER_CENTER,
            tr("No rows"),
            font.clone(),
            t.text_muted,
        );
    }
    response.widget_info(|| {
        let mut text = trf!("Table of {n} rows", n = grouped(total));
        if let Some(s) = state.selection {
            let value = state.cell(s.to.0, s.to.1).and_then(|c| c.0.as_deref()).unwrap_or("");
            let value: String = value.chars().take(SHOWN_LETTERS).collect();
            let (row, column) = (grouped(s.to.0 + 1), &grid.columns[s.to.1].title);
            text = format!(
                "{text}. {}",
                trf!(
                    "Row {row}, {column}: {value}",
                    row = row,
                    column = column,
                    value = value
                )
            );
        }
        egui::WidgetInfo::labeled(egui::Role::Label, true, text)
    });
    if response.has_focus() {
        // The cell is told when it changes, and not only when the table is reached.
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_live(egui::accesskit::Live::Polite));
    }
    if let Some(tip) = tip {
        response.on_hover_text_at_pointer(tip);
    }

    titles(ui, icons, id, rect, body, &seen, grid, state, t);

    let bar = Rect::from_min_max(pos2(body.right(), body.top()), pos2(rect.right(), body.bottom()));
    let at = if most_top > 0.0 { state.top / most_top } else { 0.0 };
    if let Some(to) = scroll_bar(ui, id.with("down"), bar, false, fits / (total as f64).max(1.0), at, t) {
        state.top = to * most_top;
        ui.ctx().request_repaint();
    }
    let bar = Rect::from_min_max(pos2(body.left(), body.bottom()), pos2(body.right(), rect.bottom()));
    let at = if most_left > 0.0 { state.left / most_left } else { 0.0 };
    let part = f64::from(body.width() / all_columns.max(1.0));
    if let Some(to) = scroll_bar(ui, id.with("across"), bar, true, part, at.into(), t) {
        state.left = to as f32 * most_left;
        ui.ctx().request_repaint();
    }
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
}

/// Letters that would begin another line.
fn one_line(c: char) -> char {
    if c.is_control() { ' ' } else { c }
}

/// The titles of the columns: a click sorts, and their edge changes the width.
#[allow(clippy::too_many_arguments)]
fn titles(
    ui: &mut Ui,
    icons: &mut Icons,
    id: Id,
    rect: Rect,
    body: Rect,
    seen: &[(usize, f32)],
    grid: &Grid<'_>,
    state: &mut GridState,
    t: &Theme,
) {
    let line = Rect::from_min_max(rect.min, pos2(rect.right(), body.top()));
    let clip = Rect::from_x_y_ranges(body.x_range(), line.y_range());
    let painter = ui.painter().with_clip_rect(line.intersect(ui.clip_rect()));
    painter.rect_filled(line, 4.0, t.surface_raised);
    painter.hline(line.x_range(), line.bottom(), Stroke::new(1.0, t.border));
    let painter = painter.with_clip_rect(clip.intersect(ui.clip_rect()));
    let font = fonts::proportional(ui.ctx(), 12.0);
    for (column, x) in seen {
        let (column, title) = (*column, &grid.columns[*column].title);
        let area = Rect::from_min_size(pos2(*x, line.top()), vec2(state.widths[column], line.height()));
        let sense = if grid.sort { Sense::click() } else { Sense::hover() };
        let response = ui.interact(area.intersect(clip), id.with(("title", column)), sense);
        let sorted = state.wanted.sort.filter(|s| s.column == column);
        if grid.sort {
            response.widget_info(|| {
                let label = trf!("Sort by {column}", column = title);
                egui::WidgetInfo::selected(egui::Role::Button, true, sorted.is_some(), label)
            });
            if response.hovered() || response.has_focus() {
                painter.rect_filled(area, 0.0, t.text.gamma_multiply(0.07));
            }
            if response.clicked() {
                // Up, down, and as it was.
                let next = |descending| Some(GridSort { column, descending });
                state.wanted.sort = match sorted {
                    None => next(false),
                    Some(s) if !s.descending => next(true),
                    Some(_) => None,
                };
                state.error = None;
            }
        }
        let mut room = area.width() - 12.0;
        if let Some(sort) = sorted {
            room -= 14.0;
            let icon = if sort.descending { "arrow-down" } else { "arrow-up" };
            let at = pos2(area.right() - 13.0, area.center().y);
            if clip.contains(at) {
                icons.paint(ui, icon, at, 12.0, t.accent);
            }
        }
        let text: String = title.chars().take(SHOWN_LETTERS).map(one_line).collect();
        let galley = fonts::one_line(ui, &text, font.clone(), t.text, room);
        let cut = galley.elided;
        painter.galley(
            pos2(area.left() + 6.0, area.center().y - galley.size().y / 2.0),
            galley,
            t.text,
        );
        painter.vline(area.right(), line.y_range(), Stroke::new(1.0, t.border));
        if cut {
            response.on_hover_text(title);
        }
    }
    // Over the titles, which would take the pointer.
    for (column, x) in seen {
        let edge = pos2(x + state.widths[*column], line.center().y);
        let area = Rect::from_center_size(edge, vec2(7.0, line.height())).intersect(clip);
        if !area.is_positive() {
            continue;
        }
        let response = ui.interact(area, id.with(("edge", *column)), crate::states::BEHIND);
        let response = response.on_hover_cursor(CursorIcon::ResizeColumn);
        if let Some(pointer) = response.interact_pointer_pos().filter(|_| response.dragged()) {
            state.widths[*column] = (pointer.x - x).clamp(MIN_COLUMN, 2000.0);
        }
        if response.double_clicked() {
            let rows = state.chunks.values().flatten();
            state.widths[*column] = usual_width(grid.columns.get(*column), *column, rows);
        }
    }
}

fn keys(ui: &Ui, grid: &Grid<'_>, state: &mut GridState, source: &GridSource<'_>, total: u64, fits: f64, body: Rect) {
    let events = ui.input(|i| i.events.clone());
    let last = (total - 1, grid.columns.len() - 1);
    let page = (fits as u64).max(1);
    for event in events {
        let (key, modifiers) = match event {
            Event::Copy => {
                state.copy(ui.ctx(), grid, source);
                continue;
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => (key, modifiers),
            _ => continue,
        };
        let far = modifiers.command;
        let (row, column) = state.selection.map_or((state.top as u64, 0), |s| s.to);
        let (row, column) = match key {
            Key::A if far => {
                state.selection = Some(Selection { from: (0, 0), to: last });
                continue;
            }
            Key::ArrowUp if far => (0, column),
            Key::ArrowDown if far => (last.0, column),
            Key::ArrowUp => (row.saturating_sub(1), column),
            Key::ArrowDown => (row + 1, column),
            Key::ArrowLeft if !far => (row, column.saturating_sub(1)),
            Key::ArrowRight if !far => (row, column + 1),
            Key::PageUp => (row.saturating_sub(page), column),
            Key::PageDown => (row + page, column),
            Key::Home if far => (0, 0),
            Key::End if far => last,
            Key::Home | Key::ArrowLeft => (row, 0),
            Key::End | Key::ArrowRight => (row, last.1),
            _ => continue,
        };
        state.note = None;
        let column = column.min(last.1);
        state.go(row.min(last.0), column, modifiers.shift, fits);
        let begin: f32 = state.widths[..column].iter().sum();
        let end = begin + state.widths[column];
        if begin < state.left {
            state.left = begin;
        } else if end > state.left + body.width() {
            state.left = (end - body.width()).min(begin);
        }
    }
}

fn footer(
    ui: &mut Ui,
    total: u64,
    grid: &Grid<'_>,
    state: &mut GridState,
    source: &GridSource<'_>,
    t: &Theme,
) -> Option<Export> {
    let mut export = None;
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        let small = fonts::size(ui.ctx(), 11.5);
        let muted = |text: String| RichText::new(text).size(small).color(t.text_muted);
        let export_all = Button::new(tr("Export as CSV"))
            .variant(ButtonVariant::Secondary)
            .size(Size::Sm);
        let ready = state.wanted == state.view && state.total.is_some() && !state.stale;
        if export_all.enabled(ready).show(ui).clicked() {
            export = Some(Export {
                ask: state.asker(grid, source, state.view.clone()),
                titles: grid.columns.iter().map(|c| Cell(Some(c.title.clone()))).collect(),
                total,
            });
        }
        if let Some(e) = state.error.clone() {
            ui.label(RichText::new(e).size(small).color(t.danger));
            let again = Button::new(tr("Try again"))
                .variant(ButtonVariant::Secondary)
                .size(Size::Sm);
            if again.show(ui).clicked() {
                state.error = None;
            }
            return;
        }
        ui.label(muted(trf!("{n} rows", n = grouped(total))));
        if let Some(cells) = state.selection.map(|s| s.cells()).filter(|n| *n > 1) {
            ui.label(muted(trf!("{n} cells selected", n = grouped(cells))));
        }
        if let Some(note) = &state.note {
            ui.label(muted(note.clone()));
        }
        // Not for the rows that come while scrolling: it would blink.
        if state.copying.is_some() || state.wanted != state.view || state.total.is_none() {
            ui.add(egui::Spinner::new().size(12.0));
        }
    });
    export
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_that_need_quotes() {
        let cells = |v: &[Option<&str>]| v.iter().map(|c| Cell(c.map(str::to_owned))).collect::<Vec<_>>();
        let mut out = String::new();
        delimited(
            &mut out,
            &cells(&[Some("a"), None, Some("b,c"), Some("say \"hi\"\r")]),
            ',',
        );
        delimited(&mut out, &cells(&[Some("a\tb"), Some("c,d")]), '\t');
        assert_eq!(out, "a,,\"b,c\",\"say \"\"hi\"\"\r\"\n\"a\tb\"\tc,d\n");
    }

    #[test]
    fn long_numbers() {
        let text = |n| grouped(n).replace('\u{a0}', " ");
        assert_eq!(
            [text(7), text(123), text(1234), text(1_234_567)],
            ["7", "123", "1 234", "1 234 567"]
        );
    }

    #[test]
    fn a_selection_in_any_direction() {
        let s = Selection {
            from: (5, 3),
            to: (2, 4),
        };
        assert_eq!((s.rows(), s.columns(), s.cells()), ((2, 5), (3, 4), 8));
        assert!(s.has(3, 3) && !s.has(1, 3) && !s.has(3, 5));
    }
}
