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

#[cfg(test)]
mod tests {
    use super::*;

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
