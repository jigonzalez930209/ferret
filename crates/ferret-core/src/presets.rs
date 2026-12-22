//! Behavior presets: one choice that sets many familiar defaults at once, with a
//! preview of exactly what will change.
use crate::i18n::tr;
use crate::settings::{Settings, ViewMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// Windows Explorer feel: details list, previewer off.
    Explorer,
    /// macOS Finder feel: columns, previewer on.
    Finder,
    /// GNOME Files feel: roomy icon grid, previewer off.
    Gnome,
    /// Dense, everything visible.
    PowerUser,
}

impl Preset {
    pub const ALL: [Self; 4] = [Self::Explorer, Self::Finder, Self::Gnome, Self::PowerUser];

    pub fn label(self) -> &'static str {
        match self {
            Self::Explorer => tr("Like Windows Explorer"),
            Self::Finder => tr("Like macOS Finder"),
            Self::Gnome => tr("Like GNOME Files"),
            Self::PowerUser => tr("Power user"),
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Self::Explorer => tr("Details list, compact rows, no previewer."),
            Self::Finder => tr("Miller columns with the previewer on."),
            Self::Gnome => tr("Large icons, roomy spacing, no previewer."),
            Self::PowerUser => tr("Dense list, hidden files, zebra rows and dividers, previewer on."),
        }
    }

    /// Applies the preset on top of `s`; everything else is left alone.
    pub fn apply(self, s: &mut Settings) {
        let (view, density, preview, hidden, zebra, dividers) = match self {
            Self::Explorer => (ViewMode::List, "default", false, false, false, false),
            Self::Finder => (ViewMode::Columns, "default", true, false, false, false),
            Self::Gnome => (ViewMode::Grid, "comfortable", false, false, false, false),
            Self::PowerUser => (ViewMode::List, "compact", true, true, true, true),
        };
        s.view = view;
        s.density = density.into();
        s.show_preview = preview;
        s.show_hidden = hidden;
        s.list_zebra = zebra;
        s.list_dividers = dividers;
    }

    /// Human-readable lines for every setting this preset would change.
    pub fn diff(self, current: &Settings) -> Vec<String> {
        let mut after = current.clone();
        self.apply(&mut after);
        let mut out = Vec::new();
        let mut line = |name: &str, a: String, b: String| {
            if a != b {
                out.push(format!("{name}: {a} -> {b}"));
            }
        };
        line(
            tr("Default view"),
            format!("{:?}", current.view),
            format!("{:?}", after.view),
        );
        line(tr("Density"), current.density.clone(), after.density.clone());
        line(tr("Previewer"), on(current.show_preview), on(after.show_preview));
        line(tr("Hidden files"), on(current.show_hidden), on(after.show_hidden));
        line(tr("Zebra rows"), on(current.list_zebra), on(after.list_zebra));
        line(tr("Row dividers"), on(current.list_dividers), on(after.list_dividers));
        out
    }
}

fn on(v: bool) -> String {
    if v { "on".into() } else { "off".into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applying_a_preset_changes_exactly_what_the_diff_says() {
        let mut s = Settings::default();
        let lines = Preset::PowerUser.diff(&s);
        assert!(lines.iter().any(|l| l.contains("Density")));
        Preset::PowerUser.apply(&mut s);
        assert_eq!(s.density, "compact");
        assert!(Preset::PowerUser.diff(&s).is_empty(), "applying twice changes nothing");
        Preset::Finder.apply(&mut s);
        assert_eq!(s.view, ViewMode::Columns);
        assert!(!s.show_hidden && s.show_preview);
    }
}
