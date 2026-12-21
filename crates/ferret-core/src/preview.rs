//! Preview loading. Everything here blocks and must run on a worker thread.
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use syntect::easy::HighlightLines;
use syntect::highlighting::{Theme, ThemeSet};
use syntect::parsing::SyntaxSet;

use crate::error::{Error, Result};
use crate::worker::Cancel;

/// Bytes read for a text preview.
pub const TEXT_LIMIT: usize = 256 * 1024;
/// Lines highlighted for a text preview.
pub const LINE_LIMIT: usize = 2000;
/// Images larger than this are not decoded for preview.
pub const IMAGE_FILE_LIMIT: u64 = 80 * 1024 * 1024;

/// A run of text with an sRGB color.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub color: [u8; 3],
    pub bold: bool,
    pub italic: bool,
}

/// An inline run of formatted Markdown text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MdSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub highlight: bool,
    pub url: Option<String>,
}

impl MdSpan {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdBlock {
    Heading(u8, Vec<MdSpan>),
    Paragraph(Vec<MdSpan>),
    Code(String),
    Item(u8, Vec<MdSpan>),
    Quote(Vec<MdSpan>),
    Rule,
}

impl MdBlock {
    pub fn plain_text(&self) -> String {
        match self {
            Self::Heading(_, spans) | Self::Paragraph(spans) | Self::Item(_, spans) | Self::Quote(spans) => {
                spans.iter().map(|s| s.text.as_str()).collect()
            }
            Self::Code(text) => text.clone(),
            Self::Rule => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub source_width: u32,
    pub source_height: u32,
}

/// One entry inside a folder preview (folders first, then files).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub items: Option<u64>,
}

#[derive(Clone, Debug)]
pub enum Preview {
    Text {
        language: String,
        lines: Vec<Vec<Span>>,
        truncated: bool,
    },
    Markdown(Vec<MdBlock>),
    Image(Image),
    /// No visual preview: the first bytes as a hex dump.
    Binary {
        head: String,
        /// File size, for the hex viewer.
        size: u64,
    },
    Folder {
        items: u64,
        entries: Vec<FolderEntry>,
    },
    /// An audio file: its details are shown instead of its bytes.
    Audio,
}

fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme(dark: bool) -> Option<&'static Theme> {
    static SET: OnceLock<ThemeSet> = OnceLock::new();
    let set = SET.get_or_init(ThemeSet::load_defaults);
    set.themes
        .get(if dark { "base16-ocean.dark" } else { "InspiredGitHub" })
}

const IMAGE_EXT: [&str; 9] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff"];

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

/// Loads the preview of `path`. `dark` picks the highlighting theme.
/// How much of a text file to read, and whether to show Markdown / HTML as source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadOptions {
    pub text_limit: usize,
    pub source: bool,
}

impl Default for LoadOptions {
    fn default() -> Self {
        Self {
            text_limit: TEXT_LIMIT,
            source: false,
        }
    }
}

pub fn load(path: &Path, dark: bool, max_image: u32, cancel: &Cancel) -> Result<Preview> {
    load_with(path, dark, max_image, LoadOptions::default(), cancel)
}

/// Whether the file has a rendered view and a source view (Markdown, HTML).
pub fn has_source_view(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "md" | "markdown" | "html" | "htm" | "xhtml")
}

pub fn load_with(path: &Path, dark: bool, max_image: u32, opts: LoadOptions, cancel: &Cancel) -> Result<Preview> {
    let meta = fs::metadata(path).map_err(|e| Error::io(path, e))?;
    if meta.is_dir() {
        let read = fs::read_dir(path).map_err(|e| Error::io(path, e))?;
        let mut entries = Vec::new();
        let mut items = 0u64;
        for item in read.flatten() {
            items += 1;
            let child_path = item.path();
            let name = item.file_name().to_string_lossy().into_owned();
            let lmeta = fs::symlink_metadata(&child_path).ok();
            let is_symlink = lmeta.as_ref().is_some_and(|m| m.file_type().is_symlink());
            let cmeta = if is_symlink {
                fs::metadata(&child_path).ok()
            } else {
                lmeta
            };
            let is_dir = cmeta.as_ref().is_some_and(fs::Metadata::is_dir);
            let size = if is_dir {
                0
            } else {
                cmeta.as_ref().map_or(0, fs::Metadata::len)
            };
            let child_items = if is_dir {
                fs::read_dir(&child_path).ok().map(|r| r.count() as u64)
            } else {
                None
            };
            entries.push(FolderEntry {
                name,
                path: child_path,
                is_dir,
                is_symlink,
                size,
                items: child_items,
            });
        }
        entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| crate::entry::natural_cmp(&a.name, &b.name))
        });
        entries.truncate(100);
        return Ok(Preview::Folder { items, entries });
    }
    if !meta.is_file() {
        return Err(Error::Invalid("special file cannot be previewed".into()));
    }
    // An archive previews as the list of what is inside (top level).
    if crate::archive::detect(path).is_some()
        && let Ok(list) = crate::archive::list(path, None)
    {
        let mut entries: Vec<FolderEntry> = crate::archive::children(&list, "")
            .into_iter()
            .map(|e| FolderEntry {
                items: e.is_dir.then(|| crate::archive::children(&list, &e.path).len() as u64),
                name: e.name().to_owned(),
                // Opening an entry from here opens the archive itself.
                path: path.to_path_buf(),
                is_dir: e.is_dir,
                is_symlink: false,
                size: e.size,
            })
            .collect();
        entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| crate::entry::natural_cmp(&a.name, &b.name))
        });
        let items = entries.len() as u64;
        entries.truncate(100);
        return Ok(Preview::Folder { items, entries });
    }
    if is_image(path) {
        if meta.len() > IMAGE_FILE_LIMIT {
            return Err(Error::Invalid("image too large to preview".into()));
        }
        return thumbnail(path, max_image).map(Preview::Image);
    }
    if crate::media::is_audio(path) {
        return Ok(Preview::Audio);
    }
    if crate::media::is_video(path) || crate::media::is_ffmpeg_image(path) {
        return crate::media::ffmpeg_frame(path, max_image)
            .map(Preview::Image)
            .map_err(Error::Invalid);
    }
    let mut file = fs::File::open(path).map_err(|e| Error::io(path, e))?;
    let limit = opts.text_limit.max(4096);
    let mut bytes = Vec::with_capacity(limit.min(meta.len() as usize));
    (&mut file)
        .take(limit as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| Error::io(path, e))?;
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let truncated = meta.len() as usize > bytes.len();
    if looks_binary(&bytes) {
        return Ok(Preview::Binary {
            head: hex_dump(bytes.get(..256).unwrap_or(&bytes)),
            size: meta.len(),
        });
    }
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if truncated {
        // Drop a partial last line (and a possibly split UTF-8 char).
        if let Some(cut) = text.rfind('\n') {
            text.truncate(cut + 1);
        }
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !opts.source {
        if ext == "md" || ext == "markdown" {
            return Ok(Preview::Markdown(markdown(&text)));
        }
        if matches!(ext.as_str(), "html" | "htm" | "xhtml") {
            return Ok(Preview::Markdown(crate::documents::html_blocks(&text)));
        }
    }
    let line_limit = LINE_LIMIT.saturating_mul(limit / TEXT_LIMIT).max(LINE_LIMIT);
    highlight(path, &text, dark, truncated, line_limit, cancel)
}

fn looks_binary(bytes: &[u8]) -> bool {
    let head = bytes.get(..8192).unwrap_or(bytes);
    head.contains(&0)
        || std::str::from_utf8(head).is_err() && String::from_utf8_lossy(head).matches('\u{FFFD}').count() > 8
}

pub fn hex_dump(bytes: &[u8]) -> String {
    bytes
        .chunks(16)
        .enumerate()
        .map(|(i, row)| {
            let hex: Vec<String> = row.iter().map(|b| format!("{b:02x}")).collect();
            let ascii: String = row
                .iter()
                .map(|&b| if b.is_ascii_graphic() { b as char } else { '.' })
                .collect();
            format!("{:08x}  {:<47}  {ascii}", i * 16, hex.join(" "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn highlight(
    path: &Path,
    text: &str,
    dark: bool,
    truncated: bool,
    line_limit: usize,
    cancel: &Cancel,
) -> Result<Preview> {
    let set = syntaxes();
    let syntax = set
        .find_syntax_for_file(path)
        .ok()
        .flatten()
        .or_else(|| text.lines().next().and_then(|l| set.find_syntax_by_first_line(l)))
        .unwrap_or_else(|| set.find_syntax_plain_text());
    let plain = [
        if dark { 0xe6 } else { 0x1f },
        if dark { 0xed } else { 0x23 },
        if dark { 0xf3 } else { 0x28 },
    ];
    let mut lines = Vec::new();
    let mut highlighter = theme(dark).map(|t| HighlightLines::new(syntax, t));
    let mut more = truncated;
    for (i, line) in syntect::util::LinesWithEndings::from(text).enumerate() {
        if i >= line_limit {
            more = true;
            break;
        }
        if i % 256 == 0 && cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let spans = match highlighter.as_mut().and_then(|h| h.highlight_line(line, set).ok()) {
            Some(ranges) => ranges
                .into_iter()
                .map(|(style, s)| Span {
                    text: s.trim_end_matches(['\n', '\r']).to_owned(),
                    color: [style.foreground.r, style.foreground.g, style.foreground.b],
                    bold: style.font_style.contains(syntect::highlighting::FontStyle::BOLD),
                    italic: style.font_style.contains(syntect::highlighting::FontStyle::ITALIC),
                })
                .filter(|s| !s.text.is_empty())
                .collect(),
            None => vec![Span {
                text: line.trim_end().to_owned(),
                color: plain,
                bold: false,
                italic: false,
            }],
        };
        lines.push(spans);
    }
    Ok(Preview::Text {
        language: syntax.name.clone(),
        lines,
        truncated: more,
    })
}

/// Flattens Markdown into display blocks with inline formatting, highlights, and links.
pub fn markdown(text: &str) -> Vec<MdBlock> {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};
    let mut out = Vec::new();
    let mut spans: Vec<MdSpan> = Vec::new();
    let mut code_buf = String::new();
    let mut depth = 0u8;
    let mut heading = None;
    let mut in_code = false;
    let mut in_quote = false;
    let mut bold = false;
    let mut italic = false;
    let mut link_url: Option<String> = None;

    let push_span = |spans: &mut Vec<MdSpan>, text: &str, bold: bool, italic: bool, code: bool, url: Option<&str>| {
        if text.is_empty() {
            return;
        }
        if let Some(last) = spans.last_mut()
            && last.bold == bold
            && last.italic == italic
            && last.code == code
            && !last.highlight
            && last.url.as_deref() == url
        {
            last.text.push_str(text);
            return;
        }
        spans.push(MdSpan {
            text: text.to_owned(),
            bold,
            italic,
            code,
            highlight: false,
            url: url.map(ToOwned::to_owned),
        });
    };

    for event in Parser::new(text) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => heading = Some(level as u8),
            Event::Start(Tag::CodeBlock(_)) => in_code = true,
            Event::Start(Tag::List(_)) => depth = depth.saturating_add(1),
            Event::End(TagEnd::List(_)) => depth = depth.saturating_sub(1),
            Event::Start(Tag::BlockQuote(_)) => in_quote = true,
            Event::End(TagEnd::BlockQuote(_)) => in_quote = false,
            Event::Start(Tag::Strong) => bold = true,
            Event::End(TagEnd::Strong) => bold = false,
            Event::Start(Tag::Emphasis) => italic = true,
            Event::End(TagEnd::Emphasis) => italic = false,
            Event::Start(Tag::Link { dest_url, .. }) => {
                let u = dest_url.trim();
                link_url = is_safe_url(u).then(|| u.to_owned());
            }
            Event::End(TagEnd::Link) => link_url = None,
            Event::Text(t) => {
                if in_code {
                    code_buf.push_str(&t);
                } else {
                    push_span(&mut spans, &t, bold, italic, false, link_url.as_deref());
                }
            }
            Event::Code(t) => {
                if in_code {
                    code_buf.push_str(&t);
                } else {
                    push_span(&mut spans, &t, bold, italic, true, link_url.as_deref());
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if in_code {
                    code_buf.push('\n');
                } else {
                    push_span(&mut spans, " ", bold, italic, false, link_url.as_deref());
                }
            }
            Event::Rule => out.push(MdBlock::Rule),
            Event::End(TagEnd::Heading(_)) => {
                let finalized = finalize_md_spans(std::mem::take(&mut spans));
                out.push(MdBlock::Heading(heading.take().unwrap_or(1), finalized));
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code = false;
                out.push(MdBlock::Code(std::mem::take(&mut code_buf).trim_end().to_owned()));
            }
            Event::End(TagEnd::Item) if has_visible_text(&spans) => {
                let finalized = finalize_md_spans(std::mem::take(&mut spans));
                out.push(MdBlock::Item(depth, finalized));
            }
            Event::End(TagEnd::Paragraph) if depth > 0 => {
                let finalized = finalize_md_spans(std::mem::take(&mut spans));
                out.push(MdBlock::Item(depth, finalized));
            }
            Event::End(TagEnd::Paragraph) if in_quote => {
                let finalized = finalize_md_spans(std::mem::take(&mut spans));
                out.push(MdBlock::Quote(finalized));
            }
            Event::End(TagEnd::Paragraph) => {
                let finalized = finalize_md_spans(std::mem::take(&mut spans));
                out.push(MdBlock::Paragraph(finalized));
            }
            _ => {}
        }
    }
    out
}

fn is_safe_url(url: &str) -> bool {
    let u = url.trim();
    u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:")
}

fn has_visible_text(spans: &[MdSpan]) -> bool {
    spans.iter().any(|s| !s.text.trim().is_empty())
}

fn finalize_md_spans(raw: Vec<MdSpan>) -> Vec<MdSpan> {
    let mut with_hl = Vec::with_capacity(raw.len());
    for span in raw {
        if span.code {
            with_hl.push(span);
            continue;
        }
        split_highlights(&span, &mut with_hl);
    }
    let mut out = Vec::with_capacity(with_hl.len());
    for span in with_hl {
        if span.code || span.url.is_some() {
            out.push(span);
            continue;
        }
        split_autolinks(&span, &mut out);
    }
    // Trim leading whitespace on the first span and trailing whitespace on the last.
    if let Some(first) = out.first_mut() {
        let trimmed = first.text.trim_start();
        if trimmed.len() != first.text.len() {
            first.text = trimmed.to_owned();
        }
    }
    if let Some(last) = out.last_mut() {
        let trimmed = last.text.trim_end();
        if trimmed.len() != last.text.len() {
            last.text = trimmed.to_owned();
        }
    }
    out.retain(|s| !s.text.is_empty());
    out
}

fn split_highlights(span: &MdSpan, out: &mut Vec<MdSpan>) {
    let mut rest = span.text.as_str();
    while let Some(open) = rest.find("==") {
        let before = &rest[..open];
        let after_open = &rest[open + 2..];
        if let Some(close) = after_open.find("==")
            && close > 0
        {
            if !before.is_empty() {
                out.push(MdSpan {
                    text: before.to_owned(),
                    ..span.clone()
                });
            }
            let inner = &after_open[..close];
            out.push(MdSpan {
                text: inner.to_owned(),
                highlight: true,
                ..span.clone()
            });
            rest = &after_open[close + 2..];
        } else {
            break;
        }
    }
    if !rest.is_empty() {
        out.push(MdSpan {
            text: rest.to_owned(),
            ..span.clone()
        });
    }
}

fn split_autolinks(span: &MdSpan, out: &mut Vec<MdSpan>) {
    let mut rest = span.text.as_str();
    while let Some(pos) = find_http_start(rest) {
        let before = &rest[..pos];
        if !before.is_empty() {
            out.push(MdSpan {
                text: before.to_owned(),
                ..span.clone()
            });
        }
        let candidate = &rest[pos..];
        let raw_end = candidate.find(char::is_whitespace).unwrap_or(candidate.len());
        let raw_url = &candidate[..raw_end];
        let url = raw_url.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']']);
        if url.len() > "https://".len() || (url.starts_with("http://") && url.len() > "http://".len()) {
            out.push(MdSpan {
                text: url.to_owned(),
                url: Some(url.to_owned()),
                ..span.clone()
            });
            let trail = &raw_url[url.len()..];
            if !trail.is_empty() {
                out.push(MdSpan {
                    text: trail.to_owned(),
                    ..span.clone()
                });
            }
        } else {
            out.push(MdSpan {
                text: raw_url.to_owned(),
                ..span.clone()
            });
        }
        rest = &candidate[raw_end..];
    }
    if !rest.is_empty() {
        out.push(MdSpan {
            text: rest.to_owned(),
            ..span.clone()
        });
    }
}

fn find_http_start(s: &str) -> Option<usize> {
    match (s.find("https://"), s.find("http://")) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

/// Decodes and downsizes an image to fit `max` × `max`.
pub fn thumbnail(path: &Path, max: u32) -> Result<Image> {
    let meta = fs::metadata(path).map_err(|e| Error::io(path, e))?;
    if !meta.is_file() {
        return Err(Error::Invalid("special file cannot be decoded".into()));
    }
    if meta.len() > IMAGE_FILE_LIMIT {
        return Err(Error::Invalid("image too large to preview".into()));
    }
    let reader = image::ImageReader::open(path).map_err(|e| Error::io(path, e))?;
    let mut reader = reader.with_guessed_format().map_err(|e| Error::io(path, e))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|e| Error::Invalid(format!("{}: {e}", path.display())))?;
    let (sw, sh) = (img.width(), img.height());
    let img = if sw > max || sh > max {
        img.thumbnail(max, max)
    } else {
        img
    };
    let rgba = img.into_rgba8();
    Ok(Image {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
        source_width: sw,
        source_height: sh,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_binary_and_markdown() {
        let dir = tempfile::tempdir().unwrap();
        let rs = dir.path().join("a.rs");
        fs::write(&rs, "fn main() {\n    println!(\"hi\");\n}\n").unwrap();
        let c = Cancel::new();
        match load(&rs, true, 256, &c).unwrap() {
            Preview::Text {
                language,
                lines,
                truncated,
            } => {
                assert_eq!(language, "Rust");
                assert_eq!(lines.len(), 3);
                assert!(!truncated);
                let first: String = lines[0].iter().map(|s| s.text.as_str()).collect();
                assert_eq!(first, "fn main() {");
            }
            other => panic!("{other:?}"),
        }
        let bin = dir.path().join("b.bin");
        fs::write(&bin, [0u8, 1, 2, 3, 255]).unwrap();
        assert!(matches!(load(&bin, true, 256, &c).unwrap(), Preview::Binary { .. }));
        let md = dir.path().join("r.md");
        fs::write(&md, "# Title\n\nSome *text*.\n\n- one\n- two\n\n```\ncode\n```\n").unwrap();
        match load(&md, true, 256, &c).unwrap() {
            Preview::Markdown(blocks) => assert_eq!(
                blocks,
                vec![
                    MdBlock::Heading(1, vec![MdSpan::plain("Title")]),
                    MdBlock::Paragraph(vec![
                        MdSpan::plain("Some "),
                        MdSpan {
                            text: "text".into(),
                            italic: true,
                            ..MdSpan::default()
                        },
                        MdSpan::plain("."),
                    ]),
                    MdBlock::Item(1, vec![MdSpan::plain("one")]),
                    MdBlock::Item(1, vec![MdSpan::plain("two")]),
                    MdBlock::Code("code".into()),
                ]
            ),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn markdown_links_highlights_and_inline_styles() {
        let blocks = markdown(
            "See [Ferret](https://example.com) and https://docs.rs/ and ==important== with **bold**, *em*, `code`.",
        );
        assert_eq!(blocks.len(), 1);
        let MdBlock::Paragraph(spans) = &blocks[0] else {
            panic!("expected paragraph");
        };
        assert!(
            spans
                .iter()
                .any(|s| s.text == "Ferret" && s.url.as_deref() == Some("https://example.com"))
        );
        assert!(
            spans
                .iter()
                .any(|s| s.text == "https://docs.rs/" && s.url.as_deref() == Some("https://docs.rs/"))
        );
        assert!(spans.iter().any(|s| s.text == "important" && s.highlight));
        assert!(spans.iter().any(|s| s.text == "bold" && s.bold));
        assert!(spans.iter().any(|s| s.text == "em" && s.italic));
        assert!(spans.iter().any(|s| s.text == "code" && s.code));
    }

    #[test]
    fn image_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("i.png");
        image::RgbaImage::from_pixel(400, 200, image::Rgba([10, 20, 30, 255]))
            .save(&p)
            .unwrap();
        let t = thumbnail(&p, 100).unwrap();
        assert_eq!((t.width, t.height, t.source_width), (100, 50, 400));
        assert_eq!(t.rgba.len(), 100 * 50 * 4);
    }

    #[test]
    fn folder_preview_lists_dirs_first_with_sizes() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("z-dir")).unwrap();
        fs::write(dir.path().join("z-dir/inner.txt"), "1234").unwrap();
        fs::write(dir.path().join("a-file.txt"), "hello").unwrap();
        let c = Cancel::new();
        match load(dir.path(), true, 256, &c).unwrap() {
            Preview::Folder { items, entries } => {
                assert_eq!(items, 2);
                assert_eq!(entries.len(), 2);
                assert!(entries[0].is_dir);
                assert_eq!(entries[0].name, "z-dir");
                assert_eq!(entries[0].items, Some(1));
                assert!(!entries[1].is_dir);
                assert_eq!(entries[1].name, "a-file.txt");
                assert_eq!(entries[1].size, 5);
            }
            other => panic!("{other:?}"),
        }
    }
}
