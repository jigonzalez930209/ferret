//! The pages of the guide: Markdown as blocks with keycaps, tables, numbers and links.
use crisol::egui::{self, Color32, RichText, Sense, Stroke, Ui, vec2};
use crisol::theme;
use ferret_core::i18n::tr;

use crate::sheet::{keycaps, scale, tint};

#[derive(Debug, PartialEq)]
pub(crate) enum Block {
    Heading(usize, String),
    Text(String),
    Item {
        indent: usize,
        number: Option<String>,
        text: String,
    },
    Table(Vec<Vec<String>>),
    Code(String),
    /// `Tags: One · Two` under a version of the changelog.
    Tags(Vec<String>),
}

/// The words of a version that tell at a glance what it brings.
fn tags(text: &str) -> Option<Vec<String>> {
    let list = text.strip_prefix("Tags:")?;
    Some(
        list.split('·')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .collect(),
    )
}

#[derive(Debug, PartialEq)]
pub(crate) enum Span {
    Text { text: String, bold: bool },
    Code(String),
    Key(String),
    Link { text: String, to: String },
}

/// Lines cut to fit the file are joined again.
pub(crate) fn blocks(source: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    let mut front = source.starts_with("---");
    // Whether the next line goes on with the last block.
    let mut going = false;
    for (n, line) in source.lines().enumerate() {
        if front {
            front = n == 0 || line != "---";
            continue;
        }
        let text = line.trim();
        if text.starts_with("```") {
            match code.take() {
                Some(lines) => out.push(Block::Code(lines.join("\n"))),
                None => code = Some(Vec::new()),
            }
            going = false;
            continue;
        }
        if let Some(lines) = &mut code {
            lines.push(line);
            continue;
        }
        let html = text.starts_with("<div") || text.starts_with("</div") || text.starts_with("<img");
        if text.is_empty() || html || text.starts_with(":::") || text.starts_with("![") {
            going = false;
            continue;
        }
        if let Some(words) = tags(text) {
            // The list may go on in the next lines.
            out.push(Block::Tags(words));
            going = true;
            continue;
        }
        if text.starts_with('|') {
            let rule = text.chars().all(|c| "|-: ".contains(c));
            if !rule {
                let row = cells(text);
                match out.last_mut() {
                    Some(Block::Table(rows)) if going => rows.push(row),
                    _ => out.push(Block::Table(vec![row])),
                }
            }
            going = true;
            continue;
        }
        let marks = text.chars().take_while(|c| *c == '#').count();
        if marks > 0 && text.chars().nth(marks) == Some(' ') {
            let title = text.trim_start_matches('#').trim();
            // `[1.2.0] - 2026-01-31` in the changelog.
            let version = title.strip_prefix('[').and_then(|v| v.split_once("] - "));
            let title = version.map_or(title.to_owned(), |(v, day)| format!("{v}  ·  {day}"));
            out.push(Block::Heading(marks, title));
            going = false;
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if let Some(item) = text.strip_prefix("- ") {
            out.push(Block::Item {
                indent,
                number: None,
                text: item.to_owned(),
            });
        } else if let Some((number, item)) = text
            .split_once(". ")
            .filter(|(n, _)| n.len() < 3 && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        {
            out.push(Block::Item {
                indent,
                number: Some(number.to_owned()),
                text: item.to_owned(),
            });
        } else {
            match out.last_mut() {
                Some(Block::Tags(words)) if going => {
                    words.extend(tags(&format!("Tags:{text}")).unwrap_or_default());
                }
                Some(Block::Text(all) | Block::Item { text: all, .. }) if going => {
                    all.push(' ');
                    all.push_str(text);
                }
                _ => out.push(Block::Text(text.to_owned())),
            }
        }
        going = true;
    }
    out
}

fn cells(row: &str) -> Vec<String> {
    let row = row.replace("\\|", "\u{1}");
    let row = row.strip_prefix('|').unwrap_or(&row);
    let row = row.strip_suffix('|').unwrap_or(row);
    row.split('|').map(|c| c.trim().replace('\u{1}', "|")).collect()
}

pub(crate) fn spans(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut now = String::new();
    let (mut bold, mut leaning) = (false, false);
    let mut rest = text;
    let flush = |now: &mut String, bold: bool, out: &mut Vec<Span>| {
        if !now.is_empty() {
            out.push(Span::Text {
                text: std::mem::take(now),
                bold,
            });
        }
    };
    while let Some(c) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("**") {
            flush(&mut now, bold, &mut out);
            bold = !bold;
            rest = after;
        } else if let Some((key, after)) = rest.strip_prefix("<kbd>").and_then(|r| r.split_once("</kbd>")) {
            flush(&mut now, bold, &mut out);
            out.push(Span::Key(key.to_owned()));
            rest = after;
        } else if let Some((code, after)) = rest.strip_prefix('`').and_then(|r| r.split_once('`')) {
            flush(&mut now, bold, &mut out);
            out.push(Span::Code(code.to_owned()));
            rest = after;
        } else if let Some((label, to, after)) = link(rest) {
            flush(&mut now, bold, &mut out);
            out.push(Span::Link {
                text: label.replace("**", "").replace('`', ""),
                to: to.to_owned(),
            });
            rest = after;
        } else {
            let after = rest.get(c.len_utf8()..).unwrap_or_default();
            // *leaning* text shows as plain.
            if c == '*' && (leaning || after.starts_with(char::is_alphanumeric)) {
                leaning = !leaning;
            } else {
                now.push(c);
            }
            rest = after;
        }
    }
    flush(&mut now, bold, &mut out);
    out
}

fn link(text: &str) -> Option<(&str, &str, &str)> {
    let (label, tail) = text.strip_prefix('[')?.split_once("](")?;
    let (to, after) = tail.split_once(')')?;
    (!label.contains(['[', ']'])).then_some((label, to, after))
}

/// A text as it reads, without marks.
pub(crate) fn plain(text: &str) -> String {
    spans(text)
        .into_iter()
        .map(|s| match s {
            Span::Text { text, .. } | Span::Code(text) | Span::Key(text) | Span::Link { text, .. } => text,
        })
        .collect()
}

/// A line of text with everything in it. Returns the address of a link that was clicked.
fn line(ui: &mut Ui, text: &str) -> Option<String> {
    let t = theme::current(ui.ctx());
    let prose = t.text.lerp_to_gamma(t.text_muted, 0.35);
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
        let size = crate::fonts::size(ui.ctx(), 13.0);
        for span in spans(text) {
            match span {
                Span::Text { text, bold } => {
                    let color = if bold { t.text } else { prose };
                    ui.label(RichText::new(text).size(size).color(color));
                }
                Span::Code(code) => {
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(format!("\u{2009}{code}\u{2009}"))
                            .font(crate::fonts::monospace(ui.ctx(), 12.0))
                            .background_color(t.sunken)
                            .color(t.text),
                    );
                }
                Span::Key(key) => {
                    keycaps(ui, &key, t.text);
                }
                Span::Link { text, to } => {
                    if ui.link(RichText::new(text).size(size)).clicked() {
                        clicked = Some(to);
                    }
                }
            }
        }
    });
    clicked
}

/// Shows a page. Returns the address of a link that was clicked.
pub(crate) fn show(ui: &mut Ui, page: &[Block], color: Color32) -> Option<String> {
    let t = theme::current(ui.ctx());
    let s = scale(ui.ctx());
    let mut clicked = None;
    for (n, block) in page.iter().enumerate() {
        match block {
            Block::Heading(level, text) => {
                heading(ui, *level, &plain(text), color);
            }
            Block::Text(text) => {
                clicked = line(ui, text).or(clicked);
                ui.add_space(4.0);
            }
            Block::Item { indent, number, text } => {
                ui.horizontal_top(|ui| {
                    ui.add_space(4.0 + 6.0 * *indent as f32);
                    let side = if number.is_some() { 20.0 * s } else { 10.0 * s };
                    let (rect, _) = ui.allocate_exact_size(vec2(side, 24.0 * s), Sense::hover());
                    if let Some(number) = number {
                        ui.painter().circle_filled(rect.center(), side / 2.0, tint(color, 0.2));
                        let font = crate::fonts::proportional(ui.ctx(), 11.5);
                        ui.painter()
                            .text(rect.center(), egui::Align2::CENTER_CENTER, number, font, t.text);
                    } else {
                        ui.painter().circle_filled(rect.center(), 2.5 * s, color);
                    }
                    ui.vertical(|ui| {
                        ui.add_space(2.0);
                        clicked = line(ui, text).or(clicked.take());
                    });
                });
                if number.is_some() {
                    ui.add_space(4.0);
                }
            }
            Block::Tags(words) => chips(ui, words, color),
            Block::Table(rows) => {
                clicked = table(ui, n, rows, color).or(clicked);
                ui.add_space(6.0);
            }
            Block::Code(code) => {
                egui::Frame::new()
                    .fill(t.sunken)
                    .stroke(Stroke::new(1.0, t.border))
                    .corner_radius(6)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let text = RichText::new(code).font(crate::fonts::monospace(ui.ctx(), 12.0));
                        ui.add(egui::Label::new(text.color(t.text)).wrap());
                    });
                ui.add_space(6.0);
            }
        }
    }
    clicked
}

fn heading(ui: &mut Ui, level: usize, text: &str, color: Color32) {
    let t = theme::current(ui.ctx());
    // The parts of the changelog.
    let part = match (level, text) {
        (3, "Added") => Some((tr("Added"), t.success)),
        (3, "Changed") => Some((tr("Changed"), t.accent)),
        (3, "Fixed") => Some((tr("Fixed"), t.warning)),
        (3, "Removed") => Some((tr("Removed"), t.danger)),
        _ => None,
    };
    if let Some((name, color)) = part {
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(tint(color, 0.18))
            .corner_radius(20)
            .inner_margin(egui::Margin::symmetric(9, 2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (dot, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.0, color);
                    ui.label(
                        RichText::new(name)
                            .size(crate::fonts::size(ui.ctx(), 12.0))
                            .color(t.text),
                    );
                });
            });
        ui.add_space(2.0);
        return;
    }
    let size = [20.0, 16.0, 14.0].get(level.saturating_sub(1)).copied().unwrap_or(13.0);
    if level > 1 {
        ui.add_space(10.0);
    }
    let text = RichText::new(text)
        .size(crate::fonts::size(ui.ctx(), size))
        .color(t.text);
    let shown = ui.add(egui::Label::new(text).wrap());
    if level < 3 {
        let y = shown.rect.bottom() + 4.0;
        let left = shown.rect.left();
        ui.painter()
            .hline(left..=ui.max_rect().right(), y, Stroke::new(1.0, t.border));
        ui.painter().hline(left..=left + 36.0, y, Stroke::new(2.0, color));
        ui.add_space(8.0);
    }
}

fn chips(ui: &mut Ui, words: &[String], color: Color32) {
    let t = theme::current(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for word in words {
            // Each one takes its own room, so that the row goes on below: a frame would not.
            let font = crate::fonts::proportional(ui.ctx(), 11.5);
            let text = ui.painter().layout_no_wrap(word.clone(), font, t.text);
            let (rect, response) = ui.allocate_exact_size(text.size() + vec2(18.0, 6.0), Sense::hover());
            ui.painter().rect_filled(rect, rect.height() / 2.0, tint(color, 0.14));
            ui.painter().galley(rect.min + vec2(9.0, 3.0), text, t.text);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, word));
        }
    });
    ui.add_space(4.0);
}

fn table(ui: &mut Ui, id: usize, rows: &[Vec<String>], color: Color32) -> Option<String> {
    let t = theme::current(ui.ctx());
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    // Wide columns for long texts, but none too narrow for its words.
    let weights: Vec<f32> = (0..columns)
        .map(|c| {
            let longest = rows.iter().filter_map(|r| r.get(c)).map(|x| plain(x).chars().count());
            (longest.max().unwrap_or(0) as f32).clamp(12.0, 46.0)
        })
        .collect();
    let total: f32 = weights.iter().sum();
    let mut clicked = None;
    egui::Frame::new()
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(6)
        .inner_margin(1)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let width = ui.available_width();
            for (n, row) in rows.iter().enumerate() {
                let back = ui.painter().add(egui::Shape::Noop);
                let shown = ui.push_id((id, n), |ui| {
                    ui.horizontal_top(|ui| {
                        ui.set_min_width(width);
                        for (c, weight) in weights.iter().enumerate() {
                            let w = width * weight / total;
                            ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.set_width(w);
                                egui::Frame::new()
                                    .inner_margin(egui::Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let text = row.get(c).map(String::as_str).unwrap_or_default();
                                        if n == 0 {
                                            let size = crate::fonts::size(ui.ctx(), 12.0);
                                            ui.label(RichText::new(plain(text)).size(size).color(t.text));
                                        } else {
                                            clicked = line(ui, text).or(clicked.take());
                                        }
                                    });
                            });
                        }
                    });
                });
                let fill = if n == 0 {
                    tint(color, 0.14)
                } else if n % 2 == 0 {
                    tint(t.text, 0.03)
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter()
                    .set(back, egui::Shape::rect_filled(shown.response.rect, 4.0, fill));
            }
        });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tags_of_a_version_are_told_apart() {
        let page = blocks("## [1.0.0] - 2026-01-01\n\nTags: One · Two words ·\nThree\n\nText\n");
        let words = ["One", "Two words", "Three"].map(str::to_owned).to_vec();
        assert_eq!(page.get(1), Some(&Block::Tags(words)));
        assert_eq!(page.get(2), Some(&Block::Text("Text".to_owned())));
    }

    /// Every version after 0.45.0 says in at least ten tags what it brings.
    #[test]
    fn every_new_version_has_its_tags() {
        let page = blocks(include_str!("../../../CHANGELOG.md"));
        let (mut version, mut count, mut checked) = (None::<String>, 0, Vec::new());
        for block in &page {
            match block {
                Block::Heading(2, title) => {
                    checked.extend(version.take().map(|v| (v, count)));
                    version = title.split_once("  ·  ").map(|(v, _)| v.to_owned());
                    count = 0;
                }
                Block::Tags(words) => count += words.len(),
                _ => {}
            }
        }
        checked.extend(version.map(|v| (v, count)));
        let newer = |v: &str| {
            let mut parts = v.split('.').map(|n| n.parse::<u32>().unwrap_or(0));
            [parts.next(), parts.next(), parts.next()] > [Some(0), Some(45), Some(0)]
        };
        for (version, count) in checked.iter().filter(|(v, _)| newer(v)) {
            assert!(*count >= 10, "{version} has {count} tags in CHANGELOG.md, and needs 10");
        }
    }

    #[test]
    fn cut_lines_are_joined_and_pictures_left_out() {
        let page = blocks("# A\n\nOne\ntwo.\n\n![x](/a.png)\n\n1. First\n   more\n2. Second\n- dot\n");
        let item = |number: Option<&str>, text: &str| Block::Item {
            indent: 0,
            number: number.map(Into::into),
            text: text.into(),
        };
        assert_eq!(
            page,
            [
                Block::Heading(1, "A".into()),
                Block::Text("One two.".into()),
                item(Some("1"), "First more"),
                item(Some("2"), "Second"),
                item(None, "dot"),
            ]
        );
    }

    #[test]
    fn tables_and_marks() {
        let page = blocks("| A | B |\n|---|---|\n| `x\\|y` | |\n\n| C |\n");
        assert_eq!(
            page,
            [
                Block::Table(vec![vec!["A".into(), "B".into()], vec!["`x|y`".into(), String::new()]]),
                Block::Table(vec![vec!["C".into()]]),
            ]
        );
        assert_eq!(plain("**a** `b` [c](d) <kbd>x</kbd> *e* [f"), "a b c x e [f");
        assert_eq!(
            spans("see [**it**](/a) 2 * 3"),
            [
                Span::Text {
                    text: "see ".into(),
                    bold: false
                },
                Span::Link {
                    text: "it".into(),
                    to: "/a".into()
                },
                Span::Text {
                    text: " 2 * 3".into(),
                    bold: false
                },
            ]
        );
    }
}
