//! Every text of the interface has its Spanish, and the whole window speaks it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use ferret_core::i18n::key;
use regex::Regex;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The texts in `tr("…")`, `later("…")` and `trf!("…")` of the code.
fn texts() -> BTreeMap<u32, String> {
    let call = Regex::new(r#"(?:\btr|\blater|\btrf!)\(\s*"((?:[^"\\]|\\.)*)""#).unwrap();
    let joined = Regex::new(r"\\\n\s*").unwrap();
    let mut all: BTreeMap<u32, String> = BTreeMap::new();
    for name in ["ferret-app", "ferret-core", "ferret-copy"] {
        for file in fs::read_dir(repo().join("crates").join(name).join("src")).unwrap().flatten() {
            let path = file.path();
            if path.extension().is_none_or(|e| e != "rs") || path.ends_with("i18n.rs") {
                continue;
            }
            let code = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
            for found in call.captures_iter(&code) {
                let text = joined.replace_all(&found[1], "");
                let text = text.replace("\\n", "\n").replace("\\\"", "\"").replace("\\\\", "\\");
                if let Some(other) = all.insert(key(&text), text.clone()) {
                    assert_eq!(other, text, "two texts with the same key");
                }
            }
        }
    }
    all
}

/// The words that start a name, readable in the file: `copied-n-files-1a2b3c4d`.
fn name_of(text: &str) -> String {
    let words = text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty());
    let slug: Vec<String> = words.take(5).map(str::to_lowercase).collect();
    let slug = slug.join("-");
    let first = slug.starts_with(|c: char| c.is_ascii_alphabetic());
    format!("{}{slug}-{:08x}", if first { "" } else { "t-" }, key(text))
}

/// `i18n/en.ftl` is what a translator starts from. `UPDATE_TEXTS=1` writes it again.
#[test]
fn the_english_file_has_every_text() {
    let mut out = String::from("# Every text of Ferret. Copy this file to translate it: see docs/develop/translating.md.\n");
    let part = Regex::new(r"\{(\w+)\}").unwrap();
    for text in texts().into_values().collect::<std::collections::BTreeSet<_>>() {
        let value = part.replace_all(&text, "{ $$$1 }");
        // Fluent trims spaces and lines at the ends: those go in quotes.
        let edge = |c: char| c == ' ' || c == '\n';
        let quoted = value.starts_with(edge) || value.ends_with(edge) || value.contains('\n');
        let value = if quoted {
            let start = value.len() - value.trim_start_matches(edge).len();
            let end = value.trim_end_matches(edge).len();
            let q = |s: &str| if s.is_empty() { String::new() } else { format!("{{ \"{}\" }}", s.replace('\n', "\\u000A")) };
            format!("{}{}{}", q(&value[..start]), value[start..end].replace('\n', "{ \"\\u000A\" }"), q(&value[end..]))
        } else {
            value.into_owned()
        };
        out += &format!("{} = {value}\n", name_of(&text));
    }
    let file = repo().join("crates/ferret-core/i18n/en.ftl");
    if std::env::var_os("UPDATE_TEXTS").is_some() {
        fs::write(&file, &out).unwrap();
    }
    let now = fs::read_to_string(&file).unwrap_or_default().replace("\r\n", "\n");
    assert!(now == out, "new texts: UPDATE_TEXTS=1 cargo test -p ferret-app --test translations");
}
