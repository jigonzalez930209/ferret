//! System font catalog.
//!
//! The UI face is the desktop's own sans or mono (Segoe UI, the macOS system
//! face, the one in the settings of a Linux desktop, Roboto on Android). Any character that
//! face does not have is taken from another installed face — CJK, Arabic,
//! emoji, symbols — and drawn with the same grid-fitting hinting.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crisol::egui::epaint::text::{FallbackRequest, FontInsert, FontPriority, InsertFontFamily};
use crisol::egui::{FontData, FontDefinitions, FontFamily, FontProvider, FontTweak};
use skrifa::MetadataProvider as _;

use super::crisp;

pub(crate) fn shared() -> Arc<Catalog> {
    static CATALOG: OnceLock<Arc<Catalog>> = OnceLock::new();
    CATALOG
        .get_or_init(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            Arc::new(Catalog {
                inner: Mutex::new(Inner {
                    db,
                    by_char: HashMap::new(),
                    opened: HashMap::new(),
                }),
            })
        })
        .clone()
}

pub(crate) struct Catalog {
    inner: Mutex<Inner>,
}

struct Inner {
    db: fontdb::Database,
    /// `None` means every installed face was checked and none has the character.
    by_char: HashMap<char, Option<Arc<Face>>>,
    opened: HashMap<fontdb::ID, Arc<Face>>,
}

struct Face {
    key: String,
    bytes: Arc<Vec<u8>>,
    index: u32,
    family: String,
    weight: u16,
    italic: bool,
    monospace: bool,
}

impl Catalog {
    pub(crate) fn install_ui_faces(&self, definitions: &mut FontDefinitions, ui: &str, mono: &str) {
        if let Some(face) = self.ui_face(false, ui) {
            insert(definitions, FontFamily::Proportional, "FerretSans", &face);
        }
        if let Some(face) = self.ui_face(true, mono) {
            insert(definitions, FontFamily::Monospace, "FerretMono", &face);
        }
    }

    pub(crate) fn families(&self, mono: bool) -> Vec<String> {
        let inner = lock(&self.inner);
        let mut names: Vec<String> = inner
            .db
            .faces()
            .filter(|f| f.monospaced || !mono)
            .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
            // macOS keeps private faces under names with a dot.
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    fn ui_face(&self, mono: bool, chosen: &str) -> Option<Arc<Face>> {
        let mut inner = lock(&self.inner);
        if !chosen.is_empty()
            && let Some(face) = inner.open_named(chosen)
        {
            return Some(face);
        }
        inner.pick_ui(mono)
    }

    fn face_for(&self, ch: char, mono: bool) -> Option<Arc<Face>> {
        let mut inner = lock(&self.inner);
        if let Some(cached) = inner.by_char.get(&ch) {
            return cached.clone();
        }
        let found = inner.find(ch, mono);
        inner.by_char.insert(ch, found.clone());
        found
    }
}

impl FontProvider for Catalog {
    fn font_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
        let ch = request.cluster.chars().next()?;
        let face = self.face_for(ch, is_mono(request.family))?;
        log::debug!("U+{:04X} from {}", ch as u32, face.family);
        let bytes = Arc::clone(&face.bytes);
        let blob: Arc<dyn AsRef<[u8]> + Send + Sync> = bytes;
        Some(FontInsert::new(
            &face.key,
            FontData::from_blob(blob, face.index).tweak(crisp(FontTweak::default())),
            vec![InsertFontFamily {
                family: request.family.clone(),
                priority: FontPriority::Lowest,
            }],
        ))
    }
}

fn insert(definitions: &mut FontDefinitions, family: FontFamily, key: &str, face: &Face) {
    let bytes = Arc::clone(&face.bytes);
    let blob: Arc<dyn AsRef<[u8]> + Send + Sync> = bytes;
    definitions.font_data.insert(
        key.to_owned(),
        Arc::new(FontData::from_blob(blob, face.index).tweak(crisp(FontTweak::default()))),
    );
    definitions
        .families
        .entry(family)
        .or_default()
        .insert(0, key.to_owned());
    log::info!("ui font {key}: {}", face.family);
}

fn lock(inner: &Mutex<Inner>) -> std::sync::MutexGuard<'_, Inner> {
    inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Inner {
    fn pick_ui(&mut self, mono: bool) -> Option<Arc<Face>> {
        // The generic families are the last resort: on Linux they are often FreeSans and
        // FreeMono, made for paper and uneven on a screen.
        if let Some(face) = ferret_core::desktop::font(mono).and_then(|name| self.open_described(&name)) {
            return Some(face);
        }
        let names = if mono { monospace_names() } else { proportional_names() };
        for name in names {
            if let Some(face) = self.open_named(name) {
                return Some(face);
            }
        }
        self.by_generic(mono)
    }

    fn by_generic(&mut self, mono: bool) -> Option<Arc<Face>> {
        let family = if mono {
            fontdb::Family::Monospace
        } else {
            fontdb::Family::SansSerif
        };
        let id = self.db.query(&fontdb::Query {
            families: &[family],
            ..fontdb::Query::default()
        })?;
        self.open(id)
    }

    /// `Ubuntu Sans Medium 11`: the family is the longest start that is installed.
    fn open_described(&mut self, text: &str) -> Option<Arc<Face>> {
        let mut name = text
            .trim_end_matches(|c: char| c.is_ascii_digit() || c == '.')
            .trim_end();
        while !name.is_empty() {
            if let Some(face) = self.open_named(name) {
                return Some(face);
            }
            name = name.rsplit_once(' ')?.0.trim_end();
        }
        None
    }

    fn open_named(&mut self, name: &str) -> Option<Arc<Face>> {
        let id = self.db.query(&fontdb::Query {
            families: &[fontdb::Family::Name(name)],
            ..fontdb::Query::default()
        })?;
        self.open(id)
    }

    /// A face that can draw `ch`, preferring the script's usual families.
    fn find(&mut self, ch: char, mono: bool) -> Option<Arc<Face>> {
        for name in preferred_names(ch) {
            if let Some(id) = self.db.query(&fontdb::Query {
                families: &[fontdb::Family::Name(name)],
                ..fontdb::Query::default()
            }) && self.supports(id, ch)
                && let Some(face) = self.open(id)
            {
                return Some(face);
            }
        }
        if let Some(face) = self
            .opened
            .values()
            .filter(|face| supports_face(face, ch))
            .max_by_key(|face| rank_face(face, mono, ch))
            .cloned()
        {
            return Some(face);
        }
        let mut ranked: Vec<(i32, fontdb::ID)> = self
            .db
            .faces()
            .map(|info| (rank_info(info, mono, ch), info.id))
            .collect();
        ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        for (_, id) in ranked {
            if self.supports(id, ch)
                && let Some(face) = self.open(id)
            {
                return Some(face);
            }
        }
        None
    }

    fn supports(&self, id: fontdb::ID, ch: char) -> bool {
        if let Some(face) = self.opened.get(&id) {
            return supports_face(face, ch);
        }
        self.db
            .with_face_data(id, |data, index| contains(data, index, ch))
            .unwrap_or(false)
    }

    fn open(&mut self, id: fontdb::ID) -> Option<Arc<Face>> {
        if let Some(face) = self.opened.get(&id) {
            return Some(Arc::clone(face));
        }
        let info = self.db.face(id)?;
        let key = source_key(info);
        let family = info
            .families
            .first()
            .map(|(name, _)| name.clone())
            .unwrap_or_else(|| key.clone());
        let weight = info.weight.0;
        let italic = info.style != fontdb::Style::Normal;
        let monospace = info.monospaced;
        let (bytes, index) = self.db.with_face_data(id, |data, index| (data.to_vec(), index))?;
        if bytes.is_empty() {
            return None;
        }
        let face = Arc::new(Face {
            key,
            bytes: Arc::new(bytes),
            index,
            family,
            weight,
            italic,
            monospace,
        });
        self.opened.insert(id, Arc::clone(&face));
        Some(face)
    }
}

fn supports_face(face: &Face, ch: char) -> bool {
    contains(&face.bytes, face.index, ch)
}

fn contains(bytes: &[u8], index: u32, ch: char) -> bool {
    let Ok(font) = skrifa::FontRef::from_index(bytes, index) else {
        return false;
    };
    font.charmap().map(ch).is_some()
}

fn source_key(info: &fontdb::FaceInfo) -> String {
    match &info.source {
        fontdb::Source::File(path) => format!("{}#{}", path.display(), info.index),
        fontdb::Source::Binary(_) => format!("mem:{:?}#{}", info.id, info.index),
        fontdb::Source::SharedFile(path, _) => format!("{}#{}", path.display(), info.index),
    }
}

fn is_mono(family: &FontFamily) -> bool {
    match family {
        FontFamily::Monospace => true,
        FontFamily::Name(name) => name.to_lowercase().contains("mono"),
        FontFamily::Proportional => false,
    }
}

fn rank_info(info: &fontdb::FaceInfo, mono: bool, ch: char) -> i32 {
    let name = info.families.first().map(|(family, _)| family.as_str()).unwrap_or("");
    rank(
        info.weight.0,
        info.style != fontdb::Style::Normal,
        info.monospaced,
        name,
        mono,
        ch,
    )
}

fn rank_face(face: &Face, mono: bool, ch: char) -> i32 {
    rank(face.weight, face.italic, face.monospace, &face.family, mono, ch)
}

fn rank(weight: u16, italic: bool, face_mono: bool, name: &str, want_mono: bool, ch: char) -> i32 {
    let mut score = 0;
    if italic {
        score -= 80;
    }
    score -= i32::from(weight.abs_diff(400)) / 5;
    if face_mono == want_mono {
        score += 15;
    }
    let emoji_name = name.contains("Emoji") || name.contains("emoji");
    if is_emoji(ch) {
        if emoji_name {
            score += 200;
        }
    } else if emoji_name {
        score -= 200;
    }
    if name.contains("Wingding") || name.contains("Webdings") || name.contains("Symbol") {
        score -= 100;
    }
    score
}

fn is_emoji(ch: char) -> bool {
    let cp = ch as u32;
    (0x1F000..=0x1FAFF).contains(&cp) || (0x2600..=0x27BF).contains(&cp) || (0xFE00..=0xFE0F).contains(&cp)
}

/// Families a desktop usually installs for this script, tried before a full scan.
fn preferred_names(ch: char) -> &'static [&'static str] {
    if is_emoji(ch) {
        return &["Noto Color Emoji", "Segoe UI Emoji", "Apple Color Emoji", "Noto Emoji"];
    }
    match ch as u32 {
        // Han characters, and the punctuation and full-width signs written with them.
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF | 0x3000..=0x303F | 0xFF00..=0xFFEF => {
            &[
                "Noto Sans CJK SC",
                "Noto Sans SC",
                "Source Han Sans SC",
                "Microsoft YaHei",
                "Microsoft YaHei UI",
                "PingFang SC",
                "WenQuanYi Micro Hei",
                "Noto Sans CJK JP",
                "Droid Sans Fallback",
            ]
        }
        0x3040..=0x30FF | 0x31F0..=0x31FF => &[
            "Noto Sans CJK JP",
            "Noto Sans JP",
            "Source Han Sans JP",
            "Yu Gothic",
            "Hiragino Sans",
            "PingFang JP",
            "MS Gothic",
        ],
        0xAC00..=0xD7AF | 0x1100..=0x11FF => &[
            "Noto Sans CJK KR",
            "Noto Sans KR",
            "Source Han Sans KR",
            "Malgun Gothic",
            "Apple SD Gothic Neo",
        ],
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => {
            &["Noto Naskh Arabic", "Noto Sans Arabic", "Segoe UI", "Geeza Pro"]
        }
        0x0590..=0x05FF => &["Noto Sans Hebrew", "Arial Hebrew", "David"],
        0x0370..=0x052F => &["Noto Sans", "Segoe UI", "DejaVu Sans", "Roboto"],
        0x0900..=0x097F => &["Noto Sans Devanagari", "Mangal", "Kohinoor Devanagari"],
        0x0980..=0x09FF => &["Noto Sans Bengali", "Nirmala UI"],
        0x0E00..=0x0E7F => &["Noto Sans Thai", "Leelawadee UI", "Tahoma"],
        0x0530..=0x058F | 0x10A0..=0x10FF => &["Noto Sans Armenian", "Noto Sans Georgian", "Sylfaen"],
        0x1200..=0x137F => &["Noto Sans Ethiopic"],
        _ => &[],
    }
}

fn proportional_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["Segoe UI Variable", "Segoe UI", "Arial"]
    } else if cfg!(any(target_os = "macos", target_os = "ios")) {
        &[
            ".AppleSystemUIFont",
            ".SF NS",
            "Helvetica Neue",
            "Helvetica",
            "Lucida Grande",
            "Arial",
        ]
    } else if cfg!(target_os = "android") {
        &["Roboto", "Noto Sans", "Droid Sans"]
    } else {
        &[
            "Adwaita Sans",
            "Inter",
            "Ubuntu Sans",
            "Ubuntu",
            "Cantarell",
            "Noto Sans",
            "DejaVu Sans",
            "Liberation Sans",
            "FreeSans",
        ]
    }
}

fn monospace_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &[
            "Cascadia Mono",
            "Cascadia Code",
            "Consolas",
            "Lucida Console",
            "Courier New",
        ]
    } else if cfg!(any(target_os = "macos", target_os = "ios")) {
        &["SF Mono", "Menlo", "Monaco", "Courier New"]
    } else if cfg!(target_os = "android") {
        &["Droid Sans Mono", "Noto Sans Mono", "Roboto Mono"]
    } else {
        &[
            "Adwaita Mono",
            "Ubuntu Sans Mono",
            "Ubuntu Mono",
            "DejaVu Sans Mono",
            "Noto Sans Mono",
            "Liberation Mono",
            "FreeMono",
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::{monospace_names, preferred_names, proportional_names, shared};
    use crisol::egui::epaint::text::HintingTarget;
    use crisol::egui::{FontFamily, FontProvider as _};

    #[test]
    fn every_desktop_has_ui_and_script_candidates() {
        assert!(!proportional_names().is_empty());
        assert!(!monospace_names().is_empty());
        assert!(!preferred_names('字').is_empty());
        assert_eq!(preferred_names('，'), preferred_names('字'));
        assert!(!preferred_names('あ').is_empty());
        assert!(!preferred_names('한').is_empty());
        assert!(!preferred_names('ع').is_empty());
        assert!(!preferred_names('😀').is_empty());
        assert!(preferred_names('A').is_empty(), "the UI face already draws Latin");
    }

    #[test]
    fn a_description_finds_its_family() {
        let catalog = shared();
        let Some(name) = catalog
            .families(false)
            .into_iter()
            .find(|n| !n.ends_with(char::is_numeric))
        else {
            return;
        };
        let mut inner = super::lock(&catalog.inner);
        let face = inner.open_described(&format!("{name} Semi-Bold 10.5")).unwrap();
        assert!(
            name.starts_with(&face.family) || face.family.starts_with(&name),
            "{name} {}",
            face.family
        );
        assert!(inner.open_described("Zzqx 11").is_none());
    }

    #[test]
    fn a_character_outside_the_ui_face_still_uses_grid_fitting() {
        let catalog = shared();
        let Some(ui) = catalog.ui_face(false, "") else {
            return;
        };
        assert!(!ui.bytes.is_empty());
        // Greek and CJK are the usual holes: a Latin-only UI face has neither,
        // and a full Noto Sans has Greek but not CJK. Either result must be
        // grid-fit, and a missing face is fine on a machine with no fonts for it.
        for sample in ["Ω", "字", "ع", "😀"] {
            let Some(insert) = catalog.font_for(&crisol::egui::epaint::text::FallbackRequest {
                cluster: sample,
                family: &FontFamily::Proportional,
            }) else {
                continue;
            };
            assert_eq!(insert.data.tweak.hinting, Some(true), "{sample}");
            assert_eq!(insert.data.tweak.subpixel_binning, Some(true), "{sample}");
            assert!(
                matches!(
                    insert.data.tweak.hinting_target,
                    HintingTarget::Smooth(smooth)
                        if smooth.light && smooth.preserve_linear_metrics && smooth.symmetric_rendering
                ),
                "{sample}"
            );
            assert!(!insert.data.bytes().is_empty(), "{sample}");
        }
    }
}
