//! API 5 of the plugins in the window: the columns of the list, the small pictures, the text
//! for the search and the "Convert to…" menu.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use crisol::egui;
use ferret_core::columns::{self, Cell, ColumnId};
use ferret_core::entry::{Entry, SortKey};
use ferret_core::i18n::tr;
use ferret_core::net_client::{self as net, NetError};
use ferret_core::settings::ExtraColumn;
use ferret_core::undo::Step;
use ferret_core::worker::{self, Job};
use ferret_core::{image_ops, trf};
use ferret_plugins::{FILES_AT_ONCE, PlaceChange, Plugin, PluginError, Progress};

use crate::app::{App, OpDone};
use crate::commands::Command;
use crate::menu::Menu;
use crate::plugin_v3::Working;

/// Larger files are not given to be read for a search.
const MAX_READ: u64 = 256 << 20;

type Stamp = (u64, Option<SystemTime>);

fn stamp(e: &Entry) -> Stamp {
    (e.size, e.modified)
}

/// One of the columns that the list can have.
pub struct Offered {
    pub id: ColumnId,
    pub title: String,
    pub plugin: String,
    pub right: bool,
}

/// A place of a plugin in the sidebar.
pub struct Shown {
    /// Of the plugin.
    pub id: String,
    /// Its address.
    pub base: String,
    pub title: String,
    pub plugin: String,
    pub icon: &'static str,
}

fn place_base(plugin: &str, place: &str) -> String {
    format!("{}://{plugin}.{place}", net::PLACE_SCHEME)
}

fn place_icon(name: Option<&str>) -> &'static str {
    const KNOWN: [&str; 14] = [
        "box",
        "cloud",
        "container",
        "database",
        "folder-git-2",
        "git-branch",
        "globe",
        "hard-drive",
        "image",
        "layers",
        "music",
        "package",
        "server",
        "smartphone",
    ];
    KNOWN.into_iter().find(|k| Some(*k) == name).unwrap_or("plug")
}

struct Filled {
    folder: PathBuf,
    column: ColumnId,
    cells: HashMap<String, HashMap<ColumnId, Cell>>,
}

/// What the columns have been asked.
#[derive(Default)]
pub struct Extras {
    /// The plugins in use the last time.
    enabled: Vec<String>,
    asked: HashMap<(PathBuf, ColumnId), Stamp>,
    job: Option<(PathBuf, Job<Filled>)>,
    /// Looked at again then, or before when something has arrived.
    next: Option<Instant>,
    /// Folders whose order waits for the last values.
    unsorted: BTreeSet<PathBuf>,
}

/// The menu with the formats, at the pointer.
pub struct ConvertMenu {
    paths: Vec<PathBuf>,
    formats: BTreeSet<String>,
    at: egui::Pos2,
    frame: u64,
}

/// What the converters do with each file.
enum How {
    Image,
    Plugin(Box<Plugin>),
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl App {
    /// Those that may work by themselves, while the files are looked at.
    fn ready_plugins(&self) -> impl Iterator<Item = &Plugin> {
        self.enabled_plugins().filter(|p| self.may_preview(p))
    }

    /// Gives the plugins of now to the small pictures and to the search.
    pub(crate) fn share_plugins(&mut self) {
        let all: Vec<Plugin> = self.ready_plugins().cloned().collect();
        let drawers = all.iter().filter(|p| !p.manifest.thumbnails.is_empty());
        self.thumbs.set_drawers(drawers.cloned().collect());
        let readers: Vec<Plugin> = all.into_iter().filter(|p| !p.manifest.text.is_empty()).collect();
        let mut places: HashMap<String, Arc<dyn net::Place>> = HashMap::new();
        for plugin in self.enabled_plugins() {
            for place in &plugin.manifest.places {
                let title = place.title_in(ferret_core::i18n::current().code()).to_owned();
                let given = Given {
                    plugin: plugin.clone(),
                    place: place.id.clone(),
                    writes: place.writes,
                    title,
                };
                places.insert(place_base(&plugin.manifest.id, &place.id), Arc::new(given));
            }
        }
        net::set_places(places);
        if self.text_readers != readers {
            ferret_core::query::set_reader((!readers.is_empty()).then(|| reader(readers.clone())));
            self.text_readers = readers;
        }
    }

    /// The places of the plugins in use, for the sidebar.
    pub fn plugin_places(&self) -> Vec<Shown> {
        let language = ferret_core::i18n::current().code();
        let of = |p: &Plugin| {
            let row = |place: &ferret_plugins::PluginPlace| Shown {
                id: p.manifest.id.clone(),
                base: place_base(&p.manifest.id, &place.id),
                title: place.title_in(language).to_owned(),
                plugin: p.manifest.name.clone(),
                icon: place_icon(place.icon.as_deref()),
            };
            p.manifest.places.iter().map(row).collect::<Vec<_>>()
        };
        self.enabled_plugins().flat_map(of).collect()
    }

    /// Every column of the plugins in use.
    pub fn offered_columns(&self) -> Vec<Offered> {
        let language = ferret_core::i18n::current().code();
        self.ready_plugins()
            .flat_map(|p| {
                p.manifest.columns.iter().map(|c| Offered {
                    id: ColumnId::new(&format!("{}/{}", p.manifest.id, c.id)),
                    title: c.title_in(language).to_owned(),
                    plugin: p.manifest.name.clone(),
                    right: c.right,
                })
            })
            .collect()
    }

    /// The ones shown, in their order, each with its width.
    pub(crate) fn shown_columns(&self) -> Vec<(Offered, f32)> {
        if self.settings.extra_columns.is_empty() {
            return Vec::new();
        }
        let mut offered = self.offered_columns();
        let chosen = self.settings.extra_columns.iter();
        chosen
            .filter_map(|c| {
                let i = offered.iter().position(|o| o.id == c.id)?;
                Some((offered.swap_remove(i), f32::from(c.width)))
            })
            .collect()
    }

    pub(crate) fn toggle_column(&mut self, id: ColumnId) {
        let before = self.settings.extra_columns.len();
        self.settings.extra_columns.retain(|c| c.id != id);
        if self.settings.extra_columns.len() == before {
            self.settings.extra_columns.push(ExtraColumn::new(id));
        } else if self.settings.sort_key == SortKey::Column(id) {
            self.settings.sort_key = SortKey::Name;
            self.resort_all();
        }
        self.extras.next = None;
        self.save_settings();
    }

    /// Asks for what the columns have for the files in sight that nobody has asked about.
    pub(crate) fn poll_extras(&mut self, ctx: &egui::Context) {
        if self.extras.enabled != self.settings.enabled_plugins {
            self.extras.enabled = self.settings.enabled_plugins.clone();
            self.share_plugins();
        }
        let mut extras = std::mem::take(&mut self.extras);
        self.fill_columns(&mut extras, ctx);
        self.extras = extras;
    }

    fn fill_columns(&mut self, extras: &mut Extras, ctx: &egui::Context) {
        const AGAIN: Duration = Duration::from_millis(500);
        if let Some((_, job)) = &extras.job
            && let Some(filled) = job.drain().pop()
        {
            columns::learn(&filled.folder, filled.cells);
            extras.unsorted.insert(filled.folder);
            log::debug!("the column {} has more", filled.column.as_str());
            extras.job = None;
            extras.next = None;
        }
        if self.settings.extra_columns.is_empty() && extras.asked.is_empty() {
            return;
        }
        let now = Instant::now();
        if extras.next.is_some_and(|t| now < t) {
            return;
        }
        extras.next = Some(now + AGAIN);
        let shown = self.shown_columns();
        columns::use_only(&shown.iter().map(|(o, _)| o.id).collect::<Vec<_>>());
        let other = self.other.as_ref().and_then(|o| o.tabs.get(o.active));
        let tabs: Vec<_> = std::iter::once(self.tab()).chain(other).collect();
        let folders: Vec<PathBuf> = tabs
            .iter()
            .filter_map(|t| t.location.dir().map(Path::to_path_buf))
            .collect();
        columns::keep_only(&folders);
        if extras.job.as_ref().is_some_and(|(f, _)| !folders.contains(f)) {
            // Dropped, it stops.
            extras.job = None;
        }
        let asked = &mut extras.asked;
        asked.retain(|(path, id), _| {
            path.parent().is_some_and(|p| folders.iter().any(|f| f == p)) && shown.iter().any(|(o, _)| o.id == *id)
        });
        extras.unsorted.retain(|f| folders.contains(f));
        if extras.job.is_some() {
            return;
        }
        let mut wanted = None;
        'find: for (tab, folder) in tabs.iter().filter_map(|t| Some((t, t.location.dir()?))) {
            for (offered, _) in &shown {
                let (plugin, column) = offered.id.parts();
                let Some(plugin) = self.ready_plugins().find(|p| p.manifest.id == plugin) else {
                    continue;
                };
                let Some(def) = plugin.manifest.columns.iter().find(|c| c.id == column) else {
                    continue;
                };
                // Something in the cloud would be brought here.
                let new = tab.entries.iter().filter(|e| {
                    !e.is_dir()
                        && e.cloud.is_none()
                        && def.takes(&e.name)
                        && asked.get(&(e.path.clone(), offered.id)) != Some(&stamp(e))
                });
                let files: Vec<_> = new
                    .take(FILES_AT_ONCE)
                    .map(|e| (e.path.clone(), e.name.clone(), stamp(e)))
                    .collect();
                if !files.is_empty() {
                    wanted = Some((folder.to_path_buf(), offered.id, plugin.clone(), files));
                    break 'find;
                }
            }
        }
        let Some((folder, id, plugin, files)) = wanted else {
            self.sort_filled(std::mem::take(&mut extras.unsorted), ctx);
            return;
        };
        let mut names = Vec::with_capacity(files.len());
        for (path, name, stamp) in files {
            columns::forget_cell(&path, id);
            asked.insert((path, id), stamp);
            names.push(name);
        }
        let of = folder.clone();
        let job = worker::spawn("plugin-columns", self.waker.clone(), move |out, cancel| {
            let ids = [id.parts().1.to_owned()];
            let mut watch = |_: Option<Progress>| !cancel.is_cancelled();
            let answer = plugin.columns_of(&folder, &names, &ids, Duration::from_secs(60), &mut watch);
            let found = answer.unwrap_or_else(|e| {
                if !matches!(e, PluginError::Cancelled) {
                    log::warn!("the columns of {}: {e}", plugin.manifest.id);
                }
                BTreeMap::new()
            });
            let cells = found.into_iter().map(|(name, values)| {
                let value = values.into_values().next().unwrap_or_default();
                let cell = Cell {
                    text: value.text,
                    number: value.number,
                };
                (name, HashMap::from([(id, cell)]))
            });
            out.send(Filled {
                folder,
                column: id,
                cells: cells.collect(),
            });
        });
        extras.job = Some((of, job));
    }

    /// With all the values, the order and the filters that look at them are done again.
    fn sort_filled(&mut self, folders: BTreeSet<PathBuf>, ctx: &egui::Context) {
        if folders.is_empty() {
            return;
        }
        let settings = &self.settings;
        let sides = self.other.iter_mut().chain(&mut self.more);
        for tab in self.tabs.iter_mut().chain(sides.flat_map(|s| s.tabs.iter_mut())) {
            let Some(dir) = tab.location.dir().filter(|d| folders.contains(*d)) else {
                continue;
            };
            let sort = settings.sort_for(Some(dir));
            if matches!(sort.key, SortKey::Column(_)) || !tab.filter.is_empty() {
                let at = tab.cursor.and_then(|c| Some(tab.visible_entry(c)?.path.clone()));
                tab.resort(sort);
                tab.cursor = at.and_then(|path| tab.row_of(&path)).or(tab.cursor);
            }
        }
        ctx.request_repaint();
    }

    /// What every one of these files can be turned into, by their own programs or a plugin.
    pub fn formats_for(&self, paths: &[PathBuf]) -> BTreeSet<String> {
        let mut common: Option<BTreeSet<String>> = None;
        for path in paths {
            let name = name_of(path);
            let mut of: BTreeSet<String> = BTreeSet::new();
            if image_ops::editable(path) {
                let own = path.extension().map(|e| e.to_string_lossy().to_lowercase());
                let same = |e: &str| own.as_deref().is_some_and(|o| o == e || (o == "jpeg" && e == "jpg"));
                of.extend(image_ops::WRITABLE.iter().filter(|e| !same(e)).map(|e| (*e).to_owned()));
            }
            for plugin in self.ready_plugins() {
                of.extend(plugin.manifest.turns_into(&name).into_iter().map(str::to_owned));
            }
            common = Some(match common {
                Some(common) => common.intersection(&of).cloned().collect(),
                None => of,
            });
        }
        common.unwrap_or_default()
    }

    fn files_to_convert(&self) -> Vec<PathBuf> {
        let selected = self.tab().selected_entries().into_iter();
        selected.filter(|e| !e.is_dir()).map(|e| e.path.clone()).collect()
    }

    /// Whether the menu of the files has "Convert to…".
    pub(crate) fn can_convert(&self) -> bool {
        self.current_dir().is_some() && !self.formats_for(&self.files_to_convert()).is_empty()
    }

    pub(crate) fn open_convert_menu(&mut self, ctx: &egui::Context) {
        let paths = self.files_to_convert();
        let formats = self.formats_for(&paths);
        if formats.is_empty() {
            let text = if paths.is_empty() {
                tr("Select the files to convert first")
            } else {
                tr("Nothing here turns these files into another format. A plugin may: look in Settings, Plugins.")
            };
            self.toasts.info(text);
            return;
        }
        let middle = ctx.content_rect().center();
        self.convert_menu = Some(ConvertMenu {
            paths,
            formats,
            at: ctx.input(|i| i.pointer.latest_pos()).unwrap_or(middle),
            frame: ctx.cumulative_frame_nr(),
        });
    }

    pub(crate) fn ui_convert_menu(&mut self, ctx: &egui::Context) -> Option<Command> {
        let asked = self.convert_menu.as_ref()?;
        let mut menu = Menu::new();
        for format in &asked.formats {
            let icon = if image_ops::WRITABLE.contains(&format.as_str()) {
                "file-image"
            } else {
                "file"
            };
            menu = menu.item(icon, format.to_uppercase(), "", Command::ConvertInto(format.clone()));
        }
        let menu = menu.separator().item("x", tr("Cancel"), "Esc", Command::ForgetConvert);
        let new = ctx.cumulative_frame_nr() <= asked.frame + 1;
        let (mut open, mut command) = (true, None);
        let icons = &mut self.icons;
        egui::Popup::new(
            egui::Id::unique("ferret-convert"),
            ctx.clone(),
            egui::PopupAnchor::Position(asked.at),
            egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("ferret-convert-layer")),
        )
        .kind(egui::PopupKind::Menu)
        .open_bool(&mut open)
        .show(|ui| command = menu.show(ui, icons));
        if !open && !new && command.is_none() {
            self.convert_menu = None;
        }
        command
    }

    /// Writes the files that were asked about in another format, next to them.
    pub(crate) fn convert_into(&mut self, format: &str) {
        let Some(ConvertMenu { paths, .. }) = self.convert_menu.take() else {
            return;
        };
        let mut work = Vec::with_capacity(paths.len());
        for path in paths {
            let name = name_of(&path);
            let how = if image_ops::editable(&path) && image_ops::WRITABLE.contains(&format) {
                How::Image
            } else {
                let mut able = self.ready_plugins();
                match able.find(|p| p.manifest.turns_into(&name).contains(format)) {
                    Some(plugin) => How::Plugin(Box::new(plugin.clone())),
                    None => continue,
                }
            };
            work.push((path, how));
        }
        if work.is_empty() {
            return;
        }
        let title = trf!("Converting to {format}", format = format.to_uppercase());
        let told = Arc::new(Mutex::new(None));
        let (tell, waker) = (told.clone(), self.waker.clone());
        let to = format.to_owned();
        let job = worker::spawn("convert", self.waker.clone(), move |out, cancel| {
            let total = work.len();
            let (mut made, mut failed) = (Vec::new(), Vec::new());
            for (n, (path, how)) in work.iter().enumerate() {
                if cancel.is_cancelled() {
                    break;
                }
                let mut watch = |progress: Option<Progress>| {
                    if let Some(p) = progress {
                        let part = p.done.unwrap_or_default().clamp(0.0, 1.0);
                        *tell.lock().unwrap_or_else(PoisonError::into_inner) = Some(Progress {
                            done: Some((n as f32 + part) / total as f32),
                            text: name_of(path),
                        });
                        waker();
                    }
                    !cancel.is_cancelled()
                };
                watch(Some(Progress::default()));
                match convert_one(path, how, &to, &mut watch) {
                    Ok(new) => made.push(new),
                    Err(e) => failed.push(format!("{}: {e}", name_of(path))),
                }
            }
            let result = if failed.is_empty() {
                Ok(match made.as_slice() {
                    [] => tr("Nothing was converted").to_owned(),
                    [one] => trf!("{name} is ready", name = name_of(one)),
                    many => trf!("{n} files converted", n = many.len()),
                })
            } else {
                Err(failed.join("\n"))
            };
            out.send(OpDone {
                result,
                select: made.first().cloned(),
                rename: false,
                undo: (!made.is_empty()).then_some(Step::Create { paths: made }),
            });
        });
        self.plugin_working.push(Working::new(title, told, job.cancel.clone()));
        self.op_jobs.push(job);
    }
}

fn convert_one(
    path: &Path,
    how: &How,
    to: &str,
    watch: &mut dyn FnMut(Option<Progress>) -> bool,
) -> Result<PathBuf, String> {
    let plugin = match how {
        How::Image => return image_ops::apply(path, &image_ops::ImageOp::Convert { ext: to.to_owned() }),
        How::Plugin(plugin) => plugin,
    };
    let scratch = plugin.scratch().map_err(|e| e.to_string())?;
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = format!("{stem}.{to}");
    let new = scratch.path().join(&name);
    let done = plugin.convert(path, to, &new, Duration::from_secs(300), watch);
    done.map_err(|e| e.to_string())?;
    let folder = path.parent().unwrap_or(Path::new("/"));
    let place = ferret_core::ops::unique_path(folder, &name);
    bring(&new, &place).map_err(|e| e.to_string())?;
    Ok(place)
}

/// Moves a file that a plugin has made to a name that is free, also from another disk.
pub(crate) fn bring(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut source = std::fs::File::open(from)?;
    let mut target = std::fs::File::create_new(to)?;
    let copied = std::io::copy(&mut source, &mut target);
    if copied.is_err() {
        let _ = std::fs::remove_file(to);
    }
    copied.map(|_| ())
}

/// Reads the texts for the search, remembering the last ones: a filter asks for the same
/// files with every letter.
fn reader(plugins: Vec<Plugin>) -> ferret_core::query::Reader {
    /// The most bytes of text kept.
    const KEPT: usize = 32 << 20;
    /// How many programs at once.
    const AT_ONCE: usize = 3;
    type Texts = HashMap<PathBuf, (Stamp, Option<String>)>;
    let plugins = Arc::new(plugins);
    let kept: Mutex<(usize, Texts)> = Mutex::default();
    let (free, take) = crossbeam_channel::bounded(AT_ONCE);
    for _ in 0..AT_ONCE {
        let _ = free.send(());
    }
    let able = plugins.clone();
    ferret_core::query::Reader {
        takes: Arc::new(move |name| able.iter().any(|p| p.manifest.reads(name))),
        read: Arc::new(move |entry| {
            let lock = || kept.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((at, text)) = lock().1.get(&entry.path)
                && *at == stamp(entry)
            {
                return text.clone();
            }
            if entry.size > MAX_READ || entry.cloud.is_some() {
                return None;
            }
            let plugin = plugins.iter().find(|p| p.manifest.reads(&entry.name))?;
            let turn = take.recv().ok();
            let answer = plugin.text_of(&entry.path, Duration::from_secs(30), &mut |_| true);
            if turn.is_some() {
                let _ = free.send(());
            }
            let text = match answer {
                Ok(text) => Some(text).filter(|t| !t.trim().is_empty()),
                Err(e) => {
                    log::debug!("the text of {}: {e}", entry.path.display());
                    None
                }
            };
            let size = text.as_ref().map_or(0, String::len);
            let mut kept = lock();
            if kept.0 + size > KEPT {
                *kept = Default::default();
            }
            kept.0 += size;
            kept.1.insert(entry.path.clone(), (stamp(entry), text.clone()));
            text
        }),
    }
}

/// A place of a plugin, as a server that Ferret opens itself.
struct Given {
    plugin: Plugin,
    place: String,
    writes: bool,
    title: String,
}

/// For a question, and for a file while it does not tell how far it is.
const ANSWER: Duration = Duration::from_secs(60);
const FILE: Duration = Duration::from_secs(600);

fn told(e: PluginError) -> NetError {
    match e {
        PluginError::Cancelled => NetError::Cancelled,
        e => NetError::Other(e.to_string()),
    }
}

fn failed(e: std::io::Error) -> NetError {
    NetError::Other(e.to_string())
}

impl Given {
    fn change(&self, change: &PlaceChange) -> net::Result<()> {
        self.plugin.place_change(&self.place, change, ANSWER).map_err(told)
    }
}

impl net::Place for Given {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn writes(&self) -> bool {
        self.writes
    }

    fn list(&self, folder: &str) -> net::Result<Vec<net::Item>> {
        let items = self.plugin.place_list(&self.place, folder, ANSWER).map_err(told)?;
        let item = |i: ferret_plugins::PlaceItem| net::Item {
            name: i.name,
            is_dir: i.folder,
            is_symlink: false,
            size: i.size,
            modified: i
                .modified
                .and_then(|s| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(s))),
        };
        Ok(items.into_iter().map(item).collect())
    }

    fn read(&self, file: &str, sink: &mut dyn FnMut(&[u8]) -> net::Result<()>) -> net::Result<()> {
        use std::io::Read as _;
        let scratch = self.plugin.scratch().map_err(failed)?;
        let copy = scratch.path().join("file");
        let mut watch = |_: Option<Progress>| sink(&[]).is_ok();
        let done = self.plugin.place_get(&self.place, file, &copy, FILE, &mut watch);
        done.map_err(told)?;
        let mut copy = std::fs::File::open(&copy).map_err(failed)?;
        let mut buffer = vec![0; 1 << 16];
        loop {
            let n = copy.read(&mut buffer).map_err(failed)?;
            if n == 0 {
                return Ok(());
            }
            sink(buffer.get(..n).unwrap_or_default())?;
        }
    }

    fn write(&self, file: &str, source: &mut dyn FnMut(&mut [u8]) -> net::Result<usize>) -> net::Result<()> {
        use std::io::Write as _;
        let scratch = self.plugin.scratch().map_err(failed)?;
        let path = scratch.path().join("file");
        let mut copy = std::fs::File::create_new(&path).map_err(failed)?;
        let mut buffer = vec![0; 1 << 16];
        loop {
            let n = source(&mut buffer)?;
            if n == 0 {
                break;
            }
            copy.write_all(buffer.get(..n).unwrap_or_default()).map_err(failed)?;
        }
        drop(copy);
        // With no room to write in, it only says whether to go on.
        let mut watch = |_: Option<Progress>| source(&mut []).is_ok();
        self.plugin
            .place_put(&self.place, &path, file, FILE, &mut watch)
            .map_err(told)
    }

    fn mkdir(&self, folder: &str) -> net::Result<()> {
        self.change(&PlaceChange::Folder(folder.to_owned()))
    }

    fn rename(&self, from: &str, name: &str) -> net::Result<()> {
        self.change(&PlaceChange::Rename(from.to_owned(), name.to_owned()))
    }

    fn remove(&self, path: &str) -> net::Result<()> {
        self.change(&PlaceChange::Delete(path.to_owned()))
    }
}
