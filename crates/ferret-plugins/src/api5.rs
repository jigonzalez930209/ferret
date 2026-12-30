//! API 5: plugins that say more of the files (columns, small pictures, their text), turn a
//! format into another, and give places that are browsed as folders.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::manifest::{Manifest, PluginError, is_valid_id};
use crate::protocol::{ImageFrame, Progress, sanitize_text};
use crate::runner::Plugin;

/// The most columns, places and conversions of one plugin.
const MAX_OF_EACH: usize = 32;
/// The most files asked about at once.
pub const FILES_AT_ONCE: usize = 200;
const MAX_CELL: usize = 200;
const MAX_ITEMS: usize = 100_000;

fn in_language<'a>(titles: &'a BTreeMap<String, String>, title: &'a str, language: &str) -> &'a str {
    titles.get(language).map_or(title, String::as_str)
}

fn has(extensions: &[String], name: &str) -> bool {
    let name = name.to_lowercase();
    extensions.iter().any(|e| {
        let rest = name.strip_suffix(&e.to_lowercase());
        rest.is_some_and(|r| r.len() > 1 && r.ends_with('.'))
    })
}

/// A column that the list may have (`files/columns`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub titles: BTreeMap<String, String>,
    /// The files it says something of, by their extensions.
    pub extensions: Vec<String>,
    /// Its values go on the right, as numbers do.
    #[serde(default)]
    pub right: bool,
}

impl Column {
    pub fn title_in(&self, language: &str) -> &str {
        in_language(&self.titles, &self.title, language)
    }

    pub fn takes(&self, name: &str) -> bool {
        has(&self.extensions, name)
    }
}

/// A place that is browsed as a folder (`place/list`, `place/get`, `place/put`…).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginPlace {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub titles: BTreeMap<String, String>,
    /// Lucide icon name.
    #[serde(default)]
    pub icon: Option<String>,
    /// Files can be put in it, renamed and deleted.
    #[serde(default)]
    pub writes: bool,
}

impl PluginPlace {
    pub fn title_in(&self, language: &str) -> &str {
        in_language(&self.titles, &self.title, language)
    }
}

/// What turns some formats into others (`convert/run`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Converter {
    pub from: Vec<String>,
    pub to: Vec<String>,
}

/// What a column has for a file: a text, and what it is sorted by when that is a number.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(from = "RawValue")]
pub struct Value {
    pub text: String,
    pub number: Option<f64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawValue {
    Number(f64),
    Text(String),
    Both { text: String, sort: f64 },
    Nothing(()),
}

impl From<RawValue> for Value {
    fn from(raw: RawValue) -> Self {
        let clean = |text: String| sanitize_text(text, MAX_CELL).replace(['\n', '\r', '\t', '\u{c}'], " ");
        let (text, number) = match raw {
            RawValue::Number(n) => (n.to_string(), Some(n)),
            RawValue::Text(text) => (clean(text), None),
            RawValue::Both { text, sort } => (clean(text), Some(sort)),
            RawValue::Nothing(_) => (String::new(), None),
        };
        Self {
            text,
            number: number.filter(|n| n.is_finite()),
        }
    }
}

/// Something in a place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PlaceItem {
    pub name: String,
    pub folder: bool,
    pub size: u64,
    /// Seconds since 1970.
    pub modified: Option<u64>,
}

/// One name, which cannot take anybody to another folder.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\'])
        && !name.contains(char::is_control)
}

impl Manifest {
    /// What is wrong in the parts of API 5, if anything.
    pub(crate) fn check_api_5(&self) -> Result<(), String> {
        let used = [
            ("columns", self.columns.len()),
            ("thumbnails", self.thumbnails.len()),
            ("text", self.text.len()),
            ("places", self.places.len()),
            ("converters", self.converters.len()),
        ];
        if self.api < 5
            && let Some((key, _)) = used.iter().find(|(_, n)| *n > 0)
        {
            return Err(format!("\"{key}\" needs api = 5"));
        }
        for (key, n) in [used[0], used[3], used[4]] {
            if n > MAX_OF_EACH {
                return Err(format!("at most {MAX_OF_EACH} {key}"));
            }
        }
        let columns = self.columns.iter().map(|c| ("column", &c.id));
        let places = self.places.iter().map(|p| ("place", &p.id));
        let mut seen = BTreeSet::new();
        for (what, id) in columns.chain(places) {
            if !is_valid_id(id) || !seen.insert((what, id)) {
                return Err(format!("{what} ids must be different and [A-Za-z0-9_-]+"));
            }
        }
        if self.columns.iter().any(|c| c.extensions.is_empty()) {
            return Err("a column says which extensions it is for".into());
        }
        // The name of the new file is made with it.
        let plain = |e: &String| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric());
        for converter in &self.converters {
            if converter.from.is_empty() || converter.to.is_empty() || !converter.to.iter().all(plain) {
                return Err("a converter says from and to which extensions".into());
            }
        }
        Ok(())
    }

    /// Whether it gives the small picture of a file with this name.
    pub fn draws(&self, name: &str) -> bool {
        has(&self.thumbnails, name)
    }

    /// Whether it reads the text of a file with this name.
    pub fn reads(&self, name: &str) -> bool {
        has(&self.text, name)
    }

    /// What a file with this name can be turned into.
    pub fn turns_into(&self, name: &str) -> BTreeSet<&str> {
        let right = self.converters.iter().filter(|c| has(&c.from, name));
        let all = right.flat_map(|c| c.to.iter().map(String::as_str));
        all.filter(|to| !has(&[(*to).to_owned()], name)).collect()
    }
}

impl Plugin {
    /// `files/columns`: what the columns `ids` have for some files of one folder, by name.
    pub fn columns_of(
        &self,
        folder: &Path,
        names: &[String],
        ids: &[String],
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<BTreeMap<String, BTreeMap<String, Value>>, PluginError> {
        let names = names.get(..FILES_AT_ONCE).unwrap_or(names);
        let params = serde_json::json!({"path": folder, "names": names, "columns": ids});
        let read: Vec<PathBuf> = names.iter().map(|n| folder.join(n)).collect();
        let mut found = self
            .call_watched("files/columns", params, &read, &[], timeout, watch)?
            .columns;
        found.retain(|name, _| names.contains(name));
        for values in found.values_mut() {
            values.retain(|id, _| ids.contains(id));
        }
        Ok(found)
    }

    /// `thumbnail/render`: a picture of the file that fits in `size` pixels.
    pub fn thumbnail(&self, path: &Path, size: u32, timeout: Duration) -> Result<ImageFrame, PluginError> {
        let params = serde_json::json!({"path": path, "size": size});
        let response = self.call_on("thumbnail/render", params, &[path.to_path_buf()], &[], timeout)?;
        let missing = || PluginError::Protocol("the answer has no picture".into());
        response.frames.into_iter().next().ok_or_else(missing)
    }

    /// `text/extract`: what the file says. Empty when it has no text.
    pub fn text_of(
        &self,
        path: &Path,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<String, PluginError> {
        let params = serde_json::json!({"path": path});
        let read = [path.to_path_buf()];
        let response = self.call_watched("text/extract", params, &read, &[], timeout, watch)?;
        Ok(response.text.unwrap_or_default())
    }

    /// An empty folder where it can write whatever it has been allowed, for one call.
    pub fn scratch(&self) -> std::io::Result<Scratch> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let base = match &self.data {
            Some(data) => data.join("tmp"),
            None => crate::sandbox::frames_dir(),
        };
        std::fs::create_dir_all(&base)?;
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = base.join(format!("out-{}-{n}", std::process::id()));
        std::fs::create_dir(&dir)?;
        Ok(Scratch(dir))
    }

    /// `convert/run`: `path` written in another format as `out`, a new file in [`Self::scratch`].
    pub fn convert(
        &self,
        path: &Path,
        to: &str,
        out: &Path,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<(), PluginError> {
        let params = serde_json::json!({"path": path, "to": to, "out": out});
        let read = [path.to_path_buf()];
        self.call_watched("convert/run", params, &read, &[], timeout, watch)?;
        // Not through a link, which could be any file of the user.
        if out.symlink_metadata().is_ok_and(|m| m.is_file()) {
            Ok(())
        } else {
            Err(PluginError::Protocol("the new file was not made".into()))
        }
    }

    /// `place/list`: what is in a folder of a place, `""` for the first one.
    pub fn place_list(&self, place: &str, inner: &str, timeout: Duration) -> Result<Vec<PlaceItem>, PluginError> {
        let params = serde_json::json!({"place": place, "path": inner});
        let mut items = self.call("place/list", params, timeout)?.items;
        items.retain(|i| is_name(&i.name));
        items.truncate(MAX_ITEMS);
        let mut seen = BTreeSet::new();
        items.retain(|i| seen.insert(i.name.clone()));
        Ok(items)
    }

    /// `place/get`: a file of the place, written as `out`, a new file in [`Self::scratch`].
    pub fn place_get(
        &self,
        place: &str,
        inner: &str,
        out: &Path,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<(), PluginError> {
        let params = serde_json::json!({"place": place, "path": inner, "out": out});
        self.call_watched("place/get", params, &[], &[], timeout, watch)?;
        // Not through a link, which could be any file of the user.
        if out.symlink_metadata().is_ok_and(|m| m.is_file()) {
            Ok(())
        } else {
            Err(PluginError::Protocol("the file did not come".into()))
        }
    }

    /// `place/put`: a file of the computer, written in the place as `inner`.
    pub fn place_put(
        &self,
        place: &str,
        file: &Path,
        inner: &str,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<(), PluginError> {
        let params = serde_json::json!({"place": place, "path": inner, "file": file});
        self.call_watched("place/put", params, &[file.to_path_buf()], &[], timeout, watch)?;
        Ok(())
    }

    /// `place/folder`, `place/delete` and `place/rename`.
    pub fn place_change(&self, place: &str, change: &PlaceChange, timeout: Duration) -> Result<(), PluginError> {
        let (method, params) = match change {
            PlaceChange::Folder(path) => ("place/folder", serde_json::json!({"place": place, "path": path})),
            PlaceChange::Delete(path) => ("place/delete", serde_json::json!({"place": place, "path": path})),
            PlaceChange::Rename(path, name) if is_name(name) => (
                "place/rename",
                serde_json::json!({"place": place, "path": path, "name": name}),
            ),
            PlaceChange::Rename(..) => return Err(PluginError::Protocol("that is not a name".into())),
        };
        self.call(method, params, timeout).map(|_| ())
    }
}

/// It goes away with what it has inside.
#[derive(Debug)]
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            log::debug!("{} stays: {e}", self.0.display());
        }
    }
}

/// What can be done in a place that writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceChange {
    Folder(String),
    Delete(String),
    Rename(String, String),
}
