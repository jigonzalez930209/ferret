//! JSON-RPC 2.0 response payloads, rich preview blocks and output sanitization.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Longest response line accepted.
pub const MAX_RESPONSE: usize = 8 * 1024 * 1024;
pub(crate) const MAX_MESSAGE_BYTES: usize = 4 * 1024;
pub(crate) const MAX_TEXT_BYTES: usize = 256 * 1024;
const MAX_BLOCK_BYTES: usize = 64 * 1024;
const MAX_GRAPH_ROWS: usize = 5000;
const MAX_LANES: u16 = 200;
const MAX_COLUMNS: usize = 6;
const MAX_GRID_COLUMNS: usize = 2000;
pub(crate) const MAX_MARKS: usize = 20_000;
const MAX_CHOICES: usize = 200;
const MAX_CHANGES: usize = 1000;
const MAX_FRAME_BYTES: u64 = 20 * 1024 * 1024;
/// Of a 3D model.
pub(crate) const MAX_SCENE_BYTES: u64 = 512 * 1024 * 1024;

pub(crate) fn sanitize_text(s: String, max_bytes: usize) -> String {
    let mut out = String::with_capacity(s.len().min(max_bytes));
    for c in s.chars() {
        // The form feed begins another page in the text of a document.
        if c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}') {
            continue;
        }
        if out.len() + c.len_utf8() > max_bytes {
            break;
        }
        out.push(c);
    }
    out
}

/// How far a plugin is with what it was asked.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Progress {
    /// From 0 to 1, when it is known.
    pub done: Option<f32>,
    pub text: String,
}

/// What comes out of a plugin: how far it is, any number of times, and then the answer.
pub(crate) enum Line {
    Progress(Progress),
    Answer(String),
}

pub(crate) fn progress_of(line: &str) -> Option<Progress> {
    #[derive(Deserialize)]
    struct Told {
        method: String,
        params: Progress,
    }
    let told: Told = serde_json::from_str(line)
        .ok()
        .filter(|t: &Told| t.method == "progress")?;
    Some(Progress {
        done: told.params.done.filter(|d| d.is_finite()).map(|d| d.clamp(0.0, 1.0)),
        text: sanitize_text(told.params.text, 512),
    })
}

#[derive(Deserialize)]
pub(crate) struct RpcReply {
    #[serde(default)]
    pub id: serde_json::Value,
    pub jsonrpc: Option<String>,
    pub result: Option<Response>,
    pub error: Option<RpcError>,
}

#[derive(Deserialize)]
pub(crate) struct RpcError {
    pub message: String,
}

/// One styled text run inside a rich preview block.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StyledSpan {
    pub text: String,
    /// Optional `#RRGGBB` color override.
    pub color: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub highlight: bool,
    pub url: Option<String>,
}

/// A structured content block returned by a rich preview plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PreviewBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph {
        spans: Vec<StyledSpan>,
    },
    Code {
        language: Option<String>,
        lines: Vec<Vec<StyledSpan>>,
    },
    Table {
        title: Option<String>,
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Slide {
        number: u32,
        title: Option<String>,
        lines: Vec<String>,
        notes: Option<String>,
    },
    Quote {
        text: String,
    },
    Item {
        ordered: bool,
        index: Option<u32>,
        checked: Option<bool>,
        spans: Vec<StyledSpan>,
        /// Nesting level of a list inside a list (0 = top).
        #[serde(default)]
        depth: u8,
    },
    Rule,
    /// One of the `frames` of the answer in its place among the blocks (API 4). It is not shown
    /// again with the other ones.
    Picture {
        /// Its place in `frames`, from 0.
        frame: u32,
        /// What it shows, for who cannot see it.
        #[serde(default)]
        text: String,
    },
    /// A history with branches: rows with lanes drawn on their left (API 3).
    Graph {
        /// Titles of the columns on the right of each row.
        #[serde(default)]
        headers: Vec<String>,
        rows: Vec<GraphRow>,
    },
    /// A table of any number of rows, which are asked for when they are looked at
    /// (`data/query`, API 4).
    Datagrid {
        /// Sent back in every question.
        id: String,
        columns: Vec<GridColumn>,
        /// How many there are in all.
        rows: u64,
        /// It can be sorted by a column.
        #[serde(default)]
        sort: bool,
        /// It can look for a text.
        #[serde(default)]
        filter: bool,
    },
    /// Things to choose from, each with its button (capability `choices`).
    Choices {
        items: Vec<Choice>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridColumn {
    pub title: String,
    /// Its values go to the right.
    pub number: bool,
}

/// Rows of a `datagrid` to ask for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct GridQuery {
    pub grid: String,
    /// The first one, from 0, once they are filtered and sorted.
    pub first: u64,
    pub count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<GridSort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<GridFilter>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct GridSort {
    /// From 0.
    pub column: usize,
    pub descending: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GridFilter {
    pub text: String,
    /// Only in this column.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
}

/// A value of a `datagrid`. None is no value at all, which is not an empty text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "serde_json::Value")]
pub struct Cell(pub Option<String>);

impl From<serde_json::Value> for Cell {
    fn from(value: serde_json::Value) -> Self {
        Self(match value {
            serde_json::Value::Null => None,
            serde_json::Value::String(text) => Some(text),
            other => Some(other.to_string()),
        })
    }
}

/// The answer to `data/query`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GridData {
    pub rows: Vec<Vec<Cell>>,
    /// How many rows there are with this filter.
    pub total: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// Sent back as `target`.
    pub id: String,
    pub title: String,
    pub detail: String,
    /// The action to run, whose icon and title are those of the button.
    pub action: String,
}

/// A new place or name for a file, which Ferret does when the user accepts it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// A row of a graph. The lines are drawn in two halves: from the top of the row to its
/// centre, and from there to the bottom.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphRow {
    /// Sent back as `target`; a row without one cannot be clicked.
    pub id: String,
    pub text: String,
    pub lane: u16,
    /// Position in the palette of the graph.
    pub color: u16,
    /// Lines as `[from lane, to lane, color]`.
    pub top: Vec<[u16; 3]>,
    pub bottom: Vec<[u16; 3]>,
    /// Draw a ring in place of a dot.
    pub hollow: bool,
    /// Not a real entry of the history (changes without a commit): no menu, in italics.
    pub pending: bool,
    pub badges: Vec<GraphBadge>,
    pub columns: Vec<String>,
    /// The heading it goes under, as a day; one is drawn where it changes.
    pub group: String,
    /// What says when, under a heading: it takes the place of the last column.
    pub time: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphBadge {
    pub id: String,
    pub text: String,
    pub kind: BadgeKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BadgeKind {
    /// The branch in use.
    Current,
    Branch,
    Remote,
    Tag,
    Stash,
    #[default]
    #[serde(other)]
    Other,
}

/// An image frame (static, animated, or paginated) rendered by a plugin.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageFrame {
    pub path: PathBuf,
    pub delay_ms: u32,
    pub width: u32,
    pub height: u32,
    pub label: Option<String>,
    /// Its place in the answer, which stays when others are refused.
    #[serde(skip)]
    pub(crate) place: usize,
}

/// What goes over the picture of a file: how large it really is, and the texts in it
/// (capability `overlay`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Overlay {
    pub scale: Option<Scale>,
    /// In the order they are read.
    pub boxes: Vec<TextBox>,
}

/// How wide the whole picture is, whatever its size in pixels.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Scale {
    pub width: f64,
    /// As `mm` or `µm`.
    pub unit: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct TextBox {
    /// Left, top, width and height, as parts of the picture: from 0 to 1.
    pub area: [f32; 4],
    pub text: String,
}

const MAX_BOXES: usize = 20_000;

pub(crate) fn sanitize_overlay(overlay: Overlay) -> Option<Overlay> {
    let scale = overlay
        .scale
        .filter(|s| s.width.is_finite() && s.width > 0.0)
        .map(|s| Scale {
            unit: s.unit.chars().filter(|c| !c.is_control()).take(12).collect(),
            ..s
        });
    let inside = |b: &TextBox| {
        let [x, y, w, h] = b.area;
        let good = b.area.iter().all(|n| (0.0..=1.0).contains(n));
        good && w > 0.0 && h > 0.0 && x + w <= 1.001 && y + h <= 1.001 && !b.text.trim().is_empty()
    };
    let boxes: Vec<TextBox> = overlay
        .boxes
        .into_iter()
        .filter(inside)
        .take(MAX_BOXES)
        .map(|b| TextBox {
            text: sanitize_text(b.text, 4096),
            ..b
        })
        .collect();
    (scale.is_some() || !boxes.is_empty()).then_some(Overlay { scale, boxes })
}

/// A heading or a bookmark of a document.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct OutlineItem {
    pub title: String,
    /// 1 for the main ones.
    pub level: u8,
    /// From 1.
    pub page: u32,
}

const MAX_OUTLINE: usize = 5000;

pub(crate) fn sanitize_outline(items: Vec<OutlineItem>, pages: Option<u32>) -> Vec<OutlineItem> {
    let last = pages.unwrap_or(0);
    let one_line = |title: String| {
        let words: Vec<&str> = title.split_whitespace().collect();
        sanitize_text(words.join(" "), 300)
    };
    let items = items.into_iter().filter(|i| (1..=last).contains(&i.page));
    let items = items.map(|i| OutlineItem {
        title: one_line(i.title),
        level: i.level.max(1),
        page: i.page,
    });
    items.filter(|i| !i.title.is_empty()).take(MAX_OUTLINE).collect()
}

/// The form of a document, whose fields are over its pages (capability `fill`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Fill {
    /// The id of the action that saves a copy with what is written. It gets in `form` the
    /// fields that have changed, by their id and always as a text.
    pub action: String,
    pub fields: Vec<FillField>,
}

/// A field in one of the places where it is seen: several can have the same id.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct FillField {
    pub id: String,
    /// From 1.
    pub page: u32,
    /// Left, top, width and height, as parts of the page: from 0 to 1.
    pub area: [f32; 4],
    #[serde(rename = "type")]
    pub kind: FillKind,
    pub label: String,
    /// What it has. Of a `select`, the id of the option; of a `checkbox` or a `radio`, the
    /// `option` of the one that is on.
    pub value: String,
    /// The value of the field when this checkbox or radio is on.
    pub option: String,
    pub options: Vec<FillOption>,
    pub multiline: bool,
    pub required: bool,
    /// The most letters, or 0.
    pub longest: u32,
    /// How high its letters are, as a part of the page, or 0 for as they fit.
    pub size: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FillKind {
    #[default]
    Text,
    Checkbox,
    Radio,
    Select,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct FillOption {
    pub id: String,
    pub label: String,
}

const MAX_FILL_FIELDS: usize = 5000;
/// Of all the fields together.
const MAX_FILL_OPTIONS: usize = 50_000;

pub(crate) fn sanitize_fill(mut fill: Fill) -> Option<Fill> {
    let short = |s: &mut String| *s = sanitize_text(std::mem::take(s), 400);
    let mut options = MAX_FILL_OPTIONS;
    fill.fields.retain(|f| {
        let [x, y, w, h] = f.area;
        let inside = f.area.iter().all(|n| (0.0..=1.0).contains(n)) && x + w <= 1.001 && y + h <= 1.001;
        inside && w > 0.0 && h > 0.0 && f.page > 0 && !f.id.is_empty() && f.id.len() <= 200
    });
    fill.fields.truncate(MAX_FILL_FIELDS);
    for field in &mut fill.fields {
        short(&mut field.label);
        field.value = sanitize_text(std::mem::take(&mut field.value), 64 << 10);
        field.options.truncate(options.min(MAX_OPTIONS));
        options -= field.options.len();
        field.options.iter_mut().for_each(|o| short(&mut o.label));
        if !(0.0..=1.0).contains(&field.size) {
            field.size = 0.0;
        }
    }
    (!fill.fields.is_empty()).then_some(fill)
}

/// A page of a document, or a piece of it, to draw (`preview/page`, API 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Part {
    /// From 1.
    pub page: u32,
    /// How wide the whole page would be, in pixels.
    pub width: u32,
    /// Only this piece of a page of that size: left, top, width and height.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<[u32; 4]>,
}

/// What a control of the header of a preview has, by the id of the control.
pub type Options = BTreeMap<String, OptionValue>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OptionValue {
    Flag(bool),
    Text(String),
    Many(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlKind {
    /// One of a list.
    Choice,
    /// On or off.
    Toggle,
    /// Any number of a few.
    Chips,
    /// A short text.
    Text,
}

/// Something the user can choose in the header of a preview (API 4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    /// Its name in `options`.
    pub id: String,
    #[serde(rename = "type")]
    pub kind: ControlKind,
    pub label: String,
    /// The label in other languages, by code: `{ es = "…" }`.
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub options: Vec<ControlOption>,
    /// What it has until the user changes it. Without one: the first option, off, none or
    /// an empty text.
    #[serde(default)]
    pub value: Option<OptionValue>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlOption {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
}

/// Longest text in a control, in characters.
pub const MAX_OPTION_TEXT: usize = 200;
const MAX_OPTIONS: usize = 2000;

impl ControlOption {
    pub fn label_in(&self, language: &str) -> &str {
        self.labels.get(language).unwrap_or(&self.label)
    }
}

impl Control {
    pub fn label_in(&self, language: &str) -> &str {
        self.labels.get(language).unwrap_or(&self.label)
    }

    /// The value as this control can have it, when it is one of its own.
    fn fitting(&self, value: &OptionValue) -> Option<OptionValue> {
        let known = |id: &String| self.options.iter().any(|o| o.id == *id);
        match (self.kind, value) {
            (ControlKind::Toggle, OptionValue::Flag(_)) => Some(value.clone()),
            (ControlKind::Choice, OptionValue::Text(id)) => known(id).then(|| value.clone()),
            (ControlKind::Chips, OptionValue::Many(ids)) => {
                Some(OptionValue::Many(ids.iter().filter(|id| known(id)).cloned().collect()))
            }
            (ControlKind::Text, OptionValue::Text(text)) => {
                let text = text.chars().filter(|c| !c.is_control()).take(MAX_OPTION_TEXT);
                Some(OptionValue::Text(text.collect()))
            }
            _ => None,
        }
    }

    /// What it has: what was chosen, or what it begins with.
    pub fn value_in(&self, chosen: &Options) -> OptionValue {
        let given = [chosen.get(&self.id), self.value.as_ref()];
        let fitting = given.into_iter().flatten().find_map(|v| self.fitting(v));
        fitting.unwrap_or_else(|| match self.kind {
            ControlKind::Toggle => OptionValue::Flag(false),
            ControlKind::Chips => OptionValue::Many(Vec::new()),
            ControlKind::Text => OptionValue::Text(String::new()),
            ControlKind::Choice => OptionValue::Text(self.options.first().map(|o| o.id.clone()).unwrap_or_default()),
        })
    }
}

/// The controls of an answer that can be shown.
pub(crate) fn sanitize_controls(controls: Vec<Control>) -> Vec<Control> {
    let mut seen = BTreeSet::new();
    let short = |s: &mut String| *s = sanitize_text(std::mem::take(s), 200);
    controls
        .into_iter()
        .filter(|c| crate::manifest::is_valid_id(&c.id) && seen.insert(c.id.clone()))
        .filter(|c| !c.options.is_empty() || matches!(c.kind, ControlKind::Toggle | ControlKind::Text))
        .take(crate::manifest::MAX_CONTROLS)
        .map(|mut control| {
            short(&mut control.label);
            control.labels.values_mut().for_each(short);
            control.options.truncate(MAX_OPTIONS);
            for option in &mut control.options {
                short(&mut option.label);
                option.labels.values_mut().for_each(short);
            }
            control
        })
        .collect()
}

/// What a plugin returns.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Response {
    /// Short message for a toast.
    pub message: Option<String>,
    /// Monospace text for the previewer or a result window.
    pub text: Option<String>,
    /// The folder changed: reload it.
    pub refresh: bool,
    /// Rich structured document blocks for the previewer.
    pub blocks: Vec<PreviewBlock>,
    /// Rendered image frames (static, animated, or multi-page).
    pub frames: Vec<ImageFrame>,
    /// A 3D model to look at from every side, as the `scene` of `ferret-core` reads it (capability
    /// `scene`).
    pub scene: Option<PathBuf>,
    /// What goes over the picture of the file (capability `overlay`). In the answer of an
    /// action, Ferret opens the picture with it.
    pub overlay: Option<Overlay>,
    /// Total pages when the plugin returns a paginated preview.
    pub total_pages: Option<u32>,
    /// Width and height of each page, in any unit, for a previewer with `lazy_pages`. The
    /// ones missing are as the first (API 4).
    pub page_sizes: Vec<[u32; 2]>,
    /// The id of the action that saves the pages in another order, for a previewer with
    /// `lazy_pages` (capability `arrange`). Its `input` is the order: `3,1-2@90`.
    pub arrange: Option<String>,
    /// The fields to fill in over the pages, for a previewer with `lazy_pages` (capability
    /// `fill`).
    pub fill: Option<Fill>,
    /// The headings of the document, to go to their pages, for a previewer with `lazy_pages`
    /// (capability `outline`).
    pub outline: Vec<OutlineItem>,
    /// Controls for the header of the preview, in place of those in the manifest (API 4).
    pub controls: Vec<Control>,
    /// Rows of a `datagrid` (`data/query`, API 4).
    pub data: Option<GridData>,
    /// Marks by file name (`folder/marks`).
    pub marks: BTreeMap<String, Mark>,
    /// Ids of the actions to offer as buttons above the result (API 3).
    pub actions: Vec<String>,
    /// Files to rename or move, once the user agrees (capability `changes`).
    pub changes: Vec<Change>,
    /// What the columns have, by file and column (`files/columns`, API 5).
    pub columns: BTreeMap<String, BTreeMap<String, crate::api5::Value>>,
    /// What a folder of a place has (`place/list`, API 5).
    pub items: Vec<crate::api5::PlaceItem>,
}

/// A short text next to the name of a file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub text: String,
    pub kind: MarkKind,
    /// Shown with the pointer over it.
    pub tip: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkKind {
    Success,
    Warning,
    Danger,
    #[default]
    #[serde(other)]
    Muted,
}

fn sanitize_url(url: String) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.len() <= 2048
        && (trimmed.starts_with("https://") || trimmed.starts_with("http://") || trimmed.starts_with("mailto:"))
    {
        Some(sanitize_text(trimmed.to_owned(), 2048))
    } else {
        None
    }
}

fn sanitize_spans(spans: &mut [StyledSpan]) {
    for span in spans {
        span.text = sanitize_text(std::mem::take(&mut span.text), MAX_BLOCK_BYTES);
        span.color = span.color.take().map(|c| sanitize_text(c, 32));
        span.url = span.url.take().and_then(sanitize_url);
    }
}

fn sanitize_row(row: &mut GraphRow) {
    let short = |s: &mut String| *s = sanitize_text(std::mem::take(s), 1024);
    short(&mut row.text);
    row.columns.truncate(MAX_COLUMNS);
    row.columns.iter_mut().for_each(short);
    row.badges.truncate(MAX_COLUMNS * 4);
    for badge in &mut row.badges {
        short(&mut badge.text);
    }
    row.lane = row.lane.min(MAX_LANES);
    for half in [&mut row.top, &mut row.bottom] {
        half.retain(|[from, to, _]| *from <= MAX_LANES && *to <= MAX_LANES);
        half.truncate(usize::from(MAX_LANES) * 2);
    }
}

pub(crate) fn sanitize_blocks(blocks: &mut [PreviewBlock]) {
    for block in blocks {
        match block {
            PreviewBlock::Heading { text, .. } | PreviewBlock::Quote { text } | PreviewBlock::Picture { text, .. } => {
                *text = sanitize_text(std::mem::take(text), MAX_BLOCK_BYTES);
            }
            PreviewBlock::Paragraph { spans } | PreviewBlock::Item { spans, .. } => {
                sanitize_spans(spans);
            }
            PreviewBlock::Code { language, lines } => {
                *language = language.take().map(|l| sanitize_text(l, 64));
                for line in lines {
                    sanitize_spans(line);
                }
            }
            PreviewBlock::Table { title, headers, rows } => {
                *title = title.take().map(|t| sanitize_text(t, MAX_MESSAGE_BYTES));
                for h in headers {
                    *h = sanitize_text(std::mem::take(h), MAX_MESSAGE_BYTES);
                }
                for row in rows {
                    for cell in row {
                        *cell = sanitize_text(std::mem::take(cell), MAX_BLOCK_BYTES);
                    }
                }
            }
            PreviewBlock::Slide {
                title, lines, notes, ..
            } => {
                *title = title.take().map(|t| sanitize_text(t, MAX_MESSAGE_BYTES));
                for l in lines {
                    *l = sanitize_text(std::mem::take(l), MAX_BLOCK_BYTES);
                }
                *notes = notes.take().map(|n| sanitize_text(n, MAX_BLOCK_BYTES));
            }
            PreviewBlock::Graph { headers, rows } => {
                headers.truncate(MAX_COLUMNS);
                for h in headers {
                    *h = sanitize_text(std::mem::take(h), 64);
                }
                rows.truncate(MAX_GRAPH_ROWS);
                rows.iter_mut().for_each(sanitize_row);
            }
            PreviewBlock::Datagrid { id, columns, .. } => {
                *id = sanitize_text(std::mem::take(id), 1024);
                columns.truncate(MAX_GRID_COLUMNS);
                for column in columns {
                    column.title = sanitize_text(std::mem::take(&mut column.title), 1024);
                }
            }
            PreviewBlock::Choices { items } => {
                items.truncate(MAX_CHOICES);
                for item in items {
                    for text in [&mut item.id, &mut item.title, &mut item.detail] {
                        *text = sanitize_text(std::mem::take(text), 1024);
                    }
                }
            }
            PreviewBlock::Rule => {}
        }
    }
}

/// The changes that a plugin may propose about `paths`: what is inside a chosen folder goes
/// to another place inside of it, and a chosen file gets another name in its folder.
pub(crate) fn allowed_changes(changes: Vec<Change>, paths: &[PathBuf]) -> Vec<Change> {
    let direct = |p: &Path| p.is_absolute() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir));
    // What there is may have any name, and what is new, one that every system takes.
    let plain = |c: &Change| {
        let kept = |name: &std::ffi::OsStr| c.from.iter().any(|n| n == name);
        let mut names = c.to.components().filter_map(|part| match part {
            std::path::Component::Normal(name) => Some(name),
            _ => None,
        });
        names.all(|name| kept(name) || name.to_str().is_some_and(is_plain_name))
    };
    // Through a link it would be somewhere else.
    let really_in = |path: &Path, folder: &Path| {
        let existing = path.ancestors().skip(1).find(|p| p.exists());
        let real = existing.and_then(|p| p.canonicalize().ok());
        real.zip(folder.canonicalize().ok())
            .is_some_and(|(p, folder)| p.starts_with(folder))
    };
    let mut taken = BTreeSet::new();
    let mut moved = BTreeSet::new();
    changes
        .into_iter()
        .filter(|c| c.from != c.to && direct(&c.from) && direct(&c.to) && plain(c) && c.from.symlink_metadata().is_ok())
        .filter(|c| {
            paths.iter().any(|p| {
                let inside = |x: &Path| x.starts_with(p) && x != p && really_in(x, p);
                (p.is_dir() && inside(&c.from) && inside(&c.to)) || (c.from == *p && c.to.parent() == p.parent())
            })
        })
        .filter(|c| !c.to.starts_with(&c.from) && moved.insert(c.from.clone()) && taken.insert(c.to.clone()))
        .take(MAX_CHANGES)
        .collect()
}

/// A name that every system takes.
fn is_plain_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 255
        && !name.ends_with(['.', ' '])
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
}

/// The whole path of a file the plugin wrote, in the temporary folder or in its own, when it
/// is not too large.
pub(crate) fn own_file(path: &Path, plugin_dir: &Path, most: u64) -> Option<PathBuf> {
    let canon = path.canonicalize().ok()?;
    let inside = |root: &Path| root.canonicalize().is_ok_and(|r| canon.starts_with(r));
    if !inside(&std::env::temp_dir()) && !inside(plugin_dir) {
        return None;
    }
    let meta = std::fs::metadata(&canon).ok()?;
    (meta.is_file() && meta.len() <= most).then_some(canon)
}

/// The blocks say the place of a picture in the answer, and some of those may have been refused.
pub(crate) fn place_pictures(blocks: &mut [PreviewBlock], frames: &[ImageFrame]) {
    for block in blocks {
        if let PreviewBlock::Picture { frame, text } = block {
            match frames.iter().position(|f| f.place == *frame as usize) {
                Some(place) => *frame = place as u32,
                None => {
                    *block = PreviewBlock::Quote {
                        text: std::mem::take(text),
                    }
                }
            }
        }
    }
}

pub(crate) fn validate_frames(frames: Vec<ImageFrame>, plugin_dir: &Path) -> Vec<ImageFrame> {
    frames
        .into_iter()
        .enumerate()
        .filter_map(|(place, mut frame)| {
            frame.place = place;
            frame.path = own_file(&frame.path, plugin_dir, MAX_FRAME_BYTES)?;
            frame.label = frame.label.map(|l| sanitize_text(l, MAX_MESSAGE_BYTES));
            Some(frame)
        })
        .collect()
}
