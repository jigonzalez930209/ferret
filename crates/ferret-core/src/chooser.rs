//! What another program asks when it wants a file to open or a name to save with, and what the
//! user answers. The service of the desktop gives it to a window of Ferret as one line of JSON,
//! and reads the answer as another.
use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The argument of a window that chooses files.
pub const ARGUMENT: &str = "--choose-files";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    #[default]
    Open,
    /// A name for one file.
    Save,
    /// A folder where several files are written with their names.
    SaveMany,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// `*.png`.
    Name(String),
    /// `image/png` or `image/*`.
    Kind(String),
}

/// A kind of files that the program takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    pub name: String,
    pub rules: Vec<Rule>,
}

/// Something more that the program asks: a list, or a yes or no when it has no options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub label: String,
    /// Their ids and names.
    pub options: Vec<(String, String)>,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    pub what: What,
    pub title: String,
    /// What the button says, when the program has its own word.
    pub accept: Option<String>,
    pub multiple: bool,
    /// Folders are chosen, and not files.
    pub folders: bool,
    pub folder: Option<PathBuf>,
    /// The name offered to save.
    pub name: String,
    pub files: Vec<String>,
    pub filters: Vec<Filter>,
    /// The filter in use at the beginning.
    pub filter: usize,
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Answer {
    /// `file://` addresses, which can have any name. None: the user did not want.
    pub uris: Vec<String>,
    pub filter: Option<usize>,
    pub choices: BTreeMap<String, String>,
}

/// The address of a file. Its name can be any bytes.
pub fn uri_of(path: &std::path::Path) -> String {
    let mut out = String::from("file://");
    for b in path.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(b) {
            out.push(char::from(*b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A filter that is ready to be asked about many names.
#[derive(Debug)]
pub struct Matcher {
    names: Vec<regex::Regex>,
    kinds: Vec<String>,
}

impl Matcher {
    pub fn new(filter: &Filter) -> Self {
        let (mut names, mut kinds) = (Vec::new(), Vec::new());
        for rule in &filter.rules {
            match rule {
                Rule::Name(pattern) => match glob(pattern) {
                    Some(re) => names.push(re),
                    // One that is not understood hides nothing.
                    None => kinds.push("*/*".to_owned()),
                },
                Rule::Kind(kind) => kinds.push(kind.to_ascii_lowercase()),
            }
        }
        Self { names, kinds }
    }

    pub fn takes(&self, name: &str) -> bool {
        self.names.iter().any(|re| re.is_match(name)) || {
            let of: Vec<_> = mime_guess::from_path(name).iter_raw().collect();
            self.kinds.iter().any(|kind| match kind.as_str() {
                "*/*" | "*" | "application/octet-stream" => true,
                // Every text is one of these for the desktop.
                "text/plain" => of.iter().any(|m| m.starts_with("text/")),
                kind => match kind.strip_suffix('*') {
                    Some(family) => of.iter().any(|m| m.starts_with(family)),
                    None => of.contains(&kind),
                },
            })
        }
    }
}

/// `*.[pP][nN][gG]` as a regular expression.
fn glob(pattern: &str) -> Option<regex::Regex> {
    let mut out = String::from("^");
    let mut inside = false;
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ']' if inside => {
                inside = false;
                out.push(']');
            }
            '-' if inside => out.push('-'),
            '[' if !inside => {
                inside = true;
                out.push('[');
                if chars.next_if(|c| matches!(c, '!' | '^')).is_some() {
                    out.push('^');
                }
            }
            '*' if !inside => out.push_str(".*"),
            '?' if !inside => out.push('.'),
            c => out.push_str(&regex::escape(&c.to_string())),
        }
    }
    out.push('$');
    let mut built = regex::RegexBuilder::new(&out);
    built.case_insensitive(true).size_limit(1 << 20).build().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_have_any_name() {
        assert_eq!(uri_of("/a b/ñ#1.txt".as_ref()), "file:///a%20b/%C3%B1%231.txt");
    }

    #[test]
    fn filters_take_names_and_kinds() {
        let of = |rules: &[Rule]| {
            Matcher::new(&Filter {
                name: String::new(),
                rules: rules.to_vec(),
            })
        };
        let name = |p: &str| Rule::Name(p.into());
        let kind = |p: &str| Rule::Kind(p.into());
        let png = of(&[name("*.[pP][nN][gG]")]);
        assert!(png.takes("a.png") && png.takes("A.PNG") && !png.takes("a.pngx") && !png.takes("apng"));
        assert!(of(&[name("report-?.txt")]).takes("report-1.TXT"));
        assert!(!of(&[name("*.[!a]")]).takes("x.a") && of(&[name("*.(b)")]).takes("x.(b)"));
        assert!(of(&[name("[")]).takes("anything"), "not understood, it hides nothing");
        let images = of(&[kind("image/*")]);
        assert!(images.takes("a.jpeg") && !images.takes("a.txt") && !images.takes("noext"));
        assert!(of(&[kind("application/pdf")]).takes("a.pdf"));
        assert!(of(&[kind("text/plain")]).takes("a.rs") && of(&[kind("*/*")]).takes("noext"));
    }
}
