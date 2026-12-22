//! Custom theme files: `~/.config/ferret-rs/themes/<name>.toml`.
//!
//! ```toml
//! name = "Ferret Dark"
//! dark = true
//! [colors]          # crisol token names, "#rrggbb"
//! background = "#0d1117"
//! accent = "#58a6ff"
//! ```
//! Tokens that are missing keep the value of the GitHub Light/Dark base.
use crate::i18n::tr;
use crate::trf;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

/// Token names understood by the app (crisol `Theme` fields).
pub const TOKENS: [&str; 18] = [
    "background",
    "surface",
    "surface_raised",
    "sunken",
    "text",
    "text_muted",
    "accent",
    "accent_text",
    "border",
    "selection",
    "hover",
    "danger",
    "warning",
    "success",
    "done",
    "link",
    "scrollbar",
    "focus",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeFile {
    /// Format of the file; files written before it existed are version 1.
    #[serde(default = "first_schema")]
    pub schema: u32,
    pub name: String,
    #[serde(default = "yes")]
    pub dark: bool,
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
}

/// The format written by this version.
pub const SCHEMA: u32 = 2;

fn first_schema() -> u32 {
    1
}

fn yes() -> bool {
    true
}

/// A theme file on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedTheme {
    /// File stem; the settings key is `custom:<id>`.
    pub id: String,
    pub file: ThemeFile,
    pub colors: BTreeMap<String, [u8; 3]>,
}

pub fn parse_hex(value: &str) -> Option<[u8; 3]> {
    let hex = value.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let c = |r: std::ops::Range<usize>| u8::from_str_radix(hex.get(r)?, 16).ok();
    Some([c(0..2)?, c(2..4)?, c(4..6)?])
}

pub fn parse(id: &str, text: &str) -> Result<LoadedTheme, String> {
    let file: ThemeFile = toml::from_str(text).map_err(|e| crate::settings::describe_error(text, &e))?;
    if file.schema > SCHEMA {
        return Err(tr("it was made with a newer version of Ferret").into());
    }
    // Where a color is written, to point at it.
    let line = |key: &str| {
        let at = text.lines().position(|l| {
            l.trim_start()
                .strip_prefix(key)
                .is_some_and(|rest| rest.trim_start().starts_with('='))
        });
        at.map_or(String::new(), |n| trf!("line {x}: ", x = n + 1))
    };
    let mut colors = BTreeMap::new();
    for (key, value) in &file.colors {
        if !TOKENS.contains(&key.as_str()) {
            return Err(trf!("{line}unknown token \"{key}\"", line = line(key), key = key));
        }
        let rgb = parse_hex(value).ok_or_else(|| {
            trf!(
                "{line}{key}: \"{value}\" is not #rrggbb",
                line = line(key),
                key = key,
                value = value
            )
        })?;
        colors.insert(key.clone(), rgb);
    }
    Ok(LoadedTheme {
        id: id.to_owned(),
        file,
        colors,
    })
}

/// `#rrggbb` for a color.
pub fn to_hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// WCAG relative luminance of an sRGB color (0.0 black … 1.0 white).
pub fn luminance([r, g, b]: [u8; 3]) -> f64 {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// WCAG contrast ratio between two colors, 1.0 – 21.0.
pub fn contrast_ratio(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// WCAG conformance level of a contrast ratio for normal text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wcag {
    Fail,
    Aa,
    Aaa,
}

impl Wcag {
    pub fn of(ratio: f64) -> Self {
        if ratio >= 7.0 {
            Self::Aaa
        } else if ratio >= 4.5 {
            Self::Aa
        } else {
            Self::Fail
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fail => tr("Fail"),
            Self::Aa => "AA",
            Self::Aaa => "AAA",
        }
    }
}

/// Text/background pairs a theme must keep readable: (foreground, background).
pub const CONTRAST_PAIRS: [(&str, &str); 5] = [
    ("text", "background"),
    ("text", "surface"),
    ("text_muted", "background"),
    ("accent", "background"),
    ("accent_text", "accent"),
];

/// Blends `fg` toward whichever of white / black contrasts more with `bg`, in 2 % steps,
/// until it reaches `target` contrast (or the extreme, if the pair cannot reach it).
pub fn fix_contrast(fg: [u8; 3], bg: [u8; 3], target: f64) -> [u8; 3] {
    let end: [u8; 3] = if contrast_ratio([255; 3], bg) >= contrast_ratio([0; 3], bg) {
        [255; 3]
    } else {
        [0; 3]
    };
    let mut out = fg;
    for step in 0..=50 {
        let k = f64::from(step) / 50.0;
        out = std::array::from_fn(|i| (f64::from(fg[i]) + (f64::from(end[i]) - f64::from(fg[i])) * k).round() as u8);
        if contrast_ratio(out, bg) >= target {
            break;
        }
    }
    out
}

/// Serializes a theme to the single-file TOML format shared by export and save.
pub fn render(name: &str, dark: bool, colors: &BTreeMap<String, [u8; 3]>) -> String {
    let mut out = format!(
        "schema = {SCHEMA}\nname = {}\ndark = {dark}\n\n[colors]\n",
        toml::Value::String(name.to_owned())
    );
    for token in TOKENS {
        if let Some(rgb) = colors.get(token) {
            out.push_str(&format!("{token} = \"{}\"\n", to_hex(*rgb)));
        }
    }
    out
}

/// A file-system safe id from a display name (`"My Theme!"` → `"my-theme"`).
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() { "theme".into() } else { out }
}

/// Writes a theme into `dir` as `<slug>.toml`, never overwriting another theme.
/// Returns the id it was stored under.
pub fn save(dir: &Path, name: &str, dark: bool, colors: &BTreeMap<String, [u8; 3]>) -> std::io::Result<String> {
    fs::create_dir_all(dir)?;
    let base = slug(name);
    let mut id = base.clone();
    let mut n = 2;
    while dir.join(format!("{id}.toml")).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    fs::write(dir.join(format!("{id}.toml")), render(name, dark, colors))?;
    Ok(id)
}

pub fn themes_dir() -> Option<PathBuf> {
    Some(crate::settings::config_dir()?.join("themes"))
}

const MAX_THEME_BYTES: u64 = 256 * 1024;

/// Loads every `*.toml` in `dir`; broken files are reported, not fatal.
pub fn load_dir(dir: &Path) -> (Vec<LoadedTheme>, Vec<String>) {
    let mut themes = Vec::new();
    let mut errors = Vec::new();
    let Ok(read) = fs::read_dir(dir) else {
        return (themes, errors);
    };
    let mut paths: Vec<PathBuf> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .collect();
    paths.sort();
    for path in paths {
        let id = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if fs::metadata(&path).is_ok_and(|m| m.len() > MAX_THEME_BYTES) {
            errors.push(trf!("{path}: theme file is too large", path = path.display()));
            continue;
        }
        match fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| parse(&id, &t))
        {
            Ok(theme) => themes.push(theme),
            Err(error) => errors.push(format!("{}: {error}", path.display())),
        }
    }
    (themes, errors)
}

/// A cheap fingerprint of the folder (names + mtimes) to detect changes by polling.
pub fn fingerprint(dir: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    let Ok(read) = fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<_> = read
        .flatten()
        .map(|e| (e.path(), e.metadata().ok().and_then(|m| m.modified().ok())))
        .collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_math() {
        assert!((contrast_ratio([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 0.01);
        assert_eq!(Wcag::of(4.5), Wcag::Aa);
        assert_eq!(Wcag::of(3.0), Wcag::Fail);
        let fixed = fix_contrast([110, 110, 110], [100, 100, 100], 4.5);
        assert!(contrast_ratio(fixed, [100, 100, 100]) >= 4.5);
    }

    #[test]
    fn render_round_trips_and_saves_without_overwriting() {
        let mut colors = BTreeMap::new();
        colors.insert("accent".to_owned(), [1, 2, 3]);
        let text = render("My \"Theme\"", false, &colors);
        let parsed = parse("x", &text).unwrap();
        assert_eq!(parsed.file.name, "My \"Theme\"");
        assert_eq!(parsed.colors["accent"], [1, 2, 3]);
        assert_eq!(slug("My Theme!"), "my-theme");
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(save(dir.path(), "My Theme", true, &colors).unwrap(), "my-theme");
        assert_eq!(save(dir.path(), "My Theme", true, &colors).unwrap(), "my-theme-2");
    }

    #[test]
    fn parse_and_load() {
        let t = parse("x", "name = \"X\"\ndark = false\n[colors]\naccent = \"#0969DA\"\n").unwrap();
        assert_eq!(t.colors["accent"], [0x09, 0x69, 0xda]);
        assert!(!t.file.dark);
        assert!(parse("x", "name = \"X\"\n[colors]\nnope = \"#000000\"\n").is_err());
        assert!(parse("x", "name = \"X\"\n[colors]\naccent = \"blue\"\n").is_err());
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.toml"), "name = \"A\"\n").unwrap();
        fs::write(dir.path().join("b.toml"), "broken").unwrap();
        let (ok, bad) = load_dir(dir.path());
        assert_eq!(ok.len(), 1);
        assert_eq!(bad.len(), 1);
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
        let (bundled, errors) = load_dir(&repo);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(bundled.len() >= 2);
    }
}
