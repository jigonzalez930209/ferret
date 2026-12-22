//! The live theme editor in Settings → Themes: edit every color token of a draft theme
//! with instant preview, a WCAG contrast check, undo/redo, and export / import of
//! single-file `.toml` themes.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::BTreeMap;

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::{Theme, theme};
use ferret_core::theme_file::{self, CONTRAST_PAIRS, LoadedTheme, TOKENS, Wcag};

use crate::app::App;
use crate::themes;

/// A theme being edited. Applied live; written to disk only on Save.
#[derive(Clone, Debug)]
pub struct Draft {
    pub name: String,
    pub dark: bool,
    pub colors: BTreeMap<String, [u8; 3]>,
    /// Id of the theme file this draft edits (`None` = a new theme).
    pub editing: Option<String>,
    undo: Vec<BTreeMap<String, [u8; 3]>>,
    redo: Vec<BTreeMap<String, [u8; 3]>>,
    dragging: bool,
    /// The theme it started from, to compare.
    before: Theme,
}

impl Draft {
    /// A draft that starts as an exact copy of `theme`.
    pub fn from_theme(name: &str, theme: &Theme, editing: Option<String>) -> Self {
        Self {
            name: name.to_owned(),
            dark: theme.is_dark(),
            colors: themes::tokens_of(theme),
            editing,
            undo: Vec::new(),
            redo: Vec::new(),
            dragging: false,
            before: *theme,
        }
    }

    pub fn as_theme(&self) -> LoadedTheme {
        LoadedTheme {
            id: "draft".into(),
            file: theme_file::ThemeFile {
                schema: theme_file::SCHEMA,
                name: self.name.clone(),
                dark: self.dark,
                colors: self
                    .colors
                    .iter()
                    .map(|(k, v)| (k.clone(), theme_file::to_hex(*v)))
                    .collect(),
            },
            colors: self.colors.clone(),
        }
    }

    pub fn to_toml(&self) -> String {
        theme_file::render(&self.name, self.dark, &self.colors)
    }

    /// Contrast failures: (foreground token, background token, ratio).
    pub fn failures(&self) -> Vec<(&'static str, &'static str, f64)> {
        CONTRAST_PAIRS
            .iter()
            .filter_map(|&(fg, bg)| {
                let ratio = theme_file::contrast_ratio(*self.colors.get(fg)?, *self.colors.get(bg)?);
                (Wcag::of(ratio) == Wcag::Fail).then_some((fg, bg, ratio))
            })
            .collect()
    }

    /// Raises every failing pair to AA by moving the foreground color. Pairs are
    /// re-read after each change, and the pass repeats because one fix can affect another.
    /// Selection, hover, focus and link colors that go with the accent.
    pub fn shades_from_accent(&mut self) {
        let Some(&[r, g, b]) = self.colors.get("accent") else {
            return;
        };
        let base = themes::to_crisol(&self.as_theme()).with_accent(egui::Color32::from_rgb(r, g, b));
        let shades = themes::tokens_of(&base);
        self.push_undo();
        for token in ["accent_text", "selection", "hover", "focus", "link"] {
            if let Some(color) = shades.get(token) {
                self.colors.insert(token.to_owned(), *color);
            }
        }
    }

    pub fn fix_contrast(&mut self) {
        self.push_undo();
        for _ in 0..4 {
            for &(fg, bg) in &CONTRAST_PAIRS {
                let (Some(f), Some(b)) = (self.colors.get(fg).copied(), self.colors.get(bg).copied()) else {
                    continue;
                };
                if theme_file::contrast_ratio(f, b) >= 4.5 {
                    continue;
                }
                let fixed = theme_file::fix_contrast(f, b, 4.5);
                self.colors.insert(fg.to_owned(), fixed);
                // Text on the accent can be out of reach for either extreme (a mid-tone
                // accent): then the accent itself moves, never the page background. It
                // stays readable on the page: lighter on a dark page, darker on a light one.
                if bg == "accent" && theme_file::contrast_ratio(fixed, b) < 4.5 {
                    let page = self.colors.get("background").copied().unwrap_or([0; 3]);
                    let dark_page = theme_file::luminance(page) < 0.5;
                    let (text, end): ([u8; 3], [u8; 3]) = if dark_page {
                        ([0; 3], [255; 3])
                    } else {
                        ([255; 3], [0; 3])
                    };
                    let mut accent = b;
                    for step in 0..=50 {
                        let k = f64::from(step) / 50.0;
                        accent = std::array::from_fn(|i| {
                            (f64::from(b[i]) + (f64::from(end[i]) - f64::from(b[i])) * k).round() as u8
                        });
                        if theme_file::contrast_ratio(text, accent) >= 4.5 {
                            break;
                        }
                    }
                    self.colors.insert(fg.to_owned(), text);
                    self.colors.insert(bg.to_owned(), accent);
                }
            }
        }
    }

    fn push_undo(&mut self) {
        if self.undo.last() != Some(&self.colors) {
            self.undo.push(self.colors.clone());
            self.undo.truncate(100);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.colors, prev));
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.colors, next));
        }
    }
}

/// A small Ferret painted with `t`: sidebar, toolbar, list, dialog and message.
fn canvas(ui: &mut egui::Ui, t: &Theme, name: &str) {
    let size = egui::vec2(250.0, 165.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, trf!("Preview: {name}", name = name)));
    let p = ui.painter().with_clip_rect(rect);
    let at = |x: f32, y: f32, w: f32, h: f32| egui::Rect::from_min_size(rect.min + egui::vec2(x, y), egui::vec2(w, h));
    let text = |x: f32, y: f32, s: &str, color| {
        let font = crate::fonts::proportional(ui.ctx(), 10.0);
        p.text(rect.min + egui::vec2(x, y), egui::Align2::LEFT_CENTER, s, font, color);
    };
    p.rect_filled(rect, 6.0, t.background);
    p.rect_filled(at(0.0, 0.0, 66.0, size.y), 0.0, t.surface);
    p.vline(rect.left() + 66.0, rect.y_range(), egui::Stroke::new(1.0, t.border));
    for (i, place) in ["Home", tr("Pictures"), tr("Music")].into_iter().enumerate() {
        let y = 14.0 + 17.0 * i as f32;
        if i == 1 {
            p.rect_filled(at(3.0, y - 8.0, 60.0, 16.0), 4.0, t.selection);
        }
        text(9.0, y, place, if i == 1 { t.text } else { t.text_muted });
    }
    p.rect_filled(at(72.0, 6.0, 110.0, 16.0), 4.0, t.sunken);
    text(78.0, 14.0, tr("Home / Pictures"), t.text_muted);
    p.rect_filled(at(188.0, 6.0, 56.0, 16.0), 4.0, t.accent);
    text(204.0, 14.0, tr("New"), t.accent_text);
    for (i, (file, size)) in [
        ("beach.jpg", "2 MB"),
        ("trip.mp4", "80 MB"),
        ("notes.md", "3 KB"),
        ("old.zip", "9 MB"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 36.0 + 17.0 * i as f32;
        match i {
            0 => _ = p.rect_filled(at(70.0, y - 8.0, 176.0, 16.0), 4.0, t.selection),
            1 => _ = p.rect_filled(at(70.0, y - 8.0, 176.0, 16.0), 4.0, t.hover),
            _ => {}
        }
        text(78.0, y, file, t.text);
        text(208.0, y, size, t.text_muted);
    }
    p.rect(
        at(84.0, 98.0, 150.0, 38.0),
        6.0,
        t.surface_raised,
        egui::Stroke::new(1.0, t.border),
        egui::StrokeKind::Inside,
    );
    text(92.0, 110.0, tr("Delete 2 files?"), t.text);
    text(92.0, 125.0, "Delete", t.danger);
    text(134.0, 125.0, tr("Learn more"), t.link);
    p.circle_filled(rect.min + egui::vec2(78.0, 152.0), 3.0, t.success);
    text(86.0, 152.0, tr("Copied"), t.text);
    p.circle_filled(rect.min + egui::vec2(134.0, 152.0), 3.0, t.warning);
    text(142.0, 152.0, name, t.text_muted);
    ui.painter().rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0, theme::current(ui.ctx()).border),
        egui::StrokeKind::Inside,
    );
}

fn label_of(token: &str) -> String {
    let mut s = token.replace('_', " ");
    if let Some(first) = s.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    s
}

impl App {
    /// The editor section of the Themes page.
    pub fn theme_editor_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let t = theme::current(&ctx);
        Label::new(tr("Theme editor")).size(Size::Sm).tone(Tone::Muted).show(ui);
        if self.theme_draft.is_none() {
            ui.horizontal(|ui| {
                if Button::new(tr("New theme from current")).show(ui).clicked() {
                    let current = theme::current(&ctx);
                    self.theme_draft = Some(Draft::from_theme(tr("My theme"), &current, None));
                    self.apply_appearance(&ctx);
                }
                self.theme_import_ui(ui);
            });
            return;
        }
        let mut changed = false;
        let mut action = None;
        if let Some(draft) = &mut self.theme_draft {
            ui.horizontal(|ui| {
                ui.label(tr("Name"));
                ui.add(crate::fonts::field(&mut draft.name).desired_width(180.0));
                let mut dark = draft.dark;
                if Switch::new(&mut dark).label(tr("Dark")).show(ui) {
                    draft.dark = dark;
                    changed = true;
                }
            });
            let before = draft.colors.clone();
            egui::Grid::new("theme-editor-grid")
                .num_columns(4)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    for (i, token) in TOKENS.iter().enumerate() {
                        let Some(rgb) = draft.colors.get_mut(*token) else {
                            continue;
                        };
                        ui.label(label_of(token));
                        ui.color_edit_button_srgb(rgb);
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
            let down = ui.input(|i| i.pointer.any_down());
            if before != draft.colors {
                if !draft.dragging {
                    let after = std::mem::replace(&mut draft.colors, before);
                    draft.push_undo();
                    draft.colors = after;
                }
                draft.dragging = down;
                changed = true;
            } else if !down {
                draft.dragging = false;
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let shown = themes::to_crisol(&draft.as_theme());
                canvas(ui, &shown, tr("Draft"));
                canvas(ui, &draft.before, tr("Before"));
                let (other, name) = if draft.dark {
                    (Theme::light(), tr("Light"))
                } else {
                    (Theme::dark(), tr("Dark"))
                };
                canvas(ui, &other.with_accent(shown.accent), name);
            });
            ui.add_space(6.0);
            Label::new(tr("Contrast (WCAG)"))
                .size(Size::Sm)
                .tone(Tone::Muted)
                .show(ui);
            for (fg, bg) in CONTRAST_PAIRS {
                let (Some(f), Some(b)) = (draft.colors.get(fg), draft.colors.get(bg)) else {
                    continue;
                };
                let ratio = theme_file::contrast_ratio(*f, *b);
                let level = Wcag::of(ratio);
                let color = if level == Wcag::Fail { t.danger } else { t.success };
                ui.label(
                    RichText::new(trf!(
                        "{label_of} on {label_of2}: {ratio}:1  {what}",
                        label_of = label_of(fg),
                        label_of2 = label_of(bg),
                        ratio = format!("{:.1}", ratio),
                        what = level.label()
                    ))
                    .color(color)
                    .size(crate::fonts::size(ui.ctx(), 12.0)),
                );
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let failing = !draft.failures().is_empty();
                if ui.add_enabled(failing, egui::Button::new(tr("Fix contrast"))).clicked() {
                    draft.fix_contrast();
                    changed = true;
                }
                if ui
                    .add_enabled(!draft.undo.is_empty(), egui::Button::new(tr("Undo")))
                    .clicked()
                {
                    draft.undo();
                    changed = true;
                }
                if ui
                    .add_enabled(!draft.redo.is_empty(), egui::Button::new(tr("Redo")))
                    .clicked()
                {
                    draft.redo();
                    changed = true;
                }
                if ui
                    .button(tr("Shades from Accent"))
                    .on_hover_text(tr("Selection, hover, focus and link colors that go with the accent"))
                    .clicked()
                {
                    draft.shades_from_accent();
                    changed = true;
                }
                if ui.button(tr("Copy as TOML")).clicked() {
                    ui.ctx().copy_text(draft.to_toml());
                    action = Some(Action::Copied);
                }
                if ui.button(tr("Save")).clicked() {
                    action = Some(Action::Save);
                }
                if ui.button(tr("Cancel")).clicked() {
                    action = Some(Action::Cancel);
                }
            });
            if !draft.failures().is_empty() {
                ui.label(
                    RichText::new(tr(
                        "Some pairs fail AA (4.5:1). You can still save, but text may be hard to read.",
                    ))
                    .color(t.warning)
                    .size(crate::fonts::size(ui.ctx(), 11.5)),
                );
            }
        }
        match action {
            Some(Action::Copied) => {
                self.toasts.info(tr("Theme copied as TOML"));
            }
            Some(Action::Cancel) => {
                self.theme_draft = None;
                changed = true;
            }
            Some(Action::Save) => self.save_draft(&ctx),
            None => {}
        }
        if changed {
            self.apply_appearance(&ctx);
        }
    }

    fn save_draft(&mut self, ctx: &egui::Context) {
        let (Some(draft), Some(dir)) = (self.theme_draft.clone(), self.themes_dir()) else {
            return;
        };
        let result = match &draft.editing {
            Some(id) => std::fs::write(dir.join(format!("{id}.toml")), draft.to_toml()).map(|()| id.clone()),
            None => theme_file::save(&dir, &draft.name, draft.dark, &draft.colors),
        };
        match result {
            Ok(id) => {
                self.theme_draft = None;
                self.reload_custom_themes();
                self.set_custom_theme(ctx, &id);
                self.toasts.success(trf!("Saved theme \"{name}\"", name = draft.name));
            }
            Err(e) => {
                self.toasts.error(trf!("Cannot save theme: {e}", e = e));
            }
        }
    }

    /// Paste a theme's TOML, preview it, then install it.
    /// Installs theme files dropped on the settings and uses the last one.
    pub fn install_theme_files(&mut self, ctx: &egui::Context, paths: &[std::path::PathBuf]) {
        let Some(dir) = self.themes_dir() else { return };
        for path in paths.iter().filter(|p| p.extension().is_some_and(|e| e == "toml")) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let small = std::fs::metadata(path).is_ok_and(|m| m.len() < 256 * 1024);
            let text = std::fs::read_to_string(path).ok().filter(|_| small);
            let result = text
                .ok_or_else(|| tr("it cannot be read").to_owned())
                .and_then(|text| theme_file::parse("dropped", &text))
                .and_then(|t| theme_file::save(&dir, &t.file.name, t.file.dark, &t.colors).map_err(|e| e.to_string()));
            match result {
                Ok(id) => {
                    self.reload_custom_themes();
                    self.set_custom_theme(ctx, &id);
                    self.toasts.success(trf!("Installed the theme {name}", name = name));
                }
                Err(e) => {
                    self.toasts.error(format!("{name}: {e}"));
                }
            }
        }
    }

    fn theme_import_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let id = egui::Id::unique("theme-import-text");
        let mut text: String = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
        let open: bool = ctx.data(|d| d.get_temp(id.with("open"))).unwrap_or(false);
        if Button::new(tr("Import…"))
            .variant(ButtonVariant::Ghost)
            .show(ui)
            .clicked()
        {
            ctx.data_mut(|d| d.insert_temp(id.with("open"), !open));
        }
        if !open {
            return;
        }
        ui.end_row();
        ui.vertical(|ui| {
            ui.label(tr("Paste the contents of a .toml theme to preview it:"));
            ui.add(
                egui::TextEdit::multiline(&mut text)
                    .desired_rows(5)
                    .desired_width(360.0)
                    .code_editor(),
            );
            match theme_file::parse("imported", &text) {
                Ok(parsed) if !text.trim().is_empty() => {
                    // Preview before applying: a card, nothing is changed yet.
                    ui.label(trf!(
                        "Preview: \"{name}\" ({x})",
                        name = parsed.file.name,
                        x = if parsed.file.dark { "dark" } else { "light" }
                    ));
                    let swatch = themes::to_crisol(&parsed);
                    ui.horizontal(|ui| {
                        for c in [swatch.background, swatch.surface, swatch.accent, swatch.text] {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(28.0, 18.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 3.0, c);
                        }
                    });
                    if ui.button(tr("Install theme")).clicked()
                        && let Some(dir) = self.themes_dir()
                    {
                        match theme_file::save(&dir, &parsed.file.name, parsed.file.dark, &parsed.colors) {
                            Ok(new_id) => {
                                self.reload_custom_themes();
                                self.toasts.success(trf!(
                                    "Installed \"{name}\" ({new_id})",
                                    name = parsed.file.name,
                                    new_id = new_id
                                ));
                                text.clear();
                                ctx.data_mut(|d| d.insert_temp(id.with("open"), false));
                            }
                            Err(e) => {
                                self.toasts.error(trf!("Cannot install theme: {e}", e = e));
                            }
                        }
                    }
                }
                Err(e) if !text.trim().is_empty() => {
                    ui.label(RichText::new(e).color(theme::current(&ctx).danger));
                }
                _ => {}
            }
        });
        ctx.data_mut(|d| d.insert_temp(id, text));
    }
}

enum Action {
    Copied,
    Save,
    Cancel,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_contrast_fix_undo_and_toml() {
        let mut draft = Draft::from_theme("T", &Theme::dark(), None);
        draft.fix_contrast();
        assert!(draft.failures().is_empty(), "{:?} {:?}", draft.failures(), draft.colors);
        draft.colors.insert("text".into(), [30, 30, 30]);
        let bg = draft.colors["background"];
        assert!(!draft.failures().is_empty(), "dark text on {bg:?} fails");
        draft.fix_contrast();
        assert!(draft.failures().is_empty());
        draft.undo();
        assert_eq!(draft.colors["text"], [30, 30, 30], "undo restores the failing color");
        draft.redo();
        assert!(draft.failures().is_empty());
        let parsed = theme_file::parse("t", &draft.to_toml()).unwrap();
        assert_eq!(parsed.colors["text"], draft.colors["text"]);
    }
}
