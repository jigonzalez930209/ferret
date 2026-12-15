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
    pub name: String,
    #[serde(default = "yes")]
    pub dark: bool,
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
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
    let file: ThemeFile = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut colors = BTreeMap::new();
    for (key, value) in &file.colors {
        if !TOKENS.contains(&key.as_str()) {
            return Err(format!("unknown token \"{key}\""));
        }
        let rgb = parse_hex(value).ok_or_else(|| format!("{key}: \"{value}\" is not #rrggbb"))?;
        colors.insert(key.clone(), rgb);
    }
    Ok(LoadedTheme {
        id: id.to_owned(),
        file,
        colors,
    })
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
            errors.push(format!("{}: theme file is too large", path.display()));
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
