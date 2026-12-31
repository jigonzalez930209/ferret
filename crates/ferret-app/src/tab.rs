//! One explorer tab: location, history, listing, selection, filter and search.
use ferret_core::i18n::tr;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferret_core::entry::{self, Entry, Sort};
use ferret_core::group::{self, Group, GroupBy};
use ferret_core::search::{self, SearchMsg};
use ferret_core::settings::ViewMode;
use ferret_core::worker::{self, Job, Waker};

/// What the tab shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    Dir(PathBuf),
    /// Recently used files (no real folder).
    Recent,
    /// Favourite paths.
    Starred,
    /// Windows-style My PC overview (quick places + devices).
    MyPc,
    /// Inside an archive file, read-only: the archive and a folder in it (`""` = top,
    /// `a/b` with `/`). Entries carry virtual paths `archive/inner/name`.
    Archive(PathBuf, String),
    /// A folder of a server that Ferret opens itself: the address of the server and the
    /// folder in it. Entries carry virtual paths `sftp://ana@nas/folder/name`.
    Server(String, String),
}

impl Location {
    pub fn dir(&self) -> Option<&Path> {
        match self {
            Self::Dir(p) => Some(p),
            _ => None,
        }
    }

    /// What the view, the order and the grouping of this place are remembered by.
    pub fn place(&self) -> Option<PathBuf> {
        match self {
            Self::Dir(p) => Some(p.clone()),
            Self::Recent => Some("ferret:recent".into()),
            Self::Starred => Some("ferret:starred".into()),
            Self::Server(address, folder) => Some(Path::new(address).join(folder.trim_start_matches('/'))),
            Self::Archive(file, inner) => Some(file.join(inner)),
            Self::MyPc => None,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Dir(p) => {
                if dirs::home_dir().as_deref() == Some(p.as_path()) {
                    tr("Home").into()
                } else {
                    ferret_core::places::folder_name(p)
                }
            }
            Self::Recent => tr("Recent").into(),
            Self::Starred => tr("Starred").into(),
            Self::MyPc => tr("My PC").into(),
            Self::Archive(archive, inner) => {
                let name = archive
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                match inner.rsplit('/').next() {
                    Some(last) if !inner.is_empty() => last.to_owned(),
                    _ => name,
                }
            }
            Self::Server(base, inner) => match inner.rsplit('/').next() {
                Some(last) if !inner.is_empty() => last.to_owned(),
                _ => crate::server_ui::host(base),
            },
        }
    }

    /// The server and folder in it, when in one that Ferret opens itself.
    pub fn server(&self) -> Option<(&str, &str)> {
        match self {
            Self::Server(base, inner) => Some((base, inner)),
            _ => None,
        }
    }

    /// Whether there is a folder above.
    pub fn has_parent(&self) -> bool {
        match self {
            Self::Dir(dir) => dir.parent().is_some(),
            Self::Archive(..) => true,
            Self::Server(_, inner) => !inner.is_empty(),
            _ => false,
        }
    }

    /// The same place, for a folder that is an address of a server or, seen from inside
    /// an archive, a folder of it.
    pub(crate) fn resolved(self, from: &Self) -> Self {
        let Self::Dir(path) = &self else { return self };
        if let Some((base, inner)) = ferret_core::net_client::split(path) {
            return Self::Server(base, inner);
        }
        match from {
            Self::Archive(archive, _) => match archive_inner(archive, path) {
                Some(inner) => Self::Archive(archive.clone(), inner),
                None => self,
            },
            _ => self,
        }
    }

    /// The archive and folder in it, when inside one.
    pub fn archive(&self) -> Option<(&Path, &str)> {
        match self {
            Self::Archive(a, inner) => Some((a, inner)),
            _ => None,
        }
    }
}

/// The entry name inside an archive for a virtual path `archive/inner/name`.
pub fn archive_inner(archive: &Path, virtual_path: &Path) -> Option<String> {
    let rel = virtual_path.strip_prefix(archive).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// A folder with instant search.
#[derive(Clone, Debug)]
pub struct IndexedFolder {
    pub root: PathBuf,
    pub file: PathBuf,
    pub options: ferret_core::index::Options,
}

/// The archive a virtual path is in, and the path inside it. `None` for real files.
pub fn split_archive(path: &Path) -> Option<(PathBuf, String)> {
    if std::fs::symlink_metadata(path).is_ok() {
        return None;
    }
    let archive = path.ancestors().skip(1).find(|p| p.exists())?;
    if !archive.is_file() || ferret_core::archive::detect(archive).is_none() {
        return None;
    }
    Some((archive.to_path_buf(), archive_inner(archive, path)?))
}

/// Archive listings, kept while the archive file does not change.
type Listing = std::sync::Arc<Vec<ferret_core::archive::ArchiveEntry>>;
static ARCHIVES: std::sync::Mutex<Vec<(PathBuf, Option<std::time::SystemTime>, Listing)>> =
    std::sync::Mutex::new(Vec::new());

/// The archive's entries (cached), or a message for the error view.
pub fn archive_listing(archive: &Path, password: Option<&str>) -> Result<Listing, ferret_core::archive::ArchiveError> {
    let stamp = std::fs::metadata(archive).and_then(|m| m.modified()).ok();
    if let Ok(cache) = ARCHIVES.lock()
        && let Some((_, _, list)) = cache.iter().find(|(p, t, _)| p == archive && *t == stamp)
    {
        return Ok(list.clone());
    }
    let list = std::sync::Arc::new(ferret_core::archive::list(archive, password)?);
    if let Ok(mut cache) = ARCHIVES.lock() {
        cache.retain(|(p, _, _)| p != archive);
        // A handful of recent archives is plenty.
        if cache.len() >= 8 {
            cache.remove(0);
        }
        cache.push((archive.to_path_buf(), stamp, list.clone()));
    }
    Ok(list)
}

/// Entries shown for a folder inside an archive.
pub fn archive_entries(archive: &Path, inner: &str, password: Option<&str>) -> Result<Vec<Entry>, String> {
    let list = archive_listing(archive, password).map_err(|e| e.to_string())?;
    let base = if inner.is_empty() {
        archive.to_path_buf()
    } else {
        archive.join(inner)
    };
    let children = ferret_core::archive::children(&list, inner);
    Ok(children
        .iter()
        .map(|e| {
            let name = e.name().to_owned();
            let items = e
                .is_dir
                .then(|| ferret_core::archive::children(&list, &e.path).len() as u64);
            Entry {
                hidden: name.starts_with('.'),
                cloud: None,
                path: base.join(&name),
                name,
                kind: if e.is_dir {
                    ferret_core::entry::EntryKind::Dir
                } else {
                    ferret_core::entry::EntryKind::File
                },
                is_symlink: false,
                size: if e.is_dir { 0 } else { e.size },
                items,
                total: e.is_dir.then_some(e.size),
                modified: e.modified,
            }
        })
        .collect())
}

pub enum ListMsg {
    /// Items found so far in a folder that takes long.
    SoFar(usize),
    Loaded(Result<Vec<Entry>, String>),
}

/// The last listing of each folder of a server: shown at once when going back to it,
/// while the server answers.
#[derive(Default)]
struct Remembered(std::collections::VecDeque<(PathBuf, bool, Vec<Entry>)>);

impl Remembered {
    const FOLDERS: usize = 40;
    const ITEMS: usize = 20_000;

    fn get(&self, dir: &Path, hidden: bool) -> Option<Vec<Entry>> {
        let found = self.0.iter().find(|(d, h, _)| d == dir && *h == hidden);
        found.map(|(_, _, entries)| entries.clone())
    }

    fn put(&mut self, dir: &Path, hidden: bool, entries: &[Entry]) {
        self.0.retain(|(d, _, _)| d != dir);
        if entries.len() <= Self::ITEMS {
            self.0.push_front((dir.to_path_buf(), hidden, entries.to_vec()));
            self.0.truncate(Self::FOLDERS);
        }
    }
}

static REMEMBERED: std::sync::Mutex<Option<Remembered>> = std::sync::Mutex::new(None);

fn remembered<T>(act: impl FnOnce(&mut Remembered) -> T) -> Option<T> {
    REMEMBERED.lock().ok().map(|mut r| act(r.get_or_insert_default()))
}

pub struct Search {
    pub query: String,
    pub job: Option<Job<SearchMsg>>,
    pub results: Vec<Entry>,
    /// Where the text is, in each one.
    pub lines: HashMap<PathBuf, ferret_core::query::Line>,
    pub visited: u64,
    /// Nothing had that name, and what is shown is only like it.
    pub similar: bool,
    pub done: bool,
}

/// Inline rename state.
pub struct Rename {
    pub path: PathBuf,
    pub text: String,
    pub focus: bool,
}

/// Items as they are now: `None` for those that are gone.
type Looked = Vec<(PathBuf, Option<Entry>)>;

pub struct Tab {
    pub location: Location,
    /// Password for the archive this tab is inside, for this session only.
    pub archive_password: Option<String>,
    pub back: Vec<Location>,
    pub forward: Vec<Location>,
    pub entries: Vec<Entry>,
    /// The folders that are open inside the list.
    pub unfolded: crate::unfold::Unfolded,
    /// Indices into `entries` after the filter (or into `search.results`).
    pub visible: Vec<usize>,
    pub group_by: GroupBy,
    /// The headings between the visible files.
    pub groups: Vec<Group>,
    /// The visible files are the photos in their order: with what was known, and their headings.
    pub photos: Option<(u64, ferret_core::photos::Period)>,
    pub selected: BTreeSet<PathBuf>,
    pub anchor: Option<usize>,
    /// Keyboard cursor, an index into `visible`.
    pub cursor: Option<usize>,
    pub filter: String,
    /// What can be chosen, in the window of another program.
    pub only: Option<std::sync::Arc<crate::chooser_ui::Shown>>,
    pub search: Option<Search>,
    pub error: Option<String>,
    pub loading: Option<Job<ListMsg>>,
    /// Items that have changed, being looked at.
    looking: Option<Job<Looked>>,
    /// When its list began to be read.
    pub since: std::time::Instant,
    /// The line at the top of the list, and how many it has to move to stay where it is.
    pub top_line: usize,
    pub moved_lines: isize,
    /// Items found while loading.
    pub so_far: usize,
    pub rename: Option<Rename>,
    pub view: ViewMode,
    pub scroll_to_cursor: bool,
    /// Miller columns: the folder chain shown to the right of the current folder.
    pub columns: Vec<(PathBuf, Vec<Entry>)>,
    /// Select this path once the next listing arrives.
    pub select_after_load: Option<PathBuf>,
    /// The folder sizes of this listing were asked for.
    pub sized: bool,
    /// A pinned tab cannot be closed by accident (`Ctrl+W`, the close button, bulk closes).
    pub pinned: bool,
    /// Color label id shown on the tab.
    pub color: Option<String>,
    /// Color labels by path, for the `tag:` filter and the dots.
    pub labels: std::sync::Arc<std::collections::BTreeMap<String, String>>,
}

impl Tab {
    pub fn new(location: Location, view: ViewMode) -> Self {
        Self {
            location,
            archive_password: None,
            back: Vec::new(),
            forward: Vec::new(),
            entries: Vec::new(),
            unfolded: Default::default(),
            visible: Vec::new(),
            group_by: GroupBy::None,
            groups: Vec::new(),
            photos: None,
            selected: BTreeSet::new(),
            anchor: None,
            cursor: None,
            filter: String::new(),
            only: None,
            search: None,
            error: None,
            loading: None,
            looking: None,
            since: std::time::Instant::now(),
            top_line: 0,
            moved_lines: 0,
            so_far: 0,
            rename: None,
            view,
            scroll_to_cursor: false,
            columns: Vec::new(),
            select_after_load: None,
            sized: false,
            pinned: false,
            color: None,
            labels: Default::default(),
        }
    }

    /// The list currently displayed (search results or the folder).
    pub fn shown(&self) -> &[Entry] {
        match &self.search {
            Some(s) => &s.results,
            None => self.unfolded.flat().unwrap_or(&self.entries),
        }
    }

    pub fn visible_entry(&self, row: usize) -> Option<&Entry> {
        self.visible.get(row).and_then(|&i| self.shown().get(i))
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.selected.iter().cloned().collect()
    }

    pub fn selected_entries(&self) -> Vec<&Entry> {
        self.shown()
            .iter()
            .filter(|e| self.selected.contains(&e.path))
            .collect()
    }

    /// Starts listing the current location on a worker.
    /// `listed` are the paths of the places that are not a folder: the starred items, or
    /// the files opened in Ferret for [`Location::Recent`].
    pub fn reload(&mut self, show_hidden: bool, listed: &[PathBuf], sort: Sort, waker: &Waker) {
        let location = self.location.clone();
        if location == Location::MyPc {
            self.entries.clear();
            self.visible.clear();
            self.error = None;
            self.loading = None;
            self.sized = false;
            return;
        }
        let listed = listed.to_vec();
        let password = self.archive_password.clone();
        self.sized = false;
        self.so_far = 0;
        let server = location.dir().is_some_and(ferret_core::remote::is_remote);
        if server
            && self.entries.is_empty()
            && let Some(dir) = location.dir()
            && let Some(mut entries) = remembered(|r| r.get(dir, show_hidden)).flatten()
        {
            entry::sort_with(&mut entries, sort);
            self.entries = entries;
            self.error = None;
            self.refilter();
        }
        self.read_all_inside(show_hidden, waker);
        self.looking = None;
        self.since = std::time::Instant::now();
        self.loading = Some(worker::spawn("list", waker.clone(), move |out, _cancel| {
            let result = match &location {
                Location::Dir(dir) => {
                    let mut told = std::time::Instant::now();
                    let listing = entry::list_dir_telling(dir, show_hidden, |n| {
                        if told.elapsed().as_millis() > 250 {
                            told = std::time::Instant::now();
                            out.send(ListMsg::SoFar(n));
                        }
                    });
                    match &listing {
                        Ok(entries) if server => {
                            remembered(|r| r.put(dir, show_hidden, entries));
                        }
                        _ => {}
                    }
                    listing.map_err(|e| e.to_string())
                }
                Location::Recent => {
                    let mut paths = listed;
                    for p in ferret_core::places::recent_files(200) {
                        if !paths.contains(&p) {
                            paths.push(p);
                        }
                    }
                    Ok(paths.iter().filter_map(|p| Entry::from_path(p, true).ok()).collect())
                }
                Location::Starred => Ok(listed.iter().filter_map(|p| Entry::from_path(p, true).ok()).collect()),
                Location::MyPc => Ok(Vec::new()),
                Location::Archive(archive, inner) => archive_entries(archive, inner, password.as_deref()),
                Location::Server(base, inner) => crate::server_ui::entries(base, inner, show_hidden),
            };
            let result = result.map(|mut entries| {
                // Recent starts with the last one used.
                if location != Location::Recent {
                    entry::sort_with(&mut entries, sort);
                }
                entries
            });
            out.send(ListMsg::Loaded(result));
        }));
    }

    /// Looks at some items of the folder again, on a worker.
    pub fn look_at(&mut self, paths: BTreeSet<PathBuf>, show_hidden: bool, waker: &Waker) {
        let count = !self.location.dir().is_some_and(ferret_core::remote::is_remote);
        self.looking = Some(worker::spawn("look", waker.clone(), move |out, _| {
            let look = |p: PathBuf| {
                let entry = entry::look(&p, show_hidden, count);
                (p, entry)
            };
            out.send(paths.into_iter().map(look).collect());
        }));
    }

    /// Whether its list is being read, or a name is being written in it.
    pub fn is_busy(&self) -> bool {
        self.loading.is_some() || self.looking.is_some() || self.rename.is_some()
    }

    /// Puts the items that were looked at in their place.
    fn take_looked(&mut self, looked: Looked, sort: Sort) {
        let mut looked: HashMap<PathBuf, Option<Entry>> = looked.into_iter().collect();
        self.entries.retain_mut(|old| match looked.remove(&old.path) {
            Some(Some(mut new)) => {
                new.total = old.total;
                // A folder has other things inside: its size is measured again.
                self.sized &= !new.is_dir();
                *old = new;
                true
            }
            Some(None) => {
                self.selected.remove(&old.path);
                false
            }
            None => true,
        });
        for new in looked.into_values().flatten() {
            self.sized &= !new.is_dir();
            self.entries.push(new);
        }
        entry::sort_with(&mut self.entries, sort);
    }

    /// Does something to the entries, with the list, the cursor and what is selected staying
    /// where they were.
    pub(crate) fn staying(&mut self, change: impl FnOnce(&mut Self)) {
        let path_at = |tab: &Self, row: Option<usize>| row.and_then(|r| tab.visible_entry(r)).map(|e| e.path.clone());
        let top = (self.top_line > 0)
            .then(|| self.line(self.top_line).ok())
            .flatten()
            .and_then(|row| path_at(self, Some(row)));
        let (cursor, anchor) = (path_at(self, self.cursor), path_at(self, self.anchor));
        change(self);
        self.refilter();
        if let Some(row) = cursor.and_then(|p| self.row_of(&p)) {
            self.cursor = Some(row);
        }
        if let Some(row) = anchor.and_then(|p| self.row_of(&p)) {
            self.anchor = Some(row);
        }
        if let Some(row) = top.and_then(|p| self.row_of(&p)) {
            let now = self.line_of(row);
            self.moved_lines += now as isize - self.top_line as isize;
            self.top_line = now;
        }
    }

    /// Applies finished worker results. Returns true when something changed.
    pub fn poll(&mut self, sort: Sort) -> bool {
        let mut changed = self.poll_inside(sort);
        if let Some(looked) = self.looking.as_ref().and_then(|job| job.drain().pop()) {
            self.looking = None;
            self.staying(|tab| tab.take_looked(looked, sort));
            changed = true;
        }
        let last = self.loading.as_ref().and_then(|job| job.drain().pop());
        if let Some(ListMsg::SoFar(n)) = last {
            self.so_far = n;
            changed = true;
        } else if let Some(ListMsg::Loaded(result)) = last {
            {
                self.loading = None;
                let first = self.entries.is_empty();
                let wanted = self.select_after_load.take();
                let mut found = false;
                self.staying(|tab| {
                    match result {
                        Ok(entries) => {
                            tab.entries = entries;
                            tab.error = None;
                        }
                        Err(e) => {
                            tab.entries.clear();
                            tab.error = Some(e);
                        }
                    }
                    // Keep the selection that still exists.
                    if !tab.selected.is_empty() || wanted.is_some() {
                        let existing: HashSet<&Path> = tab.entries.iter().map(|e| e.path.as_path()).collect();
                        tab.selected
                            .retain(|p| existing.contains(p.as_path()) || tab.unfolded.has(p));
                        if let Some(path) = wanted.filter(|p| existing.contains(p.as_path())) {
                            tab.selected = BTreeSet::from([path]);
                            found = true;
                        }
                    }
                });
                // One that was already in sight stays where it was.
                if (first || found)
                    && let Some(path) = self.selected.iter().next().cloned()
                {
                    self.cursor = self.row_of(&path);
                    self.scroll_to_cursor = true;
                }
                changed = true;
            }
        }
        if let Some(search) = &mut self.search
            && let Some(job) = &search.job
        {
            let mut done = false;
            for msg in job.drain() {
                match msg {
                    SearchMsg::Found(found) => search.results.extend(found),
                    SearchMsg::Lines(lines) => search.lines.extend(lines),
                    SearchMsg::Progress(n) => search.visited = n,
                    SearchMsg::Similar => search.similar = true,
                    SearchMsg::Done => done = true,
                }
                changed = true;
            }
            if done {
                search.done = true;
                search.job = None;
            }
            if changed {
                self.refilter();
            }
        }
        changed
    }

    pub fn row_of(&self, path: &Path) -> Option<usize> {
        self.visible
            .iter()
            .position(|&i| self.shown().get(i).is_some_and(|e| e.path == path))
    }

    pub fn refilter(&mut self) {
        self.photos = None;
        self.flatten();
        self.visible = match &self.search {
            Some(_) => (0..self.shown().len()).collect(),
            None => {
                let labels = &self.labels;
                let label_of = |p: &Path| labels.get(&*p.to_string_lossy()).cloned();
                ferret_core::query::filter(self.shown(), &self.filter, std::time::SystemTime::now(), &label_of)
            }
        };
        let mut visible = std::mem::take(&mut self.visible);
        if self.only.is_some() {
            visible.retain(|&i| self.shown().get(i).is_some_and(|e| crate::chooser_ui::shows(self, e)));
        }
        self.groups = group::arrange(self.shown(), &mut visible, self.group_by, std::time::SystemTime::now());
        self.visible = visible;
        if let Some(c) = self.cursor
            && c >= self.visible.len()
        {
            self.cursor = self.visible.len().checked_sub(1);
        }
    }

    pub fn resort(&mut self, sort: Sort) {
        entry::sort_with(&mut self.entries, sort);
        self.sort_inside(sort);
        if let Some(s) = &mut self.search {
            entry::sort_with(&mut s.results, sort);
        }
        self.refilter();
    }

    /// Navigates; records history unless `record` is false.
    pub fn go(&mut self, location: Location, record: bool) {
        if location == self.location {
            return;
        }
        let previous = std::mem::replace(&mut self.location, location);
        if record {
            self.back.push(previous.clone());
            self.forward.clear();
        }
        // Coming back up: select the folder we came from.
        if let (Location::Dir(prev), Location::Dir(now)) = (&previous, &self.location)
            && prev.parent() == Some(now.as_path())
        {
            self.select_after_load = Some(prev.clone());
        }
        self.looking = None;
        (self.top_line, self.moved_lines) = (0, 0);
        self.entries.clear();
        self.unfolded = Default::default();
        self.visible.clear();
        self.groups.clear();
        self.selected.clear();
        self.cursor = None;
        self.anchor = None;
        self.filter.clear();
        self.search = None;
        self.rename = None;
        self.columns.clear();
    }

    /// `index`: the indexed folder this one is in, with its options.
    pub fn start_search(
        &mut self,
        query: String,
        show_hidden: bool,
        gitignore: bool,
        index: Option<IndexedFolder>,
        waker: &Waker,
    ) {
        let Some(root) = self.location.dir().map(Path::to_path_buf) else {
            return;
        };
        if query.trim().is_empty() {
            self.search = None;
            self.refilter();
            return;
        }
        let q = query.clone();
        let labels = self.labels.clone();
        let job = worker::spawn("search", waker.clone(), move |out, cancel| {
            let label_of: search::LabelOf = Arc::new(move |p: &Path| labels.get(&*p.to_string_lossy()).cloned());
            let request = search::Request {
                root: &root,
                query: &q,
                show_hidden,
                gitignore,
                limit: 5000,
                label_of,
            };
            match index.filter(|_| !gitignore) {
                Some(i) => ferret_core::index::search(&i.root, &i.file, &i.options, &request, out, cancel),
                None => search::search(&request, out, cancel),
            }
        });
        self.search = Some(Search {
            query,
            job: Some(job),
            results: Vec::new(),
            lines: HashMap::new(),
            visited: 0,
            similar: false,
            done: false,
        });
        self.selected.clear();
        self.cursor = None;
        self.refilter();
    }

    /// Click selection with Ctrl/Shift semantics.
    pub fn click(&mut self, row: usize, ctrl: bool, shift: bool) {
        let Some(path) = self.visible_entry(row).map(|e| e.path.clone()) else {
            return;
        };
        if shift && let Some(anchor) = self.anchor {
            let (a, b) = if anchor <= row { (anchor, row) } else { (row, anchor) };
            if !ctrl {
                self.selected.clear();
            }
            for r in a..=b {
                if let Some(e) = self.visible_entry(r) {
                    self.selected.insert(e.path.clone());
                }
            }
        } else if ctrl {
            if !self.selected.remove(&path) {
                self.selected.insert(path);
            }
            self.anchor = Some(row);
        } else {
            self.selected = BTreeSet::from([path]);
            self.anchor = Some(row);
        }
        self.cursor = Some(row);
    }

    /// Lines of the list: the files and the headings of their groups.
    pub fn lines(&self) -> usize {
        self.visible.len() + self.groups.len()
    }

    /// What is in a line of the list: a heading, or the file of a row.
    pub fn line(&self, line: usize) -> Result<usize, &Group> {
        let above = self
            .groups
            .iter()
            .enumerate()
            .take_while(|(i, group)| group.start + i < line)
            .count();
        match self.groups.get(above) {
            Some(group) if group.start + above == line => Err(group),
            _ => Ok(line - above),
        }
    }

    /// The line of a row: with the headings before it.
    pub fn line_of(&self, row: usize) -> usize {
        row + self.groups.iter().take_while(|group| group.start <= row).count()
    }

    /// The steps from the cursor to the file above or below it, with `per_row` in each row
    /// and every group beginning its own.
    pub fn grid_step(&self, per_row: usize, down: bool) -> isize {
        let plain = if down { per_row as isize } else { -(per_row as isize) };
        let Some(cursor) = self.cursor else {
            // To the first one, or the last.
            return if down { 1 } else { -1 };
        };
        let Some(g) = self.groups.iter().rposition(|group| group.start <= cursor) else {
            return plain;
        };
        let group = &self.groups[g];
        let at = cursor - group.start;
        let column = at % per_row;
        let to = if down {
            let last_line = (group.count - 1) / per_row;
            if at / per_row < last_line {
                group.start + (at + per_row).min(group.count - 1)
            } else {
                match self.groups.get(g + 1) {
                    Some(next) => next.start + column.min(next.count - 1),
                    None => cursor,
                }
            }
        } else if at >= per_row {
            cursor - per_row
        } else {
            match g.checked_sub(1).map(|before| &self.groups[before]) {
                Some(before) => {
                    let line = (before.count - 1) / per_row * per_row;
                    before.start + (line + column).min(before.count - 1)
                }
                None => cursor,
            }
        };
        to as isize - cursor as isize
    }

    /// Selects the files of a group.
    pub fn select_group(&mut self, start: usize, add: bool) {
        let Some(group) = self.groups.iter().find(|group| group.start == start) else {
            return;
        };
        let rows = group.start..group.start + group.count;
        let paths: Vec<PathBuf> = rows
            .clone()
            .filter_map(|row| self.visible_entry(row))
            .map(|e| e.path.clone())
            .collect();
        if !add {
            self.selected.clear();
        }
        self.selected.extend(paths);
        self.anchor = Some(rows.start);
        self.cursor = rows.last();
    }

    /// Keyboard move of the cursor by `delta` rows (clamped).
    pub fn move_cursor(&mut self, delta: isize, shift: bool) {
        if self.visible.is_empty() {
            return;
        }
        let last = self.visible.len() as isize - 1;
        let current = self
            .cursor
            .map(|c| c as isize)
            .unwrap_or(if delta > 0 { -1 } else { last + 1 });
        let next = (current + delta).clamp(0, last) as usize;
        if shift {
            if self.anchor.is_none() {
                self.anchor = self.cursor.or(Some(next));
            }
            self.click(next, false, true);
        } else {
            self.click(next, false, false);
        }
        self.scroll_to_cursor = true;
    }

    pub fn select_all(&mut self) {
        let paths: Vec<PathBuf> = self
            .visible
            .iter()
            .filter_map(|&i| self.shown().get(i))
            .map(|e| e.path.clone())
            .collect();
        self.selected = paths.into_iter().collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listings_of_servers_are_remembered_up_to_a_limit() {
        let mut r = Remembered::default();
        for i in 0..50 {
            r.put(Path::new(&format!("/{i}")), false, &[]);
        }
        assert_eq!(r.0.len(), Remembered::FOLDERS);
        assert!(r.get(Path::new("/49"), false).is_some());
        assert!(
            r.get(Path::new("/49"), true).is_none(),
            "hidden files are another listing"
        );
        assert!(r.get(Path::new("/0"), false).is_none());
    }
    use std::fs;
    use std::time::Duration;

    fn wait(tab: &mut Tab) {
        for _ in 0..200 {
            if tab.poll(Sort::default()) && tab.loading.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("listing did not finish");
    }

    #[test]
    fn navigation_selection_filter() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["a.txt", "b.rs", "c.txt"] {
            fs::write(dir.path().join(n), n).unwrap();
        }
        fs::create_dir(dir.path().join("sub")).unwrap();
        let waker = worker::noop_waker();
        let mut tab = Tab::new(Location::Dir(dir.path().into()), ViewMode::List);
        tab.reload(false, &[], Sort::default(), &waker);
        wait(&mut tab);
        assert_eq!(tab.visible.len(), 4);
        assert_eq!(tab.visible_entry(0).unwrap().name, "sub");
        tab.click(1, false, false);
        tab.click(3, false, true);
        assert_eq!(tab.selected.len(), 3);
        tab.click(2, true, false);
        assert_eq!(tab.selected.len(), 2);
        tab.filter = "TXT".into();
        tab.refilter();
        assert_eq!(tab.visible.len(), 2);
        tab.move_cursor(1, false);
        assert_eq!(tab.selected.len(), 1);

        tab.go(Location::Dir(dir.path().join("sub")), true);
        tab.reload(false, &[], Sort::default(), &waker);
        wait(&mut tab);
        assert!(tab.visible.is_empty());
        let back = tab.back.pop().unwrap();
        tab.forward.push(tab.location.clone());
        tab.go(back, false);
        tab.reload(false, &[], Sort::default(), &waker);
        wait(&mut tab);
        // Returning to the parent selects the folder we left.
        assert!(tab.selected.contains(&dir.path().join("sub")));
        assert_eq!(tab.forward.len(), 1);
    }
}
