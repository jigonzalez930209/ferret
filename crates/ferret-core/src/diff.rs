//! Line diff of two text files with word-level highlights, for the diff preview.
use crate::trf;
use std::fs;
use std::path::Path;

use similar::{ChangeTag, TextDiff};

/// Largest file compared (each side).
pub const DIFF_LIMIT: u64 = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Same,
    Removed,
    Added,
}

/// One line of the unified diff. `parts` are `(changed, text)` runs: `changed` marks
/// the words that differ from the paired line on the other side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<usize>,
    pub new_no: Option<usize>,
    pub parts: Vec<(bool, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    /// Hunks of lines; unchanged stretches between them are left out.
    pub hunks: Vec<Vec<DiffLine>>,
    pub added: usize,
    pub removed: usize,
}

impl Diff {
    pub fn identical(&self) -> bool {
        self.added == 0 && self.removed == 0
    }
}

fn read_text(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if meta.len() > DIFF_LIMIT {
        return Err(trf!("{path} is too large to compare here", path = path.display()));
    }
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.iter().take(8192).any(|&b| b == 0) {
        return Err(trf!("{path} is not a text file", path = path.display()));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Compares two files, keeping `context` unchanged lines around each change.
pub fn files(old: &Path, new: &Path, context: usize) -> Result<Diff, String> {
    Ok(texts(&read_text(old)?, &read_text(new)?, context))
}

pub fn texts(old: &str, new: &str, context: usize) -> Diff {
    let diff = TextDiff::from_lines(old, new);
    let mut out = Diff::default();
    for group in diff.grouped_ops(context) {
        let mut hunk = Vec::new();
        for op in group {
            for change in diff.iter_inline_changes(&op) {
                let kind = match change.tag() {
                    ChangeTag::Equal => LineKind::Same,
                    ChangeTag::Delete => LineKind::Removed,
                    ChangeTag::Insert => LineKind::Added,
                };
                match kind {
                    LineKind::Added => out.added += 1,
                    LineKind::Removed => out.removed += 1,
                    LineKind::Same => {}
                }
                let parts = change
                    .iter_strings_lossy()
                    .map(|(emph, s)| (emph, s.trim_end_matches(['\n', '\r']).to_owned()))
                    .filter(|(_, s)| !s.is_empty())
                    .collect();
                hunk.push(DiffLine {
                    kind,
                    old_no: change.old_index().map(|i| i + 1),
                    new_no: change.new_index().map(|i| i + 1),
                    parts,
                });
            }
        }
        out.hunks.push(hunk);
    }
    out
}

/// What a piece of a document is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Heading,
    Text,
    Code,
    /// The titles of a table.
    Titles,
    /// A row of a table.
    Row,
}

/// A paragraph, a line of code or a row of a table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Piece {
    pub style: Style,
    /// One, but in a row.
    pub cells: Vec<String>,
}

/// A piece of each document that go side by side, by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub same: bool,
}

/// Puts the pieces of two documents side by side.
pub fn pair(old: &[Piece], new: &[Piece]) -> Vec<Pair> {
    use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};
    // Two that have nothing to do with each other would take minutes.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut out = Vec::new();
    for op in capture_diff_slices_deadline(Algorithm::Myers, old, new, Some(deadline)) {
        let (a, b) = (op.old_range(), op.new_range());
        let same = matches!(op, DiffOp::Equal { .. });
        for i in 0..a.len().max(b.len()) {
            let (old_at, new_at) = (a.clone().nth(i), b.clone().nth(i));
            match (old_at, new_at) {
                // A row and a paragraph are not two versions of the same.
                (Some(x), Some(y)) if !same && old[x].style != new[y].style => {
                    out.push(Pair {
                        old: Some(x),
                        new: None,
                        same,
                    });
                    out.push(Pair {
                        old: None,
                        new: Some(y),
                        same,
                    });
                }
                (old, new) => out.push(Pair { old, new, same }),
            }
        }
    }
    out
}

/// A text in runs; those that are only in it are marked.
pub type Runs = Vec<(bool, String)>;

/// The words that change between two texts.
pub fn words(old: &str, new: &str) -> (Runs, Runs) {
    let (mut a, mut b) = (Runs::new(), Runs::new());
    let add = |to: &mut Runs, changed: bool, text: &str| match to.last_mut() {
        Some((last, t)) if *last == changed => t.push_str(text),
        _ => to.push((changed, text.to_owned())),
    };
    for change in TextDiff::from_words(old, new).iter_all_changes() {
        match change.tag() {
            ChangeTag::Equal => {
                add(&mut a, false, change.value());
                add(&mut b, false, change.value());
            }
            ChangeTag::Delete => add(&mut a, true, change.value()),
            ChangeTag::Insert => add(&mut b, true, change.value()),
        }
    }
    (a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(style: Style, cells: &[&str]) -> Piece {
        Piece {
            style,
            cells: cells.iter().map(|c| (*c).to_owned()).collect(),
        }
    }

    #[test]
    fn pieces_go_side_by_side() {
        let old = [
            piece(Style::Heading, &["Prices"]),
            piece(Style::Row, &["Apple", "1"]),
            piece(Style::Row, &["Pear", "2"]),
            piece(Style::Text, &["The end"]),
        ];
        let new = [
            piece(Style::Heading, &["Prices"]),
            piece(Style::Row, &["Apple", "3"]),
            piece(Style::Row, &["Pear", "2"]),
            piece(Style::Row, &["Kiwi", "9"]),
            piece(Style::Text, &["The end"]),
        ];
        let told: Vec<_> = pair(&old, &new).iter().map(|p| (p.old, p.new, p.same)).collect();
        assert_eq!(
            told,
            [
                (Some(0), Some(0), true),
                (Some(1), Some(1), false),
                (Some(2), Some(2), true),
                (None, Some(3), false),
                (Some(3), Some(4), true)
            ]
        );
        // Different things are never the two sides of a change.
        let mixed = pair(&old[3..], &new[3..4]);
        assert_eq!(mixed.len(), 2);
        assert!(pair(&[], &[]).is_empty());
    }

    #[test]
    fn words_that_change() {
        let (a, b) = words("a red car", "a blue car");
        assert_eq!(a, [(false, "a ".into()), (true, "red".into()), (false, " car".into())]);
        assert_eq!(b[1], (true, "blue".into()));
    }

    #[test]
    fn lines_words_and_numbers() {
        let d = texts("a\nhello world\nc\n", "a\nhello there\nc\nd\n", 1);
        assert_eq!((d.added, d.removed), (2, 1));
        let lines: Vec<_> = d.hunks.concat();
        let removed = lines
            .iter()
            .find(|l| l.kind == LineKind::Removed)
            .unwrap_or_else(|| unreachable_line());
        assert_eq!(removed.old_no, Some(2));
        assert!(removed.parts.iter().any(|(changed, s)| *changed && s == "world"));
        assert!(texts("same\n", "same\n", 3).identical());
    }

    fn unreachable_line() -> &'static DiffLine {
        static EMPTY: DiffLine = DiffLine {
            kind: LineKind::Same,
            old_no: None,
            new_no: None,
            parts: Vec::new(),
        };
        &EMPTY
    }
}
