//! Forms that an action shows before it runs (`[[actions.fields]]`, API 4). Ferret checks
//! what is typed, and the plugin gets values of the right type.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::manifest::is_valid_id;
use crate::protocol::ControlOption;

pub(crate) const MAX_FIELDS: usize = 20;
/// Longest text of a field, in characters.
pub const MAX_FIELD_TEXT: usize = 4096;
const MAX_RANGES: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    /// Not shown while it is typed.
    Password,
    Number,
    /// One of a list.
    Select,
    Checkbox,
    /// Pages of a document: `1-3, 5, 8-`.
    PageRange,
}

/// A number of a manifest. Two are equal when they are written the same.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Number(pub f64);

impl PartialEq for Number {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Eq for Number {}

/// What a field has when the form opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FieldStart {
    Flag(bool),
    Number(Number),
    Text(String),
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    /// Its name in `form`.
    pub id: String,
    #[serde(rename = "type")]
    pub kind: FieldKind,
    pub label: String,
    /// The label in other languages, by code: `{ es = "…" }`.
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    /// A line under the field that explains it.
    #[serde(default)]
    pub help: Option<String>,
    #[serde(default)]
    pub helps: BTreeMap<String, String>,
    /// For `select`.
    #[serde(default)]
    pub options: Vec<ControlOption>,
    #[serde(default)]
    pub value: Option<FieldStart>,
    /// It cannot be left empty. A checkbox can always be off.
    #[serde(default = "yes")]
    pub required: bool,
    /// For `number`.
    #[serde(default)]
    pub min: Option<Number>,
    #[serde(default)]
    pub max: Option<Number>,
    /// For `number`: without decimals.
    #[serde(default)]
    pub whole: bool,
}

/// Why what was typed is not right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FieldError {
    Missing,
    NotANumber,
    NotWhole,
    Under(f64),
    Over(f64),
    NotPages,
    TooLong,
    NotAnOption,
}

/// A value of a form, as the plugin gets it.
#[derive(Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum FormValue {
    Flag(bool),
    Whole(i64),
    Number(f64),
    Text(String),
    /// First and last page, from 1. Without a last one, to the end. None: all the pages.
    Pages(Vec<(u32, Option<u32>)>),
    /// Left empty.
    Nothing,
}

/// A form that was filled in. It may have passwords, so it is never written in a log.
#[derive(Clone, Default, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Form(pub BTreeMap<String, FormValue>);

impl std::fmt::Debug for Form {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Form({} fields)", self.0.len())
    }
}

impl Field {
    pub fn label_in(&self, language: &str) -> &str {
        self.labels.get(language).unwrap_or(&self.label)
    }

    pub fn help_in(&self, language: &str) -> Option<&str> {
        let help = self.help.as_deref()?;
        Some(self.helps.get(language).map_or(help, String::as_str))
    }

    /// What it has when the form opens, as it would be typed. A checkbox is `true` or
    /// nothing, and a list has the id of its option.
    pub fn start(&self) -> String {
        match &self.value {
            Some(FieldStart::Flag(on)) => if *on { "true" } else { "" }.to_owned(),
            Some(FieldStart::Number(n)) => n.0.to_string(),
            Some(FieldStart::Text(text)) => text.clone(),
            None if self.kind == FieldKind::Select => self.options.first().map(|o| o.id.clone()).unwrap_or_default(),
            None => String::new(),
        }
    }

    /// The value of what was typed.
    pub fn read(&self, typed: &str) -> Result<FormValue, FieldError> {
        if typed.chars().count() > MAX_FIELD_TEXT {
            return Err(FieldError::TooLong);
        }
        match self.kind {
            FieldKind::Checkbox => return Ok(FormValue::Flag(typed == "true")),
            // As it is: a space may be part of it.
            FieldKind::Password if typed.is_empty() && self.required => return Err(FieldError::Missing),
            FieldKind::Password => return Ok(FormValue::Text(typed.to_owned())),
            _ => {}
        }
        let typed = typed.trim();
        if typed.is_empty() {
            return match self.kind {
                _ if self.required => Err(FieldError::Missing),
                FieldKind::PageRange => Ok(FormValue::Pages(Vec::new())),
                FieldKind::Text => Ok(FormValue::Text(String::new())),
                _ => Ok(FormValue::Nothing),
            };
        }
        match self.kind {
            FieldKind::Number => self.read_number(typed),
            FieldKind::PageRange => read_pages(typed).map(FormValue::Pages).ok_or(FieldError::NotPages),
            FieldKind::Select if !self.options.iter().any(|o| o.id == typed) => Err(FieldError::NotAnOption),
            _ => Ok(FormValue::Text(typed.chars().filter(|c| !c.is_control()).collect())),
        }
    }

    fn read_number(&self, typed: &str) -> Result<FormValue, FieldError> {
        // Many languages write 1,5.
        let typed = typed.replace(',', ".");
        let number: f64 = typed.parse().map_err(|_| FieldError::NotANumber)?;
        if !number.is_finite() {
            return Err(FieldError::NotANumber);
        }
        if let Some(min) = self.min.filter(|min| number < min.0) {
            return Err(FieldError::Under(min.0));
        }
        if let Some(max) = self.max.filter(|max| number > max.0) {
            return Err(FieldError::Over(max.0));
        }
        if !self.whole {
            return Ok(FormValue::Number(number));
        }
        // Up to here every whole number has its place in 64 bits.
        if number.fract() != 0.0 || number.abs() > 9_007_199_254_740_992.0 {
            return Err(FieldError::NotWhole);
        }
        Ok(FormValue::Whole(number as i64))
    }

    fn check(&self) -> Result<(), String> {
        let wrong = |what: &str| Err(format!("field \"{}\" {what}", self.id));
        if self.kind == FieldKind::Select && self.options.is_empty() {
            return wrong("has no options");
        }
        let limits = [self.min, self.max];
        if limits.iter().flatten().any(|n| !n.0.is_finite()) || matches!(limits, [Some(a), Some(b)] if a.0 > b.0) {
            return wrong("has limits that no number fits in");
        }
        if self.kind == FieldKind::Password && self.value.is_some() {
            return wrong("is a password with a value");
        }
        let fits = match (&self.value, self.kind) {
            (None, _) => true,
            (Some(FieldStart::Flag(_)), kind) => kind == FieldKind::Checkbox,
            (Some(_), FieldKind::Checkbox) => false,
            (Some(FieldStart::Number(_)), kind) if kind != FieldKind::Number => false,
            _ => self.start().is_empty() || self.read(&self.start()).is_ok(),
        };
        if fits {
            Ok(())
        } else {
            wrong("begins with a value it cannot have")
        }
    }
}

/// `1-3, 5, 8-` as the first and the last of each.
fn read_pages(typed: &str) -> Option<Vec<(u32, Option<u32>)>> {
    let page = |s: &str| s.trim().parse::<u32>().ok().filter(|p| *p > 0);
    let one = |part: &str| {
        let part = part.replace(['–', '—'], "-");
        match part.split_once('-') {
            None => page(&part).map(|p| (p, Some(p))),
            Some((first, last)) if last.trim().is_empty() => Some((page(first)?, None)),
            Some((first, last)) => {
                let (first, last) = (page(first)?, page(last)?);
                (first <= last).then_some((first, Some(last)))
            }
        }
    };
    let parts: Vec<&str> = typed.split([',', ';']).filter(|p| !p.trim().is_empty()).collect();
    if parts.is_empty() || parts.len() > MAX_RANGES {
        return None;
    }
    parts.into_iter().map(one).collect()
}

/// What is wrong in the fields of an action, if anything.
pub(crate) fn check(fields: &[Field]) -> Result<(), String> {
    if fields.len() > MAX_FIELDS {
        return Err(format!("a form has at most {MAX_FIELDS} fields"));
    }
    for (i, field) in fields.iter().enumerate() {
        if !is_valid_id(&field.id) || fields[..i].iter().any(|f| f.id == field.id) {
            return Err("field ids must be different and [A-Za-z0-9_-]+".into());
        }
        field.check()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(text: &str) -> Field {
        toml::from_str(&format!("id = \"a\"\nlabel = \"A\"\n{text}")).unwrap()
    }

    #[test]
    fn numbers() {
        let f = field("type = \"number\"\nmin = 1\nmax = 100\nvalue = 2.5");
        assert_eq!(f.start(), "2.5");
        assert!(f.read(" 1,5 ") == Ok(FormValue::Number(1.5)));
        for (typed, error) in [
            ("", FieldError::Missing),
            ("x", FieldError::NotANumber),
            ("NaN", FieldError::NotANumber),
            ("inf", FieldError::NotANumber),
            ("0", FieldError::Under(1.0)),
            ("101", FieldError::Over(100.0)),
        ] {
            assert!(f.read(typed) == Err(error), "{typed}");
        }
        let f = field("type = \"number\"\nwhole = true\nrequired = false");
        assert!(f.read("1.5") == Err(FieldError::NotWhole) && f.read("1e30") == Err(FieldError::NotWhole));
        assert!(f.read("-7") == Ok(FormValue::Whole(-7)) && f.read(" ") == Ok(FormValue::Nothing));
    }

    #[test]
    fn pages() {
        let f = field("type = \"page_range\"\nrequired = false");
        let read = |s: &str| f.read(s);
        assert!(read("1-3, 5; 8-") == Ok(FormValue::Pages(vec![(1, Some(3)), (5, Some(5)), (8, None)])));
        assert!(read("2 – 4,") == Ok(FormValue::Pages(vec![(2, Some(4))])));
        assert!(read("") == Ok(FormValue::Pages(Vec::new())));
        for wrong in ["0", "3-1", "-4", "a", "1-2-3", ",", "99999999999"] {
            assert!(read(wrong) == Err(FieldError::NotPages), "{wrong}");
        }
    }

    #[test]
    fn the_others() {
        let select = field("type = \"select\"\noptions = [{ id = \"x\", label = \"X\" }]");
        assert_eq!(select.start(), "x");
        assert!(select.read("y") == Err(FieldError::NotAnOption));
        let password = field("type = \"password\"");
        assert!(password.read(" a ") == Ok(FormValue::Text(" a ".into())));
        assert!(password.read("") == Err(FieldError::Missing));
        let text = field("type = \"text\"");
        assert!(text.read(&"x".repeat(MAX_FIELD_TEXT + 1)) == Err(FieldError::TooLong));
        assert!(field("type = \"checkbox\"\nvalue = true").read("true") == Ok(FormValue::Flag(true)));
        let form = Form([("a".to_owned(), FormValue::Text("secret".into()))].into());
        assert!(!format!("{form:?}").contains("secret"));
    }

    #[test]
    fn manifests_that_make_no_sense() {
        for wrong in [
            "type = \"select\"",
            "type = \"number\"\nmin = 3\nmax = 1",
            "type = \"number\"\nmin = nan",
            "type = \"number\"\nmin = 3\nvalue = 1",
            "type = \"password\"\nvalue = \"x\"",
            "type = \"checkbox\"\nvalue = \"yes\"",
            "type = \"page_range\"\nvalue = \"x\"",
        ] {
            assert!(check(&[field(wrong)]).is_err(), "{wrong}");
        }
        assert!(check(&[field("type = \"text\""), field("type = \"text\"")]).is_err());
    }
}
