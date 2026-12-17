//! Custom themes: bundled design-system palettes plus `~/.config/ferret-rs/themes/*.toml`,
//! reloaded by a watcher thread when the folder changes.
use std::path::PathBuf;
use std::time::Duration;

use crisol::Theme;
use crisol::egui::Color32;
use crossbeam_channel::Receiver;
use ferret_core::theme_file::{self, LoadedTheme};
use ferret_core::worker::Waker;

const BUNDLED: [(&str, &str); 4] = [
    ("ferret-dark", include_str!("../../../themes/ferret-dark.toml")),
    ("ferret-light", include_str!("../../../themes/ferret-light.toml")),
    (
        "high-contrast-dark",
        include_str!("../../../themes/high-contrast-dark.toml"),
    ),
    (
        "high-contrast-light",
        include_str!("../../../themes/high-contrast-light.toml"),
    ),
];

/// Bundled themes first; a user file with the same id replaces the bundled one.
pub fn load_all(dir: Option<&std::path::Path>) -> (Vec<LoadedTheme>, Vec<String>) {
    let mut themes: Vec<LoadedTheme> = BUNDLED
        .iter()
        .filter_map(|(id, text)| theme_file::parse(id, text).ok())
        .collect();
    let mut errors = Vec::new();
    if let Some(dir) = dir {
        let (user, errs) = theme_file::load_dir(dir);
        errors = errs;
        for theme in user {
            themes.retain(|t| t.id != theme.id);
            themes.push(theme);
        }
    }
    (themes, errors)
}

/// crisol tokens from a theme file over the GitHub base of the same mode.
pub fn to_crisol(theme: &LoadedTheme) -> Theme {
    let mut t = if theme.file.dark { Theme::dark() } else { Theme::light() };
    for (key, [r, g, b]) in &theme.colors {
        let c = Color32::from_rgb(*r, *g, *b);
        let slot = match key.as_str() {
            "background" => &mut t.background,
            "surface" => &mut t.surface,
            "surface_raised" => &mut t.surface_raised,
            "sunken" => &mut t.sunken,
            "text" => &mut t.text,
            "text_muted" => &mut t.text_muted,
            "accent" => &mut t.accent,
            "accent_text" => &mut t.accent_text,
            "border" => &mut t.border,
            "selection" => &mut t.selection,
            "hover" => &mut t.hover,
            "danger" => &mut t.danger,
            "warning" => &mut t.warning,
            "success" => &mut t.success,
            "done" => &mut t.done,
            "link" => &mut t.link,
            "scrollbar" => &mut t.scrollbar,
            "focus" => &mut t.focus,
            _ => continue,
        };
        *slot = c;
    }
    t
}

/// The editable tokens of a crisol theme, as `#rrggbb` triples.
pub fn tokens_of(t: &Theme) -> std::collections::BTreeMap<String, [u8; 3]> {
    let rgb = |c: Color32| [c.r(), c.g(), c.b()];
    [
        ("background", t.background),
        ("surface", t.surface),
        ("surface_raised", t.surface_raised),
        ("sunken", t.sunken),
        ("text", t.text),
        ("text_muted", t.text_muted),
        ("accent", t.accent),
        ("accent_text", t.accent_text),
        ("border", t.border),
        ("selection", t.selection),
        ("hover", t.hover),
        ("danger", t.danger),
        ("warning", t.warning),
        ("success", t.success),
        ("done", t.done),
        ("link", t.link),
        ("scrollbar", t.scrollbar),
        ("focus", t.focus),
    ]
    .into_iter()
    .map(|(k, c)| (k.to_owned(), rgb(c)))
    .collect()
}

/// Polls the user theme folder once a second; sends when it changed. No UI repaint
/// happens unless something changed.
pub fn watch(dir: Option<PathBuf>, waker: Waker) -> Receiver<()> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let Some(dir) = dir else { return rx };
    let spawned = std::thread::Builder::new().name("ferret-themes".into()).spawn(move || {
        let mut last = theme_file::fingerprint(&dir);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let now = theme_file::fingerprint(&dir);
            if now != last {
                last = now;
                match tx.try_send(()) {
                    Ok(()) => waker(),
                    Err(crossbeam_channel::TrySendError::Full(())) => {}
                    Err(crossbeam_channel::TrySendError::Disconnected(())) => break,
                }
            }
        }
    });
    if let Err(e) = spawned {
        log::warn!("theme watcher not started: {e}");
    }
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_themes_pass_contrast() {
        for (id, text) in BUNDLED {
            let t = theme_file::parse(id, text).unwrap();
            let theme = to_crisol(&t);
            assert!(
                theme.accessibility_issues().is_empty(),
                "{id}: {:?}",
                theme.accessibility_issues()
            );
            assert_eq!(theme.is_dark(), t.file.dark);
        }
    }
}
