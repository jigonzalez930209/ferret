//! Rich plugin preview blocks, inline spans and in-preview search highlighting.
use crisol::egui::{self, Color32, RichText};
use ferret_core::trf;
use ferret_plugins::{PreviewBlock, StyledSpan};

use crate::plugin_graph::GraphUi;

/// Starts the line where another page begins, in the text of a document shown as pages.
pub(crate) const PAGE_BREAK: char = '\u{c}';

fn parse_hex_color(hex: &str) -> Option<Color32> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

#[derive(Clone)]
struct RenderSpan {
    text: String,
    color: Color32,
    bold: bool,
    italic: bool,
    code: bool,
    highlight: bool,
    url: Option<String>,
}

fn styled_to_render_spans(spans: &[StyledSpan], default_color: Color32) -> Vec<RenderSpan> {
    let mut out = Vec::with_capacity(spans.len());
    for s in spans {
        let color = s.color.as_deref().and_then(parse_hex_color).unwrap_or(default_color);
        let base = RenderSpan {
            text: s.text.clone(),
            color,
            bold: s.bold,
            italic: s.italic,
            code: false,
            highlight: s.highlight,
            url: s.url.clone(),
        };
        if base.url.is_some() || base.highlight {
            out.push(base);
        } else {
            expand_plugin_inline(&base, &mut out);
        }
    }
    out
}

fn expand_plugin_inline(span: &RenderSpan, out: &mut Vec<RenderSpan>) {
    let mut hl_parts = Vec::new();
    let mut rest = span.text.as_str();
    while let Some(open) = rest.find("==") {
        let before = &rest[..open];
        let after_open = &rest[open + 2..];
        if let Some(close) = after_open.find("==")
            && close > 0
        {
            if !before.is_empty() {
                hl_parts.push(RenderSpan {
                    text: before.to_owned(),
                    ..span.clone()
                });
            }
            hl_parts.push(RenderSpan {
                text: after_open[..close].to_owned(),
                highlight: true,
                ..span.clone()
            });
            rest = &after_open[close + 2..];
        } else {
            break;
        }
    }
    if !rest.is_empty() {
        hl_parts.push(RenderSpan {
            text: rest.to_owned(),
            ..span.clone()
        });
    }
    for part in hl_parts {
        let mut s = part.text.as_str();
        while let Some(pos) = match (s.find("https://"), s.find("http://")) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        } {
            if pos > 0 {
                out.push(RenderSpan {
                    text: s[..pos].to_owned(),
                    ..part.clone()
                });
            }
            let cand = &s[pos..];
            let end = cand.find(char::is_whitespace).unwrap_or(cand.len());
            let raw = &cand[..end];
            let url = raw.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']']);
            if url.len() > "http://".len() {
                out.push(RenderSpan {
                    text: url.to_owned(),
                    url: Some(url.to_owned()),
                    ..part.clone()
                });
                let trail = &raw[url.len()..];
                if !trail.is_empty() {
                    out.push(RenderSpan {
                        text: trail.to_owned(),
                        ..part.clone()
                    });
                }
            } else {
                out.push(RenderSpan {
                    text: raw.to_owned(),
                    ..part.clone()
                });
            }
            s = &cand[end..];
        }
        if !s.is_empty() {
            out.push(RenderSpan {
                text: s.to_owned(),
                ..part.clone()
            });
        }
    }
}

fn highlight_bg(t: &crisol::Theme) -> Color32 {
    if t.background.r() < 128 {
        Color32::from_rgba_unmultiplied(234, 179, 8, 80)
    } else {
        Color32::from_rgba_unmultiplied(255, 224, 102, 120)
    }
}

fn show_inline_spans(ui: &mut egui::Ui, spans: &[RenderSpan], font_size: f32, t: &crisol::Theme) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        paint_inline_spans(ui, spans, font_size, t);
    });
}

fn paint_inline_spans(ui: &mut egui::Ui, spans: &[RenderSpan], font_size: f32, t: &crisol::Theme) {
    let hl_bg = highlight_bg(t);
    let size = crate::fonts::size(ui.ctx(), font_size);
    for span in spans {
        let mut rich = RichText::new(&span.text).size(size);
        if span.code {
            rich = rich.font(crate::fonts::monospace(ui.ctx(), (font_size - 0.5).max(10.0)));
        }
        if span.bold {
            rich = rich.strong();
        }
        if span.italic {
            rich = rich.italics();
        }
        if span.highlight {
            rich = rich.background_color(hl_bg);
        }
        if let Some(url) = &span.url {
            rich = rich.color(t.link);
            ui.add(egui::Hyperlink::from_label_and_url(rich, url))
                .on_hover_text(url);
        } else {
            rich = rich.color(span.color);
            ui.add(egui::Label::new(rich).selectable(true));
        }
    }
}

fn append_styled_spans(
    job: &mut egui::text::LayoutJob,
    spans: &[StyledSpan],
    font: egui::FontId,
    default_color: Color32,
) {
    for span in spans {
        let color = span.color.as_deref().and_then(parse_hex_color).unwrap_or(default_color);
        let mut format = egui::TextFormat::simple(font.clone(), color);
        format.italics = span.italic;
        if span.bold {
            format.color = color;
        }
        job.append(&span.text, 0.0, format);
    }
}

pub(crate) fn show_plugin_blocks(
    ui: &mut egui::Ui,
    blocks: &[PreviewBlock],
    t: &crisol::Theme,
    mut find: Option<&mut PluginFind<'_>>,
    mut graph: Option<&mut GraphUi<'_>>,
) {
    let text_color = t.text;
    let muted = t.text_muted;
    for (idx, block) in blocks.iter().enumerate() {
        let top = ui.cursor().top();
        if let Some(graph) = &mut graph
            && graph.go == Some(idx)
        {
            graph.go = None;
            crate::picture::go_to(ui, top);
        }
        match block {
            PreviewBlock::Heading { level, text } => {
                let size = match level {
                    1 => 20.0,
                    2 => 17.0,
                    _ => 15.0,
                };
                ui.label(RichText::new(text).strong().size(crate::fonts::size(ui.ctx(), size)));
                if *level == 1 {
                    ui.separator();
                }
            }
            PreviewBlock::Paragraph { spans } => {
                let render = styled_to_render_spans(spans, text_color);
                show_inline_spans(ui, &render, 13.0, t);
            }
            PreviewBlock::Code { language, lines } => {
                egui::Frame::new()
                    .fill(t.surface)
                    .stroke(egui::Stroke::new(1.0, t.border))
                    .corner_radius(6.0)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        if let Some(lang) = language {
                            ui.label(
                                RichText::new(lang)
                                    .size(crate::fonts::size(ui.ctx(), 11.0))
                                    .color(muted),
                            );
                            ui.add_space(2.0);
                        }
                        let mut job = egui::text::LayoutJob::default();
                        let font = crate::fonts::monospace(ui.ctx(), 12.0);
                        let num_width = lines.len().max(1).to_string().len();
                        for (i, line) in lines.iter().enumerate() {
                            if i > 0 {
                                job.append("\n", 0.0, egui::TextFormat::simple(font.clone(), muted));
                            }
                            let gutter = format!("{:>width$}  ", i + 1, width = num_width);
                            job.append(&gutter, 0.0, egui::TextFormat::simple(font.clone(), muted));
                            append_styled_spans(&mut job, line, font.clone(), text_color);
                        }
                        egui::ScrollArea::horizontal()
                            .id_salt(("plugin-code-scroll", idx))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(job)
                                        .wrap_mode(egui::TextWrapMode::Extend)
                                        .selectable(true),
                                );
                            });
                    });
            }
            PreviewBlock::Table { title, headers, rows } => {
                if let Some(title) = title {
                    ui.label(RichText::new(title).strong());
                }
                egui::ScrollArea::horizontal()
                    .id_salt(("plugin-table-scroll", idx))
                    .show(ui, |ui| {
                        egui::Grid::new(("plugin-table", idx))
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                if !headers.is_empty() {
                                    for h in headers {
                                        ui.label(RichText::new(h).strong());
                                    }
                                    ui.end_row();
                                }
                                for row in rows {
                                    for cell in row {
                                        ui.label(cell);
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            }
            PreviewBlock::Slide {
                number,
                title,
                lines,
                notes,
            } => {
                egui::Frame::new()
                    .fill(t.surface)
                    .stroke(egui::Stroke::new(1.0, t.border))
                    .corner_radius(6.0)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        let heading = match title {
                            Some(title) if !title.is_empty() => {
                                trf!("Slide {number}: {title}", number = number, title = title)
                            }
                            _ => trf!("Slide {number}", number = number),
                        };
                        ui.label(RichText::new(heading).strong());
                        for line in lines {
                            ui.label(format!("• {line}"));
                        }
                        if let Some(notes) = notes
                            && !notes.is_empty()
                        {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(notes)
                                    .italics()
                                    .size(crate::fonts::size(ui.ctx(), 11.0))
                                    .color(muted),
                            );
                        }
                    });
            }
            PreviewBlock::Quote { text } => {
                let resp = ui.horizontal_wrapped(|ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(text).italics().color(muted));
                });
                let bar = egui::Rect::from_min_max(
                    resp.response.rect.min,
                    egui::pos2(resp.response.rect.min.x + 3.0, resp.response.rect.max.y),
                );
                ui.painter().rect_filled(bar, 1.5, t.accent);
            }
            PreviewBlock::Item {
                ordered,
                index,
                checked,
                spans,
                depth,
            } => {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(f32::from((*depth).min(8)) * 14.0);
                    let prefix = match checked {
                        Some(true) => "☑ ".to_string(),
                        Some(false) => "☐ ".to_string(),
                        None if *ordered => format!("{}. ", index.unwrap_or(1)),
                        None => "• ".to_string(),
                    };
                    ui.label(prefix);
                    let render = styled_to_render_spans(spans, text_color);
                    paint_inline_spans(ui, &render, 13.0, t);
                });
            }
            PreviewBlock::Rule => {
                ui.separator();
            }
            PreviewBlock::Picture { frame, text } => {
                let picture = graph.as_ref().and_then(|g| g.pictures?.get(frame));
                if let Some(picture) = picture {
                    let size = picture.resolution_vec2();
                    // As it is, or smaller to fit.
                    let zoom = (ui.available_width() / size.x.max(1.0)).min(1.0);
                    let image = egui::Image::new((picture.id(), size * zoom)).alt_text(text);
                    ui.add(image);
                } else if !text.is_empty() {
                    ui.label(RichText::new(text).italics().color(muted));
                }
            }
            PreviewBlock::Choices { items } => {
                if let Some(graph) = &mut graph {
                    graph.choices(ui, items, t);
                }
            }
            PreviewBlock::Graph { headers, rows } => {
                if let Some(graph) = &mut graph {
                    graph.show(ui, headers, rows, t);
                }
            }
            PreviewBlock::Datagrid {
                id,
                columns,
                rows,
                sort,
                filter,
            } => {
                if let Some(graph) = &mut graph {
                    let grid = crate::data_grid::Grid {
                        id,
                        columns,
                        rows: *rows,
                        sort: *sort,
                        filter: *filter,
                    };
                    graph.grid(ui, &grid, t);
                }
            }
        }
        if let Some(find) = &mut find {
            let bottom = ui.cursor().top() - ui.spacing().item_spacing.y;
            let rect = egui::Rect::from_x_y_ranges(ui.min_rect().x_range(), top..=bottom.max(top));
            find.mark(ui, idx, rect, t.warning);
        }
        ui.add_space(4.0);
    }
}

/// The text of a plugin preview, line by line, with the block each line is in.
pub(super) fn plugin_lines(text: &str, blocks: &[PreviewBlock]) -> Vec<(usize, String)> {
    if !text.is_empty() {
        return text.lines().map(|l| (0, l.to_owned())).collect();
    }
    let joined = |spans: &[StyledSpan]| spans.iter().map(|s| s.text.as_str()).collect::<String>();
    let mut lines = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        let mut push = |line: String| lines.push((i, line));
        match block {
            PreviewBlock::Heading { text, .. } | PreviewBlock::Quote { text } | PreviewBlock::Picture { text, .. } => {
                push(text.clone())
            }
            PreviewBlock::Paragraph { spans } | PreviewBlock::Item { spans, .. } => push(joined(spans)),
            PreviewBlock::Code { lines, .. } => lines.iter().for_each(|l| push(joined(l))),
            PreviewBlock::Table { headers, rows, .. } => {
                if !headers.is_empty() {
                    push(headers.join("\t"));
                }
                rows.iter().for_each(|r| push(r.join("\t")));
            }
            PreviewBlock::Slide { title, lines, .. } => {
                title.iter().chain(lines).for_each(|l| push(l.clone()));
            }
            PreviewBlock::Choices { items } => items.iter().for_each(|i| push(format!("{}\t{}", i.title, i.detail))),
            PreviewBlock::Rule => push("---".into()),
            PreviewBlock::Datagrid { columns, .. } => {
                push(columns.iter().map(|c| c.title.as_str()).collect::<Vec<_>>().join("\t"));
            }
            PreviewBlock::Graph { rows, .. } => rows.iter().for_each(|r| {
                let names = r.badges.iter().map(|b| b.text.as_str());
                let cells = r.columns.iter().map(String::as_str);
                push(
                    names
                        .chain([r.text.as_str()])
                        .chain(cells)
                        .collect::<Vec<_>>()
                        .join("\t"),
                );
            }),
        }
    }
    lines
}

pub(super) fn plugin_matches(lines: &[(usize, String)], needle: &str) -> Vec<usize> {
    let needle = needle.to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    (0..lines.len())
        .filter(|i| lines[*i].1.to_lowercase().contains(&needle))
        .collect()
}

/// Search matches to mark in a plugin preview.
pub(crate) struct PluginFind<'a> {
    pub(super) lines: &'a [(usize, String)],
    pub(super) found: &'a [usize],
    pub(super) current: Option<usize>,
    pub(super) scroll_to: &'a mut Option<usize>,
}

impl PluginFind<'_> {
    /// Marks the matches of block `index`, drawn in `rect`. Its lines share the height.
    pub(super) fn mark(&mut self, ui: &egui::Ui, index: usize, rect: egui::Rect, color: Color32) {
        let first = self.lines.partition_point(|(b, _)| *b < index);
        let count = self.lines.partition_point(|(b, _)| *b <= index) - first;
        let height = rect.height() / count.max(1) as f32;
        let from = self.found.partition_point(|l| *l < first);
        for line in self.found[from..].iter().take_while(|l| **l < first + count) {
            let top = rect.top() + (line - first) as f32 * height;
            let strip = egui::Rect::from_min_size(egui::pos2(rect.left(), top), egui::vec2(rect.width(), height));
            let strength = if self.current == Some(*line) { 0.35 } else { 0.14 };
            ui.painter().rect_filled(strip, 2.0, color.gamma_multiply(strength));
            if *self.scroll_to == Some(*line) {
                let target = egui::Rect::from_min_size(strip.left_top(), egui::vec2(1.0, height));
                ui.scroll_to_rect(target, Some(egui::Align::Center));
                *self.scroll_to = None;
            }
        }
    }
}
