//! Every text of the interface is in every language, and the whole window speaks them.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use ferret_core::i18n::{Language, key};
use regex::Regex;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A text of the code, and whether it has `{parts}` to fill in.
struct Text {
    english: String,
    filled: bool,
}

/// The texts in `tr("…")`, `later("…")` and `trf!("…")` of the code.
fn texts() -> BTreeMap<u32, Text> {
    let call = Regex::new(r#"(\btr|\blater|\btrf!)\(\s*"((?:[^"\\]|\\(?s:.))*)""#).unwrap();
    let joined = Regex::new(r"\\\n\s*").unwrap();
    let mut all: BTreeMap<u32, Text> = BTreeMap::new();
    for name in ["ferret-app", "ferret-core", "ferret-copy"] {
        for path in sources(&repo().join("crates").join(name).join("src")) {
            if path.extension().is_none_or(|e| e != "rs") || path.ends_with("i18n.rs") {
                continue;
            }
            let code = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
            for found in call.captures_iter(&code) {
                let text = joined.replace_all(&found[2], "");
                let text = text.replace("\\n", "\n").replace("\\\"", "\"").replace("\\\\", "\\");
                let new = Text {
                    english: text.clone(),
                    filled: &found[1] == "trf!",
                };
                if let Some(other) = all.insert(key(&text), new) {
                    assert_eq!(other.english, text, "two texts with the same key");
                }
            }
        }
    }
    all
}

/// Every file under `dir`, submodules included (`app/ops.rs`, `views/list.rs`…).
fn sources(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(sources(&path));
        } else {
            out.push(path);
        }
    }
    out
}

/// The words that start a name, readable in the file: `copied-n-files-1a2b3c4d`.
fn name_of(text: &str) -> String {
    let words = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty());
    let slug: Vec<String> = words.take(5).map(str::to_lowercase).collect();
    let slug = slug.join("-");
    let first = slug.starts_with(|c: char| c.is_ascii_alphabetic());
    format!("{}{slug}-{:08x}", if first { "" } else { "t-" }, key(text))
}

/// `i18n/en.ftl` is what a translator starts from. `UPDATE_TEXTS=1` writes it again.
#[test]
fn the_english_file_has_every_text() {
    let mut out =
        String::from("# Every text of Ferret. Copy this file to translate it: see docs/develop/translating.md.\n");
    let part = Regex::new(r"\{(\w+)\}").unwrap();
    let mut all: Vec<Text> = texts().into_values().collect();
    all.sort_by(|a, b| a.english.cmp(&b.english));
    for Text { english: text, filled } in all {
        let value = if filled {
            part.replace_all(&text, "{ $$$1 }").into_owned()
        } else {
            text.chars()
                .map(|c| match c {
                    '{' | '}' => format!("{{ \"{c}\" }}"),
                    c => c.to_string(),
                })
                .collect()
        };
        // Fluent trims spaces and lines at the ends: those go in quotes.
        let edge = |c: char| c == ' ' || c == '\n';
        let quoted = value.starts_with(edge) || value.ends_with(edge) || value.contains('\n');
        let value = if quoted {
            let start = value.len() - value.trim_start_matches(edge).len();
            let end = value.trim_end_matches(edge).len();
            let q = |s: &str| {
                if s.is_empty() {
                    String::new()
                } else {
                    format!("{{ \"{}\" }}", s.replace('\n', "\\u000A"))
                }
            };
            format!(
                "{}{}{}",
                q(&value[..start]),
                value[start..end].replace('\n', "{ \"\\u000A\" }"),
                q(&value[end..])
            )
        } else {
            value
        };
        out += &format!("{} = {value}\n", name_of(&text));
    }
    let file = repo().join("crates/ferret-core/i18n/en.ftl");
    if std::env::var_os("UPDATE_TEXTS").is_some() {
        fs::write(&file, &out).unwrap();
    }
    let now = fs::read_to_string(&file).unwrap_or_default().replace("\r\n", "\n");
    assert!(
        now == out,
        "new texts: UPDATE_TEXTS=1 cargo test -p ferret-app --test translations"
    );
}

/// The names of the messages of a file, with the `$parts` each one uses.
fn messages(source: &str) -> BTreeMap<String, std::collections::BTreeSet<String>> {
    let name = Regex::new(r"^([a-z][a-z0-9-]*) =").unwrap();
    let part = Regex::new(r"\$(\w+)").unwrap();
    let mut all: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
    let mut last = String::new();
    for line in source.lines().filter(|l| !l.starts_with('#')) {
        if let Some(found) = name.captures(line) {
            last = found[1].to_owned();
            assert!(all.insert(last.clone(), Default::default()).is_none(), "{last} twice");
        }
        let parts = part.captures_iter(line).map(|p| p[1].to_owned());
        all.entry(last.clone()).or_default().extend(parts);
    }
    all
}

#[test]
fn every_language_has_every_text_with_its_parts() {
    let read = |lang: &str| {
        let file = repo().join("crates/ferret-core/i18n").join(format!("{lang}.ftl"));
        fs::read_to_string(file).unwrap()
    };
    let english = messages(&read("en"));
    for language in Language::ALL.into_iter().skip(1) {
        let code = language.code();
        let other = messages(&read(code));
        let missing: Vec<_> = english.keys().filter(|k| !other.contains_key(*k)).collect();
        let extra: Vec<_> = other.keys().filter(|k| !english.contains_key(*k)).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "{code}: missing {missing:?}, unused {extra:?}"
        );
        for (name, parts) in &english {
            assert_eq!(parts, &other[name], "{code}: {name}");
        }
    }
    ferret_core::i18n::check().unwrap();
}

/// The window in Spanish, then in the others. The language is one for the whole program, so this is the only
/// test here that opens a window.
#[test]
fn the_window_speaks_each_language() {
    use crisol::egui;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use ferret_app::App;
    use ferret_app::commands::Command;

    let tmp = tempfile::tempdir().unwrap();
    let folder = tmp.path().join("cosas");
    fs::create_dir_all(folder.join("dentro")).unwrap();
    fs::write(folder.join("uno.txt"), "1").unwrap();
    let config = tmp.path().join("config");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("settings.toml"), "schema = 2\nlanguage = \"es\"\n").unwrap();
    let shown = folder.clone();
    let mut h: Harness<'_, App> = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(folder), Some(config)));
    let settle = |h: &mut Harness<'_, App>| {
        for _ in 0..25 {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    };
    let shots = std::env::var_os("FERRET_SHOTS").map(PathBuf::from);
    let shoot = |h: &mut Harness<'_, App>, name: &str| {
        if let Some(dir) = &shots {
            h.render().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        }
    };
    settle(&mut h);
    assert!(h.query_by_label("Archivo").is_some(), "the menu");
    assert!(h.query_by_label("Tamaño").is_some(), "the header of the list");
    shoot(&mut h, "list");
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Command::Go(ferret_app::tab::Location::MyPc));
    settle(&mut h);
    shoot(&mut h, "mypc");
    for (page, name) in [
        (ferret_app::app::SettingsPage::General, "general"),
        (ferret_app::app::SettingsPage::Appearance, "appearance"),
        (ferret_app::app::SettingsPage::Behavior, "behavior"),
        (ferret_app::app::SettingsPage::Copy, "copy"),
        (ferret_app::app::SettingsPage::Shortcuts, "shortcuts"),
        (ferret_app::app::SettingsPage::Plugins, "plugins"),
    ] {
        h.state_mut().settings_page = page;
        h.state_mut().settings_open = true;
        settle(&mut h);
        shoot(&mut h, name);
    }
    h.state_mut().settings_open = false;
    h.state_mut().guide_open = Some(ferret_app::help::Guide::at(Some(3)));
    h.state_mut().guide_open.as_mut().unwrap().query = "carpeta personal".into();
    settle(&mut h);
    assert!(h.query_by_label_contains("Navegación, pestañas e historial").is_some());
    shoot(&mut h, "guide");
    h.state_mut().guide_open = Some(ferret_app::help::Guide::default());
    settle(&mut h);
    assert!(h.query_by_label("¿Adónde quieres ir?").is_some());
    shoot(&mut h, "map");
    for page in [2, 5, 6, 11] {
        h.state_mut().guide_open.as_mut().unwrap().page = Some(page);
        settle(&mut h);
        shoot(&mut h, &format!("guide{page}"));
    }
    h.state_mut().guide_open = None;
    h.state_mut().handle(&ctx, Command::CheatSheet);
    settle(&mut h);
    shoot(&mut h, "keys");
    h.state_mut().cheat_sheet_open = false;
    h.state_mut().palette_open = true;
    settle(&mut h);
    shoot(&mut h, "palette");
    assert!(h.query_by_label_contains("Duplicar pestaña").is_some());
    h.state_mut().palette_open = false;

    // The others, in the same window: the language is read each time it is drawn.
    for (language, file, size) in [
        (Language::Portuguese, "Arquivo", "Tamanho"),
        (Language::French, "Fichier", "Taille"),
        (Language::German, "Datei", "Größe"),
        (Language::Italian, "File", "Dimensione"),
        (Language::Chinese, "文件", "大小"),
    ] {
        let code = language.code();
        ferret_core::i18n::set(language);
        h.state_mut().handle(&ctx, Command::Go(ferret_app::tab::Location::MyPc));
        settle(&mut h);
        shoot(&mut h, &format!("{code}-mypc"));
        // A long text wraps before the preview pane, whose title starts to its right.
        if let Some(empty) = h.query_by_label_contains("WebDAV") {
            let right = empty.rect().right();
            assert!(right < 980.0, "{code}: the text without servers ends at {right}");
        }
        h.state_mut().settings_page = ferret_app::app::SettingsPage::General;
        h.state_mut().settings_open = true;
        settle(&mut h);
        shoot(&mut h, &format!("{code}-general"));
        h.state_mut().settings_open = false;
        h.state_mut()
            .handle(&ctx, Command::Go(ferret_app::tab::Location::Dir(shown.clone())));
        settle(&mut h);
        assert!(h.query_by_label(file).is_some(), "{code}: the menu");
        assert!(h.query_by_label(size).is_some(), "{code}: the header of the list");
        shoot(&mut h, &format!("{code}-list"));
    }
}
