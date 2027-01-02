//! The interface in other languages, with [Fluent](https://projectfluent.org) files.
//!
//! The English text in the code is the text of the program and the key of its
//! translations: `i18n/es.ftl` has a message for each, whose name ends in the
//! [`key`] of the English. A text without translation is shown in English.
//!
//! Spanish is read by who speaks it; Portuguese, French, German, Italian and Chinese are
//! machine-written drafts until somebody who speaks them corrects them.
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    #[default]
    English = 0,
    Spanish = 1,
    Portuguese = 2,
    French = 3,
    German = 4,
    Italian = 5,
    /// Simplified characters.
    Chinese = 6,
}

impl Language {
    pub const ALL: [Self; 7] = [
        Self::English,
        Self::Spanish,
        Self::Portuguese,
        Self::French,
        Self::German,
        Self::Italian,
        Self::Chinese,
    ];

    /// Its name for whoever speaks it.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Spanish => "Español",
            Self::Portuguese => "Português",
            Self::French => "Français",
            Self::German => "Deutsch",
            Self::Italian => "Italiano",
            Self::Chinese => "简体中文",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Spanish => "es",
            Self::Portuguese => "pt",
            Self::French => "fr",
            Self::German => "de",
            Self::Italian => "it",
            Self::Chinese => "zh",
        }
    }

    /// Its messages; English is the text of the code and has none.
    fn source(self) -> Option<&'static str> {
        match self {
            Self::English => None,
            Self::Spanish => Some(include_str!("../i18n/es.ftl")),
            Self::Portuguese => Some(include_str!("../i18n/pt.ftl")),
            Self::French => Some(include_str!("../i18n/fr.ftl")),
            Self::German => Some(include_str!("../i18n/de.ftl")),
            Self::Italian => Some(include_str!("../i18n/it.ftl")),
            Self::Chinese => Some(include_str!("../i18n/zh.ftl")),
        }
    }

    /// `es`, `es_AR.UTF-8`, `en-US`… Chinese only in simplified characters.
    pub fn from_code(code: &str) -> Option<Self> {
        let mut parts = code.split(['-', '_', '.', '@']);
        let main = parts.next()?.to_ascii_lowercase();
        let traditional = parts.any(|p| ["tw", "hk", "mo", "hant"].contains(&p.to_ascii_lowercase().as_str()));
        if main == "zh" && traditional {
            return None;
        }
        Self::ALL.into_iter().find(|l| l.code() == main)
    }

    /// What the system speaks; English when Ferret does not speak it.
    pub fn of_system() -> Self {
        sys_locale::get_locale()
            .and_then(|l| Self::from_code(&l))
            .unwrap_or_default()
    }

    /// The language of a setting: a code, or empty for the one of the system.
    pub fn of_setting(setting: &str) -> Self {
        Self::from_code(setting).unwrap_or_else(Self::of_system)
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(language: Language) {
    CURRENT.store(language as u8, Ordering::Relaxed);
}

pub fn current() -> Language {
    let at = usize::from(CURRENT.load(Ordering::Relaxed));
    Language::ALL.get(at).copied().unwrap_or_default()
}

/// The number at the end of the name of a message: FNV-1a of the English text.
pub fn key(english: &str) -> u32 {
    english.bytes().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

struct Catalog {
    bundle: FluentBundle<FluentResource>,
    names: HashMap<u32, String>,
    /// Texts without parts to fill in, ready to show.
    plain: HashMap<u32, String>,
}

impl Catalog {
    fn read(language: Language, source: &str) -> Self {
        // A mistake in a message leaves out that message; a test looks for them.
        let resource = match FluentResource::try_new(source.to_owned()) {
            Ok(resource) => resource,
            Err((resource, errors)) => {
                log::error!("translations: {errors:?}");
                resource
            }
        };
        let mut names = HashMap::new();
        for line in source.lines() {
            if let Some((name, _)) = line.split_once(" =")
                && let Some((_, number)) = name.rsplit_once('-')
                && let Ok(number) = u32::from_str_radix(number, 16)
            {
                names.insert(number, name.to_owned());
            }
        }
        let mut bundle = FluentBundle::new_concurrent(language.code().parse().into_iter().collect());
        // The marks around each part are for mixing directions; fonts draw them as boxes.
        bundle.set_use_isolating(false);
        if let Err(errors) = bundle.add_resource(resource) {
            log::error!("translations: {errors:?}");
        }
        let mut catalog = Self {
            bundle,
            names,
            plain: HashMap::new(),
        };
        let plain = catalog.names.keys().filter_map(|k| Some((*k, catalog.fill(*k, None)?)));
        catalog.plain = plain.collect();
        catalog
    }

    fn fill(&self, key: u32, args: Option<&FluentArgs<'_>>) -> Option<String> {
        let pattern = self.bundle.get_message(self.names.get(&key)?)?.value()?;
        let mut errors = Vec::new();
        let text = self.bundle.format_pattern(pattern, args, &mut errors);
        errors.is_empty().then(|| text.into_owned())
    }
}

fn catalog() -> Option<&'static Catalog> {
    static READ: [OnceLock<Catalog>; Language::ALL.len()] = [const { OnceLock::new() }; Language::ALL.len()];
    let language = current();
    let source = language.source()?;
    let read = READ.get(language as usize)?;
    Some(read.get_or_init(|| Catalog::read(language, source)))
}

/// `english` in the language of the interface.
pub fn tr(english: &'static str) -> &'static str {
    let found = catalog().and_then(|c| c.plain.get(&key(english)));
    found.map_or(english, String::as_str)
}

/// Marks a constant to be translated where it is shown, with [`tr`].
pub const fn later(english: &'static str) -> &'static str {
    english
}

/// [`tr`] for texts that are not in the code as they are, like an error passed along.
pub fn tr_any(english: &str) -> Cow<'_, str> {
    let found = catalog().and_then(|c| c.plain.get(&key(english)));
    found.map_or(Cow::Borrowed(english), |t| Cow::Borrowed(t.as_str()))
}

/// `english` with its `{parts}` filled in. Use [`trf!`](crate::trf).
pub fn fill(english: &'static str, parts: &[(&'static str, String)]) -> String {
    if let Some(catalog) = catalog() {
        let mut args = FluentArgs::new();
        for (name, value) in parts {
            // Numbers choose the plural.
            match value.parse::<i64>() {
                Ok(n) if n.to_string() == *value => args.set(*name, n),
                _ => args.set(*name, value.as_str()),
            }
        }
        if let Some(text) = catalog.fill(key(english), Some(&args)) {
            return text;
        }
    }
    let mut out = String::with_capacity(english.len() + 16);
    let mut rest = english;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, after)) = after.split_once('}') else {
            out.push('{');
            rest = after;
            continue;
        };
        if let Some((_, value)) = parts.iter().find(|(n, _)| *n == name) {
            out.push_str(value);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `trf!("Copied {n} files", n = count)`: `format!` in the language of the interface.
#[macro_export]
macro_rules! trf {
    ($english:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::fill($english, &[$((stringify!($name), ($value).to_string())),*])
    };
}

/// Whether every message of every language can be read; for the tests.
pub fn check() -> Result<(), String> {
    for language in Language::ALL {
        let Some(source) = language.source() else {
            continue;
        };
        let code = language.code();
        FluentResource::try_new(source.to_owned()).map_err(|(_, errors)| format!("{code}: {errors:?}"))?;
        let catalog = Catalog::read(language, source);
        let wrong: Vec<&String> = catalog
            .names
            .values()
            .filter(|n| catalog.bundle.get_message(n).and_then(|m| m.value()).is_none())
            .collect();
        if !wrong.is_empty() {
            return Err(format!("{code}: {wrong:?}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_of_the_system() {
        assert_eq!(Language::from_code("es_AR.UTF-8"), Some(Language::Spanish));
        assert_eq!(Language::from_code("en-GB"), Some(Language::English));
        assert_eq!(Language::from_code("pt_BR.UTF-8"), Some(Language::Portuguese));
        assert_eq!(Language::from_code("de-CH"), Some(Language::German));
        assert_eq!(Language::from_code("zh-Hans-CN"), Some(Language::Chinese));
        assert_eq!(Language::from_code("zh_TW.UTF-8"), None);
        assert_eq!(Language::from_code("zh-Hant-HK"), None);
        assert_eq!(Language::from_code("ja"), None);
    }

    #[test]
    fn each_language_has_its_own_number() {
        for (at, language) in Language::ALL.into_iter().enumerate() {
            assert_eq!(language as usize, at);
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
    }

    #[test]
    fn english_fills_its_parts() {
        let name = "a{b}.txt";
        assert_eq!(trf!("{n} copies of {name}", n = 2, name = name), "2 copies of a{b}.txt");
    }

    #[test]
    fn plurals_and_numbers_as_text() {
        let name = format!("files-{:08x}", key("{n} files"));
        let source = format!("{name} = {{ $n ->\n    [one] {{ $n }} archivo\n   *[other] {{ $n }} archivos\n}}\n");
        let c = Catalog::read(Language::Spanish, &source);
        let fill = |n: i64| c.fill(key("{n} files"), Some(&FluentArgs::from_iter([("n", n)])));
        assert_eq!(fill(1).as_deref(), Some("1 archivo"));
        assert_eq!(fill(12000).as_deref(), Some("12000 archivos"));
        assert!(c.plain.is_empty(), "it needs a number");
    }
}
