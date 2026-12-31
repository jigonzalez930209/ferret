//! The filter / search query language, shared by the filter bar, recursive search and
//! smart collections.
//!
//! ```text
//! report ext:pdf,docx size:>1MB modified:week -draft tag:red kind:document
//! ```
//! Plain words must all appear in the name, with or without accents; `-word` must not. Operators:
//! `ext:` (extensions), `kind:` (folder, file, image, video, audio, document, code,
//! archive), `size:` (`>`, `>=`, `<`, `<=`, `=` with B/KB/MB/GB), `modified:` (`today`,
//! `yesterday`, `week`, `month`, `year`, or `>YYYY-MM-DD` / `<YYYY-MM-DD`, UTC days),
//! `tag:` (a color label), `re:` (a regular expression on the name), `content:` (text inside
//! the file), `duration:` (`>10m`, `<1:30`, of sound and video), `width:`, `height:` and
//! `dimensions:` (`>=1920x1080`, of pictures and video). The columns of the plugins in use are
//! operators too, by their names (`pages:>10`). Quotes keep spaces together: `content:"two words"`. Unknown operators are treated as plain words.
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::columns::{self, ColumnId};
use crate::entry::{Entry, EntryKind};
use crate::facts::Facts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cmp {
    Gt,
    Ge,
    Lt,
    Le,
    Eq,
}

impl Cmp {
    fn test<T: PartialOrd>(self, a: T, b: T) -> bool {
        match self {
            Self::Gt => a > b,
            Self::Ge => a >= b,
            Self::Lt => a < b,
            Self::Le => a <= b,
            Self::Eq => a == b,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Age {
    /// Modified within this many seconds before now.
    Within(u64),
    /// Compared with an absolute time (seconds since the epoch).
    Than(Cmp, u64),
    /// Between two instants: yesterday.
    Between(u64, u64),
}

/// A parsed query.
#[derive(Clone, Debug, Default)]
pub struct Query {
    words: Vec<String>,
    not_words: Vec<String>,
    exts: Vec<String>,
    kinds: Vec<String>,
    sizes: Vec<(Cmp, u64)>,
    modified: Vec<Age>,
    tags: Vec<String>,
    patterns: Vec<regex::Regex>,
    /// Lower case text the file must contain.
    contents: Vec<String>,
    /// In seconds.
    durations: Vec<(Cmp, u64)>,
    widths: Vec<(Cmp, u32)>,
    heights: Vec<(Cmp, u32)>,
    /// Of the columns of the plugins in use, by their names.
    columns: Vec<(Vec<ColumnId>, Cmp, String)>,
}

/// The line of a file where a text was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// From 1.
    pub number: usize,
    pub text: String,
}

/// Files larger than this are not read for `content:`.
const MAX_CONTENT_BYTES: u64 = 16 * 1024 * 1024;

/// Whether it is worth reading before it is asked for.
pub(crate) fn may_be_text(entry: &Entry) -> bool {
    /// Larger ones are data, or logs that change all the time.
    const MOST: u64 = 2 << 20;
    const NEVER: [&str; 24] = [
        "pdf", "doc", "docx", "odt", "xls", "xlsx", "ods", "ppt", "pptx", "zip", "gz", "xz", "zst", "bz2", "7z", "rar",
        "o", "a", "so", "dll", "exe", "class", "pyc", "bin",
    ];
    entry.kind == EntryKind::File && entry.size <= MOST && !NEVER.contains(&entry.extension().as_str())
}

type Takes = dyn Fn(&str) -> bool + Send + Sync;
type Reads = dyn Fn(&Entry) -> Option<String> + Send + Sync;

/// Gives the text of files that are not plain text (a plugin does).
#[derive(Clone)]
pub struct Reader {
    /// Whether it reads the files with this name.
    pub takes: Arc<Takes>,
    pub read: Arc<Reads>,
}

static READER: std::sync::RwLock<Option<Reader>> = std::sync::RwLock::new(None);

pub fn set_reader(reader: Option<Reader>) {
    *READER.write().unwrap_or_else(std::sync::PoisonError::into_inner) = reader;
}

fn reader_of(entry: &Entry) -> Option<Reader> {
    if entry.kind != EntryKind::File {
        return None;
    }
    let reader = READER.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    reader.as_ref().filter(|r| (r.takes)(&entry.name)).cloned()
}

/// The text of a file, if it is one.
pub(crate) fn read_text(entry: &Entry) -> Option<String> {
    if let Some(reader) = reader_of(entry) {
        return (reader.read)(entry);
    }
    if entry.kind != EntryKind::File || entry.size > MAX_CONTENT_BYTES {
        return None;
    }
    let bytes = std::fs::read(&entry.path).ok()?;
    let binary = bytes.iter().take(8192).any(|b| *b == 0);
    (!binary).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

/// The line of `text` with `what`; `lower` is the same text in lower case.
fn line_of(text: &str, lower: &str, what: &str) -> Option<Line> {
    /// A line can be a whole file: only what is around.
    const BEFORE: usize = 40;
    const MOST: usize = 200;
    let at = lower.find(what)?;
    let begins = lower[..at].rfind('\n').map_or(0, |n| n + 1);
    let number = lower[..at].matches('\n').count();
    let line = text.split('\n').nth(number)?;
    let skip = lower[begins..at].chars().count().saturating_sub(BEFORE);
    let mut shown: String = line
        .chars()
        .skip(if skip < BEFORE { 0 } else { skip })
        .take(MOST)
        .collect();
    shown = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    if skip >= BEFORE {
        shown.insert(0, '…');
    }
    Some(Line {
        number: number + 1,
        text: shown,
    })
}

/// Splits a query at spaces, keeping quoted parts whole. The quotes stay.
pub fn tokens(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    for c in text.chars() {
        if c == '"' {
            quoted = !quoted;
        }
        if c.is_whitespace() && !quoted {
            out.push(String::new());
        } else if let Some(last) = out.last_mut() {
            last.push(c);
        }
    }
    out.retain(|t| !t.is_empty());
    out
}

/// The filters of a query (`ext:pdf`, `size:>1MB`), without its plain words.
pub fn filters(text: &str) -> Vec<String> {
    tokens(text)
        .into_iter()
        .filter(|t| {
            let q = Query::parse(t);
            q.words.is_empty() && q.not_words.is_empty() && !q.is_empty()
        })
        .collect()
}

/// `text` without one of its [`filters`].
pub fn without(text: &str, filter: &str) -> String {
    let mut all = tokens(text);
    if let Some(i) = all.iter().position(|t| t == filter) {
        all.remove(i);
    }
    all.join(" ")
}

impl Query {
    pub fn parse(text: &str) -> Self {
        let mut q = Self::default();
        for token in tokens(text) {
            let token = token.replace('"', "");
            // Case matters in a pattern (`\\D` is not `\\d`), so it is taken as typed.
            if let Some(pattern) = token.strip_prefix("re:").filter(|p| !p.is_empty())
                && let Ok(re) = regex::RegexBuilder::new(pattern).case_insensitive(true).build()
            {
                q.patterns.push(re);
                continue;
            }
            let lower = token.to_lowercase();
            if let Some((key, value)) = lower.split_once(':')
                && !value.is_empty()
                && q.operator(key, value)
            {
                continue;
            }
            let word = crate::fold::fold(&token);
            match word.strip_prefix('-') {
                Some(rest) if !rest.is_empty() => q.not_words.push(rest.to_owned()),
                _ => q.words.push(word),
            }
        }
        q
    }

    fn operator(&mut self, key: &str, value: &str) -> bool {
        match key {
            "content" => self.contents.push(value.to_owned()),
            "ext" => self
                .exts
                .extend(value.split(',').map(|e| e.trim_start_matches('.').to_owned())),
            "kind" => self.kinds.extend(value.split(',').map(str::to_owned)),
            "tag" => self.tags.extend(value.split(',').map(str::to_owned)),
            "size" => match parse_size(value) {
                Some(s) => self.sizes.push(s),
                None => return false,
            },
            "duration" => match parse_duration(value) {
                Some(d) => self.durations.push(d),
                None => return false,
            },
            "width" | "height" => {
                let (cmp, number) = split_cmp(value);
                let Ok(number) = number.trim_end_matches("px").parse() else {
                    return false;
                };
                let list = if key == "width" {
                    &mut self.widths
                } else {
                    &mut self.heights
                };
                list.push((cmp, number));
            }
            "dimensions" => {
                let (cmp, both) = split_cmp(value);
                let both = both.split_once(['x', '×']);
                let Some((Ok(w), Ok(h))) = both.map(|(w, h)| (w.parse(), h.parse())) else {
                    return false;
                };
                self.widths.push((cmp, w));
                self.heights.push((cmp, h));
            }
            "modified" => match parse_age(value) {
                Some(a) => self.modified.push(a),
                None => return false,
            },
            _ => {
                let called = columns::called(key);
                if called.is_empty() {
                    return false;
                }
                let (cmp, rest) = split_cmp(value);
                self.columns.push((called, cmp, rest.to_owned()));
            }
        }
        true
    }

    /// True when the query only looks at names (so a listing needs no metadata).
    pub fn names_only(&self) -> bool {
        self.exts.is_empty()
            && self.kinds.is_empty()
            && self.sizes.is_empty()
            && self.modified.is_empty()
            && self.tags.is_empty()
            && self.contents.is_empty()
            && self.columns.is_empty()
            && !self.measures()
    }

    fn measures(&self) -> bool {
        !(self.durations.is_empty() && self.widths.is_empty() && self.heights.is_empty())
    }

    /// It asks for what only ffprobe tells.
    pub fn needs_ffprobe(&self) -> bool {
        !self.durations.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.names_only() && self.patterns.is_empty() && self.words.is_empty() && self.not_words.is_empty()
    }

    /// The name-only part of the query: a cheap test to run before reading metadata.
    pub fn matches_name(&self, name: &str) -> bool {
        if !self.patterns.iter().all(|re| re.is_match(name)) {
            return false;
        }
        let name = crate::fold::fold(name);
        self.words.iter().all(|w| name.contains(w)) && !self.not_words.iter().any(|w| name.contains(w))
    }

    /// Whether any of many names, folded and one after another, may match.
    pub(crate) fn may_be_among(&self, folded: &str) -> bool {
        self.words.iter().all(|w| folded.contains(w))
    }

    /// As [`Self::matches_name`], but the words may have a small mistake.
    pub(crate) fn like_name(&self, name: &str) -> bool {
        let folded = crate::fold::fold(name);
        !self.words.is_empty()
            && self.patterns.iter().all(|re| re.is_match(name))
            && self.words.iter().all(|w| crate::fold::similar(w, &folded))
            && !self.not_words.iter().any(|w| folded.contains(w))
    }

    /// The query looks inside files, which only a search does (it reads the disk).
    pub fn reads_content(&self) -> bool {
        !self.contents.is_empty() || self.measures()
    }

    /// Whether what is inside the file matches: its texts and its measures. With the line of
    /// the first text. Binary and very large files have none.
    pub fn look_inside(&self, entry: &Entry, facts: Option<&Facts>) -> Option<Option<Line>> {
        if !self.reads_content() {
            return Some(None);
        }
        if entry.kind != EntryKind::File {
            return None;
        }
        if self.measures() {
            media_kind(&entry.path)?;
            let found = match facts {
                Some(facts) => facts.measures(entry),
                None => crate::media::measures(&entry.path),
            };
            let (w, h) = found.size.unzip();
            let seconds = found.seconds.map(|s| s.round() as u64);
            let right = |all: &[(Cmp, u32)], side: Option<u32>| {
                all.iter().all(|(cmp, v)| side.is_some_and(|side| cmp.test(side, *v)))
            };
            let long = |(cmp, v): &(Cmp, u64)| seconds.is_some_and(|s| cmp.test(s, *v));
            if !self.durations.iter().all(long) || !right(&self.widths, w) || !right(&self.heights, h) {
                return None;
            }
        }
        let Some(first) = self.contents.first() else {
            return Some(None);
        };
        // "Not a text" may be from before there was a plugin that reads it.
        let known = |f: &Facts| {
            f.may_contain(entry, &self.contents)
                .filter(|_| f.may_contain(entry, &[]) == Some(true) || reader_of(entry).is_none())
        };
        if facts.and_then(known) == Some(false) {
            return None;
        }
        let text = read_text(entry);
        let lower = text.as_ref().map(|t| t.to_lowercase());
        if let Some(facts) = facts.filter(|_| entry.size <= MAX_CONTENT_BYTES) {
            facts.learn_text(entry, lower.as_deref());
        }
        let (text, lower) = (text?, lower?);
        let all = self.contents.iter().all(|c| lower.contains(c));
        all.then(|| line_of(&text, &lower, first))
    }

    /// Does `entry` match? `label_of` gives the color label of a path, for `tag:`.
    pub fn matches(&self, entry: &Entry, now: SystemTime, label_of: &dyn Fn(&Path) -> Option<String>) -> bool {
        self.matches_name(&entry.name) && self.matches_rest(entry, now, label_of)
    }

    /// All but the name.
    pub(crate) fn matches_rest(
        &self,
        entry: &Entry,
        now: SystemTime,
        label_of: &dyn Fn(&Path) -> Option<String>,
    ) -> bool {
        if !self.exts.is_empty() && !self.exts.contains(&entry.extension()) {
            return false;
        }
        if !self.kinds.is_empty() && !self.kinds.iter().any(|k| kind_matches(k, entry)) {
            return false;
        }
        if !self
            .sizes
            .iter()
            .all(|(cmp, v)| !entry.is_dir() && cmp.test(entry.size, *v))
        {
            return false;
        }
        if !self
            .modified
            .iter()
            .all(|age| modified_matches(*age, entry.modified, now))
        {
            return false;
        }
        if !self.tags.is_empty() {
            let label = label_of(&entry.path);
            if !self.tags.iter().any(|t| label.as_deref() == Some(t.as_str())) {
                return false;
            }
        }
        self.columns.iter().all(|(called, cmp, value)| {
            let cells = called.iter().filter_map(|c| columns::cell(&entry.path, *c));
            cells.into_iter().any(|cell| match (cell.number, value.parse::<f64>()) {
                (Some(n), Ok(v)) => cmp.test(n, v),
                _ => *cmp == Cmp::Eq && crate::fold::fold(&cell.text).contains(&crate::fold::fold(value)),
            })
        })
    }
}

/// Indices of entries that match `query` (empty query → all).
pub fn filter(
    entries: &[Entry],
    query: &str,
    now: SystemTime,
    label_of: &dyn Fn(&Path) -> Option<String>,
) -> Vec<usize> {
    let q = Query::parse(query);
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| q.is_empty() || q.matches(e, now, label_of))
        .map(|(i, _)| i)
        .collect()
}

const KINDS: [(&str, &[&str]); 6] = [
    (
        "image",
        &[
            "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff", "svg", "heic", "avif",
        ],
    ),
    ("video", &["mp4", "mkv", "webm", "mov", "avi", "wmv", "flv", "m4v"]),
    ("audio", &["mp3", "flac", "wav", "ogg", "opus", "m4a", "aac"]),
    (
        "document",
        &[
            "pdf", "doc", "docx", "odt", "xls", "xlsx", "ods", "ppt", "pptx", "txt", "md", "rtf",
        ],
    ),
    (
        "code",
        &[
            "rs", "py", "js", "ts", "c", "cpp", "h", "java", "go", "rb", "sh", "toml", "json", "yaml", "yml", "html",
            "css",
        ],
    ),
    ("archive", &["zip", "tar", "gz", "xz", "zst", "bz2", "7z", "rar"]),
];

/// "image", "video" or "audio".
pub(crate) fn media_kind(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let media = KINDS.iter().filter(|(k, _)| matches!(*k, "image" | "video" | "audio"));
    media
        .into_iter()
        .find(|(_, exts)| exts.contains(&ext.as_str()))
        .map(|(k, _)| *k)
}

/// Whether an entry is of a kind ("image", "archive"…), as in `kind:`.
pub fn kind_matches(kind: &str, entry: &Entry) -> bool {
    match kind {
        "folder" | "dir" => entry.kind == EntryKind::Dir,
        "file" => entry.kind == EntryKind::File,
        other => KINDS
            .iter()
            .find(|(k, _)| *k == other)
            .is_some_and(|(_, exts)| !entry.is_dir() && exts.contains(&entry.extension().as_str())),
    }
}

/// The value of an operator in a query, if it is there.
pub fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let of = |w: &'a str| w.strip_prefix(key)?.strip_prefix(':');
    split_words(text).into_iter().find_map(of)
}

/// The query with the operator at that value, or without it when that was its value already.
/// The other words stay as they were written.
pub fn toggled(text: &str, key: &str, new: &str) -> String {
    let same = value(text, key) == Some(new);
    let mut words = split_words(text);
    words.retain(|w| w.strip_prefix(key).is_none_or(|rest| !rest.starts_with(':')));
    let added = format!("{key}:{new}");
    if !same && !new.is_empty() {
        words.push(&added);
    }
    words.join(" ")
}

/// The words of a query, with those between quotes together.
fn split_words(text: &str) -> Vec<&str> {
    let mut quoted = false;
    text.split(|c: char| {
        quoted ^= c == '"';
        c.is_whitespace() && !quoted
    })
    .filter(|w| !w.is_empty())
    .collect()
}

fn parse_size(value: &str) -> Option<(Cmp, u64)> {
    let (cmp, rest) = split_cmp(value);
    let digits_end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    let number: f64 = rest[..digits_end].parse().ok()?;
    let unit = match &rest[digits_end..] {
        "" | "b" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0_f64.powi(4),
        _ => return None,
    };
    Some((cmp, (number * unit) as u64))
}

/// `90`, `90s`, `10m`, `1h30m`, `1:30` or `1:02:03`, in seconds.
fn parse_duration(value: &str) -> Option<(Cmp, u64)> {
    let (cmp, rest) = split_cmp(value);
    if rest.contains(':') {
        let parts: Vec<u64> = rest.split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
        let total = parts.iter().try_fold(0u64, |a, p| a.checked_mul(60)?.checked_add(*p))?;
        return (parts.len() <= 3).then_some((cmp, total));
    }
    let (mut total, mut number) = (0u64, String::new());
    for c in rest.chars() {
        let unit = match c {
            '0'..='9' => {
                number.push(c);
                continue;
            }
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        let n: u64 = std::mem::take(&mut number).parse().ok()?;
        total = total.checked_add(n.checked_mul(unit)?)?;
    }
    if !number.is_empty() {
        total = total.checked_add(number.parse().ok()?)?;
    }
    (!rest.is_empty()).then_some((cmp, total))
}

fn split_cmp(value: &str) -> (Cmp, &str) {
    for (prefix, cmp) in [
        (">=", Cmp::Ge),
        ("<=", Cmp::Le),
        (">", Cmp::Gt),
        ("<", Cmp::Lt),
        ("=", Cmp::Eq),
    ] {
        if let Some(rest) = value.strip_prefix(prefix) {
            return (cmp, rest);
        }
    }
    (Cmp::Eq, value)
}

fn parse_age(value: &str) -> Option<Age> {
    const DAY: u64 = 86_400;
    match value {
        "today" => Some(Age::Within(0)),
        "yesterday" => Some(Age::Between(DAY, 0)),
        "week" => Some(Age::Within(7 * DAY)),
        "month" => Some(Age::Within(30 * DAY)),
        "year" => Some(Age::Within(365 * DAY)),
        _ => {
            let (cmp, date) = split_cmp(value);
            if cmp == Cmp::Eq && !value.starts_with('=') {
                // A bare date means "on that day".
                let day = parse_date(date)?;
                return Some(Age::Between(day, day + DAY));
            }
            Some(Age::Than(cmp, parse_date(date)?))
        }
    }
}

/// `YYYY-MM-DD` → seconds since the epoch at 00:00 UTC.
pub fn parse_date(text: &str) -> Option<u64> {
    let mut parts = text.split('-');
    let (y, m, d): (i64, i64, i64) = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // days_from_civil
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400).ok()
}

fn modified_matches(age: Age, modified: Option<SystemTime>, now: SystemTime) -> bool {
    let Some(secs) = modified
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
    else {
        return false;
    };
    let now_secs = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    let midnight = now_secs - now_secs % 86_400;
    match age {
        // "today": since the start of today (UTC).
        Age::Within(0) => secs >= midnight,
        Age::Within(window) => secs + window >= now_secs,
        // "yesterday": the day before today.
        Age::Between(86_400, 0) => secs >= midnight.saturating_sub(86_400) && secs < midnight,
        Age::Between(from, to) => secs >= from && secs < to,
        Age::Than(cmp, at) => cmp.test(secs, at),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn quotes_patterns_and_filters() {
        assert_eq!(
            tokens(r#"a  content:"two words" b"#),
            ["a", r#"content:"two words""#, "b"]
        );
        let q = Query::parse(r"re:^IMG_\D+$");
        assert!(q.matches_name("img_abc") && !q.matches_name("IMG_123"));
        let text = r#"report ext:pdf -draft content:"a b" size:>1MB nope:x"#;
        assert_eq!(filters(text), ["ext:pdf", r#"content:"a b""#, "size:>1MB"]);
        assert_eq!(
            without(text, "ext:pdf"),
            r#"report -draft content:"a b" size:>1MB nope:x"#
        );
        // An unfinished pattern is a plain word while it is being typed.
        assert!(Query::parse("re:(").matches_name("re:("));
    }

    /// Any text parses, and matching never panics.
    #[test]
    fn random_queries_never_panic() {
        let parts = [
            "ext:",
            "size:",
            ">",
            "1e9GB",
            "modified:",
            "9999-99-99",
            "\"",
            " ",
            "re:",
            "[",
            "é",
            "-",
            ":",
            "tag:x",
            "content:",
            "duration:",
            "1:9h",
            "99999999999999999999h",
            "dimensions:9x",
        ];
        let mut seed = 88_172_645_463_325_252_u64;
        for _ in 0..5000 {
            let mut text = String::new();
            for _ in 0..6 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                text.push_str(parts[(seed % parts.len() as u64) as usize]);
            }
            let _ = (
                Query::parse(&text).matches_name("é.txt"),
                filters(&text),
                without(&text, "tag:x"),
            );
        }
    }

    const NOW: u64 = 1_709_643_849; // 2024-03-05 13:04:09 UTC

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn file(name: &str, size: u64, modified: u64) -> Entry {
        Entry {
            name: name.into(),
            path: PathBuf::from(format!("/d/{name}")),
            kind: EntryKind::File,
            is_symlink: false,
            size,
            items: None,
            total: None,
            modified: Some(at(modified)),
            hidden: false,
            cloud: None,
        }
    }

    fn hits(query: &str, entries: &[Entry]) -> Vec<String> {
        let none = |_: &Path| None;
        filter(entries, query, at(NOW), &none)
            .into_iter()
            .map(|i| entries[i].name.clone())
            .collect()
    }

    #[test]
    fn words_exclusions_ext_kind_size() {
        let e = [
            file("report.pdf", 2_000_000, NOW),
            file("draft report.docx", 10, NOW),
            file("photo.JPG", 5_000_000, NOW),
        ];
        assert_eq!(hits("report", &e), ["report.pdf", "draft report.docx"]);
        assert_eq!(hits("report -draft", &e), ["report.pdf"]);
        assert_eq!(hits("ext:pdf,docx", &e), ["report.pdf", "draft report.docx"]);
        assert_eq!(hits("kind:image", &e), ["photo.JPG"]);
        assert_eq!(hits("size:>1mb", &e), ["report.pdf", "photo.JPG"]);
        assert_eq!(hits("size:<=10", &e), ["draft report.docx"]);
        assert_eq!(hits("", &e).len(), 3);
        assert_eq!(hits("nope:1 report", &e).len(), 0, "unknown operators are plain words");
    }

    #[test]
    fn dates_and_tags() {
        let day = 86_400;
        let e = [
            file("today", 1, NOW - 3600),
            file("yest", 1, NOW - day),
            file("old", 1, NOW - 40 * day),
        ];
        assert_eq!(hits("modified:today", &e), ["today"]);
        assert_eq!(hits("modified:yesterday", &e), ["yest"]);
        assert_eq!(hits("modified:week", &e), ["today", "yest"]);
        assert_eq!(hits("modified:<2024-02-01", &e), ["old"]);
        assert_eq!(hits("modified:2024-03-05", &e), ["today"]);
        let red = |p: &Path| (p.file_name().is_some_and(|n| n == "old")).then(|| "red".to_owned());
        let got: Vec<_> = filter(&e, "tag:red", at(NOW), &red)
            .into_iter()
            .map(|i| e[i].name.clone())
            .collect();
        assert_eq!(got, ["old"]);
    }

    #[test]
    fn size_units_and_bad_values() {
        assert_eq!(parse_size(">100mb"), Some((Cmp::Gt, 100 * 1024 * 1024)));
        assert_eq!(parse_size("1.5kb"), Some((Cmp::Eq, 1536)));
        assert_eq!(parse_size(">abc"), None);
        assert_eq!(parse_date("2024-13-01"), None);
    }

    #[test]
    fn durations_and_measures() {
        for (text, seconds) in [
            ("90", 90),
            ("90s", 90),
            (">10m", 600),
            ("1h30m", 5400),
            ("1:30", 90),
            ("<1:02:03", 3723),
        ] {
            assert_eq!(parse_duration(text).map(|d| d.1), Some(seconds), "{text}");
        }
        for text in ["", ">", "m", "1:2:3:4", "1x", "::"] {
            assert_eq!(parse_duration(text), None, "{text}");
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        image::RgbImage::new(300, 200).save(&path).unwrap();
        let entry = Entry::from_path(&path, false).unwrap();
        let has = |q: &str| Query::parse(q).look_inside(&entry, None).is_some();
        assert!(has("width:300") && has("dimensions:>=300x200") && has("width:>200 height:<=200"));
        assert!(!has("width:>300") && !has("dimensions:>200x200") && !has("duration:>0"));
        assert_eq!(
            filters("dimensions:9x duration:>1m width:>9"),
            ["duration:>1m", "width:>9"]
        );
    }

    #[test]
    fn the_line_where_a_text_is() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        let long = "x ".repeat(300);
        std::fs::write(&path, format!("one\n  İ Two\tKiwis ñ\r\n{long}Banana{long}\n")).unwrap();
        let entry = Entry::from_path(&path, false).unwrap();
        let line = |q: &str| Query::parse(q).look_inside(&entry, None).flatten();
        let two = Line {
            number: 2,
            text: "İ Two Kiwis ñ".into(),
        };
        assert_eq!(line("content:kiwi content:one"), Some(two));
        let far = line("content:banana").unwrap();
        assert!(far.number == 3 && far.text.starts_with('…') && far.text.contains("Banana"));
        assert!(Query::parse("content:pear").look_inside(&entry, None).is_none());
    }
}

#[cfg(test)]
mod toggle_tests {
    use super::{toggled, value};

    #[test]
    fn operators_go_in_and_out() {
        let q = toggled("report content:\"two words\"", "kind", "image");
        assert_eq!(q, "report content:\"two words\" kind:image");
        assert_eq!(value(&q, "kind"), Some("image"));
        let other = toggled(&q, "kind", "video");
        assert_eq!(other, "report content:\"two words\" kind:video");
        assert_eq!(toggled(&other, "kind", "video"), "report content:\"two words\"");
        assert_eq!(toggled("kinds", "kind", ""), "kinds");
    }
}
