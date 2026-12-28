//! Preview loading. Everything here blocks and must run on a worker thread.
//! Format-specific rendering (Markdown, HTML, highlighted code, PDF, Office, SVG)
//! belongs to plugins. This module keeps the generic fallbacks: folders, images,
//! audio/video frames, plain text and a hex dump.
use crate::i18n::tr;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::worker::Cancel;

/// Bytes read for a text preview.
pub const TEXT_LIMIT: usize = 256 * 1024;
/// Lines shown for a text preview.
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

const IMAGE_EXT: [&str; 9] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff"];

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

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

/// Loads the preview of `path`. `dark` picks the plain-text color.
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
    matches!(ext.as_str(), "md" | "markdown" | "mdx" | "html" | "htm" | "xhtml")
}

/// Name of the official plugin that renders this kind of file.
pub fn official_preview_plugin(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .or_else(|| path.file_name())
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    Some(match ext.as_str() {
        "md" | "markdown" | "mdx" => tr("Markdown Preview"),
        "html" | "htm" | "xhtml" => tr("HTML Preview"),
        "pdf" => tr("PDF"),
        "stl" | "step" | "stp" | "3mf" | "obj" | "glb" | "gltf" | "ply" => tr("3D Models"),
        "xsig" => tr("Electronic Invoices"),
        "dxf" | "dwg" => tr("CAD Plans"),
        "svg" | "svgz" => tr("SVG & Animated SVG"),
        "docx" | "doc" | "odt" | "fodt" | "rtf" => tr("Document Preview"),
        "xlsx" | "xlsm" | "xls" | "ods" | "pptx" | "ppt" | "odp" => tr("Office & Spreadsheets"),
        "csv" | "tsv" | "jsonl" => tr("CSV & Tables"),
        "epub" => tr("EPUB Books"),
        "sqlite" | "sqlite3" | "db" => tr("SQLite Databases"),
        "ipynb" => tr("Jupyter Notebooks"),
        "apk" | "jar" | "deb" | "rpm" | "whl" | "vsix" => tr("Package Metadata"),
        "ttf" | "otf" | "woff" | "woff2" => tr("Font Preview"),
        "torrent" => tr("Torrent Info"),
        "cbz" | "cbr" => tr("Comic Books"),
        "cr2" | "cr3" | "nef" | "arw" | "dng" | "orf" | "rw2" | "raf" => tr("Camera RAW"),
        "parquet" | "arrow" | "feather" | "avro" => tr("Parquet, Arrow & Avro"),
        "gpx" | "kml" | "kmz" | "geojson" | "tcx" | "fit" => tr("Routes and Maps"),
        "mp3" | "flac" | "ogg" | "oga" | "opus" | "wav" | "m4a" | "aac" | "aiff" | "lrc" => tr("Music and Sound"),
        "psd" | "psb" | "xcf" | "kra" | "ora" => tr("Layered Images"),
        "pem" | "crt" | "cer" | "der" => tr("Certificates"),
        "rs" | "py" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "go" | "c" | "h" | "cpp" | "cxx" | "cc" | "hpp"
        | "hh" | "java" | "kt" | "kts" | "cs" | "rb" | "php" | "sh" | "bash" | "zsh" | "fish" | "toml" | "yaml"
        | "yml" | "json" | "jsonc" | "xml" | "css" | "scss" | "sass" | "less" | "sql" | "lua" | "zig" | "swift"
        | "dart" | "ex" | "exs" | "hs" | "ml" | "mli" | "r" | "scala" | "vue" | "svelte" | "dockerfile"
        | "makefile" | "cmake" | "ini" | "cfg" | "conf" | "diff" | "patch" | "proto" | "graphql" | "tf" | "nix" => {
            tr("Code Syntax Highlighting")
        }
        _ => return None,
    })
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
        return Err(Error::Invalid(tr("special file cannot be previewed").into()));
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
            return Err(Error::Invalid(tr("image too large to preview").into()));
        }
        return thumbnail(path, max_image).map(Preview::Image);
    }
    if crate::media::is_audio(path) {
        return Ok(Preview::Audio);
    }
    let video = crate::media::is_video(path) && !crate::media::is_typescript(path);
    if video || crate::media::is_ffmpeg_image(path) {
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
    // Windows writes some texts with two bytes a letter, such as `desktop.ini`.
    if let Some(text) = utf16(&bytes) {
        bytes = text.into_bytes();
    }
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
    let line_limit = LINE_LIMIT.saturating_mul(limit / TEXT_LIMIT).max(LINE_LIMIT);
    plain_text(&text, dark, truncated, line_limit, cancel)
}

/// The text of a file that starts with the mark of UTF-16.
fn utf16(bytes: &[u8]) -> Option<String> {
    let unit: fn([u8; 2]) -> u16 = match bytes {
        [0xff, 0xfe, ..] => u16::from_le_bytes,
        [0xfe, 0xff, ..] => u16::from_be_bytes,
        _ => return None,
    };
    let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| unit([c[0], c[1]])).collect();
    Some(String::from_utf16_lossy(&units))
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

fn plain_text(text: &str, dark: bool, truncated: bool, line_limit: usize, cancel: &Cancel) -> Result<Preview> {
    let color = [
        if dark { 0xe6 } else { 0x1f },
        if dark { 0xed } else { 0x23 },
        if dark { 0xf3 } else { 0x28 },
    ];
    let mut lines = Vec::new();
    let mut more = truncated;
    for (i, line) in text.lines().enumerate() {
        if i >= line_limit {
            more = true;
            break;
        }
        if i % 256 == 0 && cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        lines.push(vec![Span {
            text: line.to_owned(),
            color,
            bold: false,
            italic: false,
        }]);
    }
    Ok(Preview::Text {
        language: tr("Plain Text").into(),
        lines,
        truncated: more,
    })
}

/// Decodes a picture as it is meant to be seen: phones save the photos as the sensor took
/// them, and say beside them how they have to be turned.
pub(crate) fn upright<'a, R: std::io::BufRead + std::io::Seek + 'a>(
    mut reader: image::ImageReader<R>,
    mut limits: image::Limits,
) -> image::ImageResult<image::DynamicImage> {
    use image::ImageDecoder;
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder()?;
    // Not all the formats look at how much the whole picture takes.
    limits.reserve(decoder.total_bytes())?;
    decoder.set_limits(limits)?;
    let turn = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(turn);
    Ok(img)
}

/// Decodes and downsizes an image to fit `max` × `max`.
pub fn thumbnail(path: &Path, max: u32) -> Result<Image> {
    let meta = fs::metadata(path).map_err(|e| Error::io(path, e))?;
    if !meta.is_file() {
        return Err(Error::Invalid(tr("special file cannot be decoded").into()));
    }
    if meta.len() > IMAGE_FILE_LIMIT {
        return Err(Error::Invalid(tr("image too large to preview").into()));
    }
    let reader = image::ImageReader::open(path).map_err(|e| Error::io(path, e))?;
    let reader = reader.with_guessed_format().map_err(|e| Error::io(path, e))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    let img = upright(reader, limits).map_err(|e| Error::Invalid(format!("{}: {e}", path.display())))?;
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
    fn a_picture_that_takes_too_much_is_not_opened() {
        for format in [image::ImageFormat::Jpeg, image::ImageFormat::Png] {
            let mut file = std::io::Cursor::new(Vec::new());
            image::RgbImage::new(200, 200)
                .write_to(&mut file, format)
                .expect("writes");
            let open = |most: u64| {
                let mut limits = image::Limits::default();
                limits.max_alloc = Some(most);
                let file = std::io::Cursor::new(file.get_ref().clone());
                upright(image::ImageReader::with_format(file, format), limits)
            };
            assert!(open(1 << 20).is_ok(), "{format:?}");
            assert!(open(60_000).is_err(), "{format:?}");
        }
    }

    #[test]
    fn text_and_binary_are_generic_fallbacks() {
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
                assert_eq!(language, "Plain Text");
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
        fs::write(&md, "# Title\n\nSome *text*.\n").unwrap();
        match load(&md, true, 256, &c).unwrap() {
            Preview::Text { lines, .. } => {
                let first: String = lines[0].iter().map(|s| s.text.as_str()).collect();
                assert_eq!(first, "# Title");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(official_preview_plugin(&md), Some("Markdown Preview"));
        assert_eq!(official_preview_plugin(&rs), Some("Code Syntax Highlighting"));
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
    fn texts_of_windows_and_typescript_are_read_as_text() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("desktop.ini");
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend("[.Shell]\r\nName=Año\r\n".encode_utf16().flat_map(u16::to_le_bytes));
        fs::write(&ini, bytes).unwrap();
        let source = dir.path().join("main.ts");
        fs::write(&source, "let a = 1;\n").unwrap();
        for (file, line, last) in [(ini, 1, "Name=Año"), (source, 0, "let a = 1;")] {
            match load(&file, true, 64, &Cancel::new()).unwrap() {
                Preview::Text { lines, .. } => assert_eq!(lines[line][0].text, last),
                other => panic!("{other:?}"),
            }
        }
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
