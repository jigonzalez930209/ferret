//! Previewer tools: line numbers and in-preview search for text, a hex viewer with
//! jump-to-offset, checksums with verification, "copy as Markdown", and the diff
//! window for two selected files (Alt+D).
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, RichText};
use crisol::theme;
use ferret_core::diff::{self, Diff, LineKind};
use ferret_core::preview::Span;
use ferret_core::props::{self, HashAlgo};
use ferret_core::worker::{self, Job};

use crate::app::App;

/// Bytes shown by the hex viewer at a time.
pub const HEX_PAGE: u64 = 4096;

#[derive(Default)]
pub struct PreviewTools {
    /// The pointer is over the previewer (Ctrl+F searches the preview).
    pub hovered: bool,
    /// The search box (None = closed).
    pub search: Option<String>,
    /// Current match, an index into the matches.
    pub search_index: usize,
    /// Query of the last jump: typing jumps to the first match once, then the user may scroll.
    last_query: String,
    /// Scroll the text so this line is visible (set when moving between matches).
    pub scroll_to_line: Option<usize>,
    pub hex_offset: u64,
    pub hex_input: String,
    /// Bytes of the hex page and where they were read from.
    hex_cache: Option<(PathBuf, u64, Vec<u8>)>,
    pub hash_job: Option<Job<(HashAlgo, Result<String, String>)>>,
    /// Computed checksums for `hash_path`.
    pub hashes: Vec<(HashAlgo, String)>,
    pub hash_path: Option<PathBuf>,
    pub verify: String,
    pub diff: Option<DiffWindow>,
}

pub struct DiffWindow {
    pub old: PathBuf,
    pub new: PathBuf,
    pub result: Result<Diff, String>,
    pub side_by_side: bool,
}

impl PreviewTools {
    /// A new file is shown: tools that belong to the old one are reset.
    pub fn reset_for(&mut self, path: Option<&Path>) {
        self.search_index = 0;
        self.scroll_to_line = None;
        self.hex_offset = 0;
        self.hex_input.clear();
        self.hex_cache = None;
        if self.hash_path.as_deref() != path {
            self.hashes.clear();
            self.hash_job = None;
            self.hash_path = None;
            self.verify.clear();
        }
    }
}

/// Line indices that contain `needle` (case-insensitive).
pub fn matches(lines: &[Vec<Span>], needle: &str) -> Vec<usize> {
    if needle.is_empty() {
        return Vec::new();
    }
    let needle = needle.to_lowercase();
    lines
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            l.iter()
                .map(|s| s.text.as_str())
                .collect::<String>()
                .to_lowercase()
                .contains(&needle)
        })
        .map(|(i, _)| i)
        .collect()
}

/// The search row: field, n of m, previous / next. Returns the match line to show.
pub fn search_bar(ui: &mut egui::Ui, icons: &mut crisol::Icons, tools: &mut PreviewTools, found: &[usize]) {
    let t = theme::current(ui.ctx());
    let Some(query) = &mut tools.search else { return };
    let mut close = false;
    ui.horizontal(|ui| {
        let r = ui.add(
            crate::fonts::field(query)
                .hint_text(tr("Find in preview"))
                .desired_width(ui.available_width() - 110.0),
        );
        if !r.has_focus() && query.is_empty() {
            r.request_focus();
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let shift = ui.input(|i| i.modifiers.shift);
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        let label = if found.is_empty() {
            if query.is_empty() { String::new() } else { "0/0".into() }
        } else {
            format!("{}/{}", tools.search_index.min(found.len() - 1) + 1, found.len())
        };
        ui.label(
            RichText::new(label)
                .color(t.text_muted)
                .size(crate::fonts::size(ui.ctx(), 11.0)),
        );
        let mut step = 0i64;
        ui.spacing_mut().item_spacing.x = 2.0;
        if IconButton::new("chevron-left", tr("Previous match (Shift+Enter)"))
            .size(IconButtonSize::Small)
            .show(ui, icons)
            .clicked()
            || (enter && shift)
        {
            step = -1;
        }
        if IconButton::new("chevron-right", tr("Next match (Enter)"))
            .size(IconButtonSize::Small)
            .show(ui, icons)
            .clicked()
            || (enter && !shift)
        {
            step = 1;
        }
        if enter {
            r.request_focus();
        }
        if !found.is_empty() {
            let n = found.len() as i64;
            let base = if *query == tools.last_query {
                tools.search_index.min(found.len() - 1)
            } else {
                0
            };
            let i = (base as i64 + step).rem_euclid(n) as usize;
            if step != 0 || *query != tools.last_query {
                tools.last_query.clone_from(query);
                tools.search_index = i;
                tools.scroll_to_line = found.get(i).copied();
            }
        }
    });
    if close {
        tools.search = None;
        tools.scroll_to_line = None;
    }
}

/// Text with a line-number gutter; lines matching the search are highlighted, the
/// current one more strongly. Returns true when "Load more" was clicked.
pub fn text_body(
    ui: &mut egui::Ui,
    language: &str,
    lines: &[Vec<Span>],
    truncated: bool,
    search: Option<&str>,
    current: Option<usize>,
    scroll_to: &mut Option<usize>,
) -> bool {
    let t = theme::current(ui.ctx());
    ui.label(
        RichText::new(language)
            .size(crate::fonts::size(ui.ctx(), 11.0))
            .color(t.text_muted),
    );
    let font = crate::fonts::monospace(ui.ctx(), 12.0);
    let digits = lines.len().max(1).to_string().len();
    let needle = search.filter(|s| !s.is_empty()).map(str::to_lowercase);
    let row_h = ui.fonts_mut(|f| f.row_height(&font));
    for (i, line) in lines.iter().enumerate() {
        let mut job = egui::text::LayoutJob::default();
        job.append(
            &format!("{:>digits$}  ", i + 1),
            0.0,
            egui::TextFormat::simple(font.clone(), t.text_muted.gamma_multiply(0.7)),
        );
        let plain: String = line.iter().map(|s| s.text.as_str()).collect();
        let hit = needle.as_ref().is_some_and(|n| plain.to_lowercase().contains(n));
        let background = match (hit, current == Some(i)) {
            (true, true) => t.warning.gamma_multiply(0.45),
            (true, false) => t.warning.gamma_multiply(0.18),
            _ => Color32::TRANSPARENT,
        };
        for span in line {
            let mut format = egui::TextFormat::simple(
                font.clone(),
                Color32::from_rgb(span.color[0], span.color[1], span.color[2]),
            );
            format.italics = span.italic;
            format.background = background;
            job.append(&span.text, 0.0, format);
        }
        let r = ui.add(
            egui::Label::new(job)
                .wrap_mode(egui::TextWrapMode::Extend)
                .selectable(true),
        );
        if *scroll_to == Some(i) {
            // Vertical only: a wide line must not scroll the gutter out of view.
            let target = egui::Rect::from_min_size(r.rect.left_top(), egui::vec2(1.0, row_h));
            ui.scroll_to_rect(target, Some(egui::Align::Center));
            *scroll_to = None;
        }
    }
    let mut more = false;
    if truncated {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr("Only the start is shown."))
                    .color(t.text_muted)
                    .size(crate::fonts::size(ui.ctx(), 11.0)),
            );
            more = Button::new(tr("Load more"))
                .size(Size::Sm)
                .variant(ButtonVariant::Secondary)
                .show(ui)
                .clicked();
        });
    }
    more
}

/// Hex rows for `size` bytes of `path`, a page at a time, with a jump field.
pub fn hex_view(ui: &mut egui::Ui, icons: &mut crisol::Icons, tools: &mut PreviewTools, path: &Path, size: u64) {
    let t = theme::current(ui.ctx());
    let last_page = size.saturating_sub(1) / HEX_PAGE * HEX_PAGE;
    ui.horizontal(|ui| {
        ui.label(RichText::new(trf!("Binary · {size}", size = ferret_core::format::size(size))).color(t.text_muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if IconButton::new("chevron-right", tr("Next page"))
                .size(IconButtonSize::Small)
                .show(ui, icons)
                .clicked()
            {
                tools.hex_offset = (tools.hex_offset + HEX_PAGE).min(last_page);
            }
            if IconButton::new("chevron-left", tr("Previous page"))
                .size(IconButtonSize::Small)
                .show(ui, icons)
                .clicked()
            {
                tools.hex_offset = tools.hex_offset.saturating_sub(HEX_PAGE);
            }
            let r = ui.add(
                crate::fonts::field(&mut tools.hex_input)
                    .hint_text(tr("offset (0x1f00)"))
                    .desired_width(110.0),
            );
            if r.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && let Some(off) = parse_offset(&tools.hex_input)
            {
                tools.hex_offset = (off / 16 * 16).min(size.saturating_sub(1) / 16 * 16);
            }
        });
    });
    let fresh = tools
        .hex_cache
        .as_ref()
        .is_some_and(|(p, o, _)| p == path && *o == tools.hex_offset);
    if !fresh {
        let mut buf = Vec::new();
        if let Ok(mut f) = std::fs::File::open(path)
            && f.seek(SeekFrom::Start(tools.hex_offset)).is_ok()
        {
            let _ = f.take(HEX_PAGE).read_to_end(&mut buf);
        }
        tools.hex_cache = Some((path.to_path_buf(), tools.hex_offset, buf));
    }
    if let Some((_, offset, bytes)) = &tools.hex_cache {
        ui.add(
            egui::Label::new(RichText::new(hex_dump_at(bytes, *offset)).font(crate::fonts::monospace(ui.ctx(), 11.0)))
                .wrap_mode(egui::TextWrapMode::Extend),
        );
    }
}

/// `0x1F00`, `1f00h`, `7936`.
pub fn parse_offset(s: &str) -> Option<u64> {
    let s = s.trim().replace(['_', ' '], "");
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else if let Some(hex) = s.strip_suffix('h') {
        u64::from_str_radix(hex, 16).ok()
    } else {
        s.parse().ok()
    }
}

pub fn hex_dump_at(bytes: &[u8], base: u64) -> String {
    bytes
        .chunks(16)
        .enumerate()
        .map(|(i, row)| {
            let hex: Vec<String> = row.iter().map(|b| format!("{b:02x}")).collect();
            let ascii: String = row
                .iter()
                .map(|&b| if b.is_ascii_graphic() { b as char } else { '.' })
                .collect();
            format!("{:08x}  {:<47}  {ascii}", base + i as u64 * 16, hex.join(" "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Text as a fenced Markdown code block.
pub fn as_markdown(language: &str, text: &str) -> String {
    let tag = match language.to_ascii_lowercase().as_str() {
        "plain text" => String::new(),
        "rust" => "rust".into(),
        "python" => "python".into(),
        "javascript" | "javascript (babel)" => "js".into(),
        "typescript" => "ts".into(),
        other => other.split_whitespace().next().unwrap_or("").to_owned(),
    };
    let fence = if text.contains("```") { "````" } else { "```" };
    format!("{fence}{tag}\n{text}\n{fence}\n")
}

impl App {
    /// Checksums row for the previewed file: compute, copy, verify against a pasted hash.
    pub fn ui_checksums(&mut self, ui: &mut egui::Ui, path: &Path) {
        let t = theme::current(ui.ctx());
        let tools = &mut self.preview_tools;
        if let Some(job) = &tools.hash_job {
            for (algo, r) in job.drain() {
                match r {
                    Ok(h) => tools.hashes.push((algo, h)),
                    Err(e) => {
                        // An empty hash marks a failure, so the row stops waiting.
                        tools.hashes.push((algo, String::new()));
                        self.toasts.error(format!("{}: {e}", algo.label()));
                    }
                }
            }
            if tools.hashes.len() >= 2 {
                tools.hash_job = None;
            }
        }
        if tools.hash_path.as_deref() != Some(path) {
            ui.horizontal(|ui| {
                if Button::new(tr("Checksums"))
                    .size(Size::Sm)
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    tools.hash_path = Some(path.to_path_buf());
                    tools.hashes.clear();
                    let p = path.to_path_buf();
                    tools.hash_job = Some(worker::spawn("hash", self.waker.clone(), move |out, cancel| {
                        for algo in [HashAlgo::Sha256, HashAlgo::Blake3] {
                            out.send((
                                algo,
                                props::hash_file(&p, algo, cancel, |_| {}).map_err(|e| e.to_string()),
                            ));
                        }
                    }));
                }
            });
            return;
        }
        if tools.hashes.len() < 2 {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr("Computing checksums…")).color(t.text_muted));
            });
            return;
        }
        let verify = tools.verify.trim().to_ascii_lowercase();
        for (algo, hash) in tools.hashes.iter().filter(|(_, h)| h.is_ascii() && h.len() > 20) {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(algo.label())
                        .color(t.text_muted)
                        .size(crate::fonts::size(ui.ctx(), 11.0)),
                );
                let short = format!(
                    "{}…{}",
                    &hash[..12.min(hash.len())],
                    &hash[hash.len().saturating_sub(8)..]
                );
                let matched = !verify.is_empty() && verify == *hash;
                let color = if matched { t.success } else { t.text };
                ui.label(
                    RichText::new(short)
                        .font(crate::fonts::monospace(ui.ctx(), 11.0))
                        .color(color),
                )
                .on_hover_text(hash);
                if IconButton::new("copy", tr("Copy checksum"))
                    .size(IconButtonSize::Small)
                    .show(ui, &mut self.icons)
                    .clicked()
                {
                    ui.ctx().copy_text(hash.clone());
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(
                crate::fonts::field(&mut tools.verify)
                    .hint_text(tr("Paste a checksum to verify"))
                    .desired_width(ui.available_width() - 70.0),
            );
            if !verify.is_empty() {
                let ok = tools.hashes.iter().any(|(_, h)| *h == verify);
                ui.label(
                    RichText::new(if ok { tr("Match") } else { tr("No match") }).color(if ok {
                        t.success
                    } else {
                        t.danger
                    }),
                );
            }
        });
    }

    /// Opens the diff of the two selected files.
    pub fn open_diff(&mut self) {
        let paths = self.tab().selected_paths();
        let [first, second] = paths.as_slice() else {
            self.toasts.info(tr("Select exactly two files to compare"));
            return;
        };
        // The older file is the "before" side.
        let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let (a, b) = if modified(second) < modified(first) {
            (second, first)
        } else {
            (first, second)
        };
        if a.is_dir() || b.is_dir() {
            self.toasts.info(tr("Select two files (not folders) to compare"));
            return;
        }
        self.preview_tools.diff = Some(DiffWindow {
            old: a.clone(),
            new: b.clone(),
            result: diff::files(a, b, 3),
            side_by_side: false,
        });
    }

    pub fn ui_diff(&mut self, ctx: &egui::Context) {
        let Some(w) = &mut self.preview_tools.diff else { return };
        let t = theme::current(ctx);
        let mut open = true;
        let name = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let title = format!("{}  vs  {}", name(&w.old), name(&w.new));
        crate::floating::show(
            ctx,
            egui::Id::unique("ferret-diff"),
            &title,
            &mut open,
            |w| w.default_size([880.0, 560.0]).resizable(true),
            |ui| {
                let mono = crate::fonts::monospace(ui.ctx(), 12.0);
                match &w.result {
                    Err(e) => {
                        ui.label(RichText::new(e).color(t.danger));
                    }
                    Ok(d) if d.identical() => {
                        ui.label(RichText::new(tr("The files are identical.")).color(t.success));
                    }
                    Ok(d) => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("+{}", d.added)).color(t.success).strong());
                            ui.label(RichText::new(format!("-{}", d.removed)).color(t.danger).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.selectable_value(&mut w.side_by_side, true, tr("Side by side"));
                                ui.selectable_value(&mut w.side_by_side, false, tr("Unified"));
                            });
                        });
                        ui.separator();
                        let added_bg = t.success.gamma_multiply(0.14);
                        let removed_bg = t.danger.gamma_multiply(0.14);
                        let line_job = |line: &diff::DiffLine, strong: Color32| {
                            let mut job = egui::text::LayoutJob::default();
                            let bg = match line.kind {
                                LineKind::Added => added_bg,
                                LineKind::Removed => removed_bg,
                                LineKind::Same => Color32::TRANSPARENT,
                            };
                            for (changed, text) in &line.parts {
                                let mut f = egui::TextFormat::simple(mono.clone(), t.text);
                                f.background = if *changed { strong } else { bg };
                                job.append(text, 0.0, f);
                            }
                            job
                        };
                        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                            for (h, hunk) in d.hunks.iter().enumerate() {
                                if h > 0 {
                                    ui.label(RichText::new("⋯").color(t.text_muted));
                                }
                                if w.side_by_side {
                                    side_by_side(ui, hunk, &mono, &t, &line_job);
                                } else {
                                    for line in hunk {
                                        ui.horizontal(|ui| {
                                            let (sign, color, strong) = match line.kind {
                                                LineKind::Added => ("+", t.success, t.success.gamma_multiply(0.4)),
                                                LineKind::Removed => ("-", t.danger, t.danger.gamma_multiply(0.4)),
                                                LineKind::Same => (" ", t.text_muted, Color32::TRANSPARENT),
                                            };
                                            let nums = format!(
                                                "{:>5} {:>5} {sign}",
                                                line.old_no.map(|n| n.to_string()).unwrap_or_default(),
                                                line.new_no.map(|n| n.to_string()).unwrap_or_default()
                                            );
                                            ui.label(RichText::new(nums).font(mono.clone()).color(color));
                                            ui.add(
                                                egui::Label::new(line_job(line, strong))
                                                    .wrap_mode(egui::TextWrapMode::Extend),
                                            );
                                        });
                                    }
                                }
                            }
                        });
                    }
                }
            },
        );
        if !open {
            self.preview_tools.diff = None;
        }
    }
}

fn side_by_side(
    ui: &mut egui::Ui,
    hunk: &[diff::DiffLine],
    mono: &egui::FontId,
    t: &theme::Theme,
    line_job: &dyn Fn(&diff::DiffLine, Color32) -> egui::text::LayoutJob,
) {
    // Pair removed and added runs row by row; unchanged lines show on both sides.
    let mut rows: Vec<(Option<&diff::DiffLine>, Option<&diff::DiffLine>)> = Vec::new();
    let mut i = 0;
    while i < hunk.len() {
        match hunk[i].kind {
            LineKind::Same => {
                rows.push((Some(&hunk[i]), Some(&hunk[i])));
                i += 1;
            }
            _ => {
                let removed: Vec<_> = hunk[i..].iter().take_while(|l| l.kind == LineKind::Removed).collect();
                let after = i + removed.len();
                let added: Vec<_> = hunk[after..].iter().take_while(|l| l.kind == LineKind::Added).collect();
                for k in 0..removed.len().max(added.len()) {
                    rows.push((removed.get(k).copied(), added.get(k).copied()));
                }
                i = after + added.len();
            }
        }
    }
    egui::Grid::new(ui.next_auto_id())
        .num_columns(4)
        .spacing([6.0, 0.0])
        .show(ui, |ui| {
            for (l, r) in rows {
                for (side, number) in [(l, l.and_then(|x| x.old_no)), (r, r.and_then(|x| x.new_no))] {
                    ui.label(
                        RichText::new(number.map(|n| n.to_string()).unwrap_or_default())
                            .font(mono.clone())
                            .color(t.text_muted),
                    );
                    match side {
                        Some(line) => {
                            let strong = match line.kind {
                                LineKind::Added => t.success.gamma_multiply(0.4),
                                LineKind::Removed => t.danger.gamma_multiply(0.4),
                                LineKind::Same => Color32::TRANSPARENT,
                            };
                            ui.add(egui::Label::new(line_job(line, strong)).wrap_mode(egui::TextWrapMode::Extend));
                        }
                        None => {
                            ui.label("");
                        }
                    }
                }
                ui.end_row();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_and_fences() {
        assert_eq!(parse_offset("0x1F00"), Some(0x1f00));
        assert_eq!(parse_offset("1f00h"), Some(0x1f00));
        assert_eq!(parse_offset("7936"), Some(7936));
        assert_eq!(parse_offset("zz"), None);
        assert_eq!(as_markdown("Rust", "fn a() {}"), "```rust\nfn a() {}\n```\n");
        assert!(hex_dump_at(&[0x41; 17], 0x100).starts_with("00000100  41 41"));
    }
}
