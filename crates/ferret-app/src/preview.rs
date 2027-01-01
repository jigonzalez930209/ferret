//! The right-hand previewer. Loading runs on a worker per selection; changing the
//! selection drops (and so cancels) the previous job.
mod blocks;
mod controls;
mod folder;
mod panel;

pub(crate) use self::blocks::show_plugin_blocks;
pub use self::controls::Chosen;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crisol::egui::{self, ColorImage, TextureHandle, TextureOptions};
use ferret_core::i18n::tr;
use ferret_core::preview::{self, Preview};
use ferret_core::props::{self, Properties};
use ferret_core::scene::Scene;
use ferret_core::trf;
use ferret_core::worker::{self, Job};
use ferret_plugins::{Control, OptionValue, Plugin, PreviewBlock};

use crate::app::App;
use crate::lazy_pages::{LazyPages, LazySource};
use crate::plugins::PluginTab;

/// The copy of the last file of a server that was previewed.
static SERVER_COPY: std::sync::Mutex<Option<tempfile::TempDir>> = std::sync::Mutex::new(None);

/// Deletes it, on leaving.
pub(crate) fn forget_server_copy() {
    if let Ok(mut last) = SERVER_COPY.lock() {
        *last = None;
    }
}

const MAX_PLUGIN_FRAMES: usize = 60;
const MAX_INLINE: usize = 200;
const MAX_CACHE_ENTRIES: usize = 16;

#[derive(Clone)]
pub struct DecodedFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub delay_ms: u32,
    pub label: Option<String>,
}

#[derive(Clone)]
pub enum Body {
    Core(Preview),
    Plugin {
        /// Id of the plugin (empty for Ferret's own animations).
        plugin: String,
        /// Actions offered as buttons.
        actions: Vec<String>,
        name: String,
        text: String,
        blocks: Vec<PreviewBlock>,
        frames: Vec<DecodedFrame>,
        /// Those that go among its blocks, by their place.
        inline: Arc<Vec<(u32, DecodedFrame)>>,
        /// A 3D model.
        scene: Option<Arc<Scene>>,
        /// What goes over its picture.
        overlay: Option<Box<ferret_plugins::Overlay>>,
        total_pages: Option<u32>,
        /// What can be chosen in the header.
        controls: Vec<Control>,
        /// The document is read page by page; `frames` has only the first ones.
        lazy: Option<Arc<LazySource>>,
        /// The action that saves its pages in another order.
        arrange: Option<String>,
        /// Its headings, with their pages.
        outline: Arc<Vec<ferret_plugins::OutlineItem>>,
        /// The form to fill in over its pages.
        fill: Option<Arc<ferret_plugins::Fill>>,
    },
}

#[derive(Clone)]
pub struct Loaded {
    pub props: Properties,
    pub body: Result<Body, String>,
    /// EXIF of a photo, or streams and tags of an audio / video file.
    pub media: Option<ferret_core::media::MediaInfo>,
    /// The last plugin that was asked, and those with nothing to show for this item.
    pub asked: String,
    pub nothing: Vec<String>,
}

struct CachedPreview {
    path: PathBuf,
    dark: bool,
    modified: Option<SystemTime>,
    loaded: Loaded,
}

#[derive(Default)]
pub struct PreviewState {
    pub path: Option<PathBuf>,
    pub dark: bool,
    job: Option<Job<Loaded>>,
    pub loaded: Option<Loaded>,
    texture: Option<TextureHandle>,
    /// It can be seen through in some place.
    clear: bool,
    /// The pictures of a plugin, and how they are being looked at.
    pub shown: crate::picture::Shown,
    /// 3D models are shown without the floor under them.
    pub no_floor: bool,
    pub lightbox_open: bool,
    cache: Vec<CachedPreview>,
    /// Text read so far and source / rendered view of the current file.
    pub opts: preview::LoadOptions,
    /// The open row and the search of a plugin's graph.
    pub graph: crate::plugin_graph::GraphState,
    /// The folder it is of.
    graph_of: Option<PathBuf>,
    /// The folder in front and the top of its repository.
    root_of: Option<(PathBuf, Option<PathBuf>)>,
    /// Reload with `opts` kept (Load more, source toggle).
    keep_opts: bool,
    /// What was chosen in the controls of the plugin.
    pub chosen: Chosen,
    /// The controls of the item shown. They stay when what was chosen has nothing to show.
    controls: Vec<Control>,
    controls_of: String,
    /// The texts being written in them.
    drafts: std::collections::BTreeMap<String, String>,
    /// A control has changed: what there is on screen stays until the new one comes.
    changing: bool,
    /// What was written in the forms of other documents, until Ferret is closed.
    filled: std::collections::BTreeMap<PathBuf, crate::fill::Written>,
    /// The plugins that can show the item.
    pub viewers: crate::viewers::Viewers,
    /// Its date has to be looked at, and the one it has now.
    ask: bool,
    look: Option<Job<(PathBuf, Option<SystemTime>)>>,
    /// What is shown is older than the item, that has to be read again.
    old: bool,
}

impl PreviewState {
    /// Something has been done with files: what is shown may be old.
    pub(crate) fn look_now(&mut self) {
        self.ask = true;
        // On some drives the date of a folder does not change with what arrives in it.
        self.cache.retain(|c| !c.loaded.props.is_dir);
    }

    /// Whether the item shown is not what is on the disk now. It is looked at after [`Self::look_now`].
    fn is_old(&mut self, waker: &worker::Waker) -> bool {
        if self.job.is_some() {
            return false;
        }
        let Some(loaded) = &self.loaded else { return false };
        // From an archive or a server, what is shown is a copy.
        if Some(&loaded.props.path) != self.path.as_ref() || ferret_core::remote::is_remote(&loaded.props.path) {
            return false;
        }
        if std::mem::take(&mut self.ask) {
            let path = loaded.props.path.clone();
            self.look = Some(worker::spawn("preview-date", waker.clone(), move |out, _| {
                let date = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                out.send((path, date));
            }));
        }
        let Some((path, now)) = self.look.as_ref().and_then(|job| job.drain().pop()) else {
            return false;
        };
        self.look = None;
        // Deleted: the list says so, and there is nothing to read.
        path == loaded.props.path && now.is_some() && (now != loaded.props.modified || loaded.props.is_dir)
    }

    /// Whether a preview is still being made.
    pub fn loading(&self) -> bool {
        self.job.is_some()
    }

    /// Makes the preview again, with nothing of before.
    pub(crate) fn start_again(&mut self) {
        self.cache.clear();
        self.path = None;
    }

    fn take_controls(&mut self, loaded: &Loaded) {
        match &loaded.body {
            Ok(Body::Plugin { plugin, controls, .. }) if !controls.is_empty() => {
                self.controls.clone_from(controls);
                self.controls_of.clone_from(plugin);
            }
            // It failed, or found nothing, with what was chosen: it can be chosen again.
            _ if !self.chosen.values.is_empty()
                && (loaded.nothing.contains(&self.chosen.plugin)
                    || (loaded.body.is_err() && loaded.asked == self.chosen.plugin)) => {}
            _ => self.controls.clear(),
        }
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    pub fn set_zoom(&mut self, z: f32) {
        self.shown.zoom = z.clamp(crate::picture::MIN_ZOOM, crate::picture::MAX_ZOOM);
    }

    fn take_cached(&mut self, path: &Path, dark: bool, modified: Option<SystemTime>) -> Option<Loaded> {
        let pos = self
            .cache
            .iter()
            .position(|c| c.path == path && c.dark == dark && c.modified == modified)?;
        let entry = self.cache.remove(pos);
        let cloned = entry.loaded.clone();
        self.cache.push(entry);
        Some(cloned)
    }

    fn insert_cache(&mut self, path: PathBuf, dark: bool, modified: Option<SystemTime>, loaded: Loaded) {
        self.cache.retain(|c| !(c.path == path && c.dark == dark));
        if self.cache.len() >= MAX_CACHE_ENTRIES {
            self.cache.remove(0);
        }
        self.cache.push(CachedPreview {
            path,
            dark,
            modified,
            loaded,
        });
    }
}

/// Frames of an animated GIF or WebP (None for still pictures).
fn animated_frames(path: &Path) -> Option<Vec<DecodedFrame>> {
    use image::AnimationDecoder;
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let frames = match ext.as_str() {
        "gif" => image::codecs::gif::GifDecoder::new(file).ok()?.into_frames(),
        "webp" => {
            let d = image::codecs::webp::WebPDecoder::new(file).ok()?;
            if !d.has_animation() {
                return None;
            }
            d.into_frames()
        }
        _ => return None,
    };
    let out: Vec<DecodedFrame> = frames
        .take(MAX_PLUGIN_FRAMES)
        .filter_map(Result::ok)
        .map(|f| {
            let (n, d) = f.delay().numer_denom_ms();
            let delay_ms = (n / d.max(1)).max(20);
            let mut img = f.into_buffer();
            if img.width() > 600 || img.height() > 600 {
                img = image::imageops::thumbnail(&img, 600, 600 * img.height() / img.width().max(1));
            }
            let (width, height) = img.dimensions();
            DecodedFrame {
                rgba: img.into_raw(),
                width,
                height,
                delay_ms,
                label: None,
            }
        })
        .collect();
    (out.len() > 1).then_some(out)
}

/// Reads a picture that a plugin has drawn. A `page` is never larger than a texture can be.
pub(crate) fn decode_frame(frame: ferret_plugins::ImageFrame, page: bool) -> Option<DecodedFrame> {
    const MAX_SIDE: u32 = 4096;
    let mut img = image::open(&frame.path);
    forget_frame(&frame.path);
    if let Ok(large) = &img
        && page
        && large.width().max(large.height()) > MAX_SIDE
    {
        img = Ok(large.thumbnail(MAX_SIDE, MAX_SIDE));
    }
    let img = img.ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(DecodedFrame {
        rgba: img.into_raw(),
        width,
        height,
        delay_ms: frame.delay_ms,
        label: frame.label,
    })
}

/// Written for one preview: once read, it would only fill the disk.
pub(crate) fn forget_frame(path: &Path) {
    let shared = ferret_plugins::sandbox::frames_dir().canonicalize().ok();
    if shared.is_some_and(|dir| path.starts_with(dir)) {
        let _ = std::fs::remove_file(path);
    }
}

fn decode_frames(frames: Vec<ferret_plugins::ImageFrame>) -> Vec<DecodedFrame> {
    let read = |(i, frame): (usize, ferret_plugins::ImageFrame)| {
        if i < MAX_PLUGIN_FRAMES {
            decode_frame(frame, false)
        } else {
            forget_frame(&frame.path);
            None
        }
    };
    frames.into_iter().enumerate().filter_map(read).collect()
}

/// The pictures that a block has in its place, by their number.
pub type Placed = Vec<(u32, DecodedFrame)>;
type Split = (Placed, Vec<ferret_plugins::ImageFrame>);

/// Those of an action, which shows no other ones.
pub(crate) fn placed_only(r: &mut ferret_plugins::Response) -> Placed {
    let (placed, others) = split_frames(&r.blocks, std::mem::take(&mut r.frames));
    others.iter().for_each(|f| forget_frame(&f.path));
    placed
}

pub(crate) fn show_placed(
    ctx: &egui::Context,
    placed: &[(u32, DecodedFrame)],
    to: &mut std::collections::BTreeMap<u32, TextureHandle>,
) {
    for (place, frame) in placed {
        let size = [frame.width as usize, frame.height as usize];
        let color = ColorImage::from_rgba_unmultiplied(size, &frame.rgba);
        let name = format!("ferret-plugin-inline-{place}");
        to.insert(*place, ctx.load_texture(name, color, TextureOptions::LINEAR));
    }
}

fn split_frames(blocks: &[PreviewBlock], frames: Vec<ferret_plugins::ImageFrame>) -> Split {
    let placed: std::collections::BTreeSet<usize> = blocks
        .iter()
        .filter_map(|b| match b {
            PreviewBlock::Picture { frame, .. } => Some(*frame as usize),
            _ => None,
        })
        .collect();
    let (mut inline, mut others) = (Vec::new(), Vec::new());
    for (i, frame) in frames.into_iter().enumerate() {
        if !placed.contains(&i) {
            others.push(frame);
        } else if inline.len() < MAX_INLINE {
            inline.extend(decode_frame(frame, true).map(|f| (i as u32, f)));
        } else {
            forget_frame(&frame.path);
        }
    }
    (inline, others)
}

/// A 3D model, read once as the frames are.
fn read_scene(path: &Path) -> Option<Arc<Scene>> {
    let scene = Scene::open(path);
    forget_frame(path);
    scene.map(Arc::new)
}

fn load(
    path: PathBuf,
    dark: bool,
    plugins: &[Plugin],
    opts: preview::LoadOptions,
    chosen: &Chosen,
    cancel: &worker::Cancel,
) -> Option<Loaded> {
    let props = props::properties(&path).ok()?;
    let own = || {
        preview::load_with(&path, dark, 600, opts, cancel)
            .map(Body::Core)
            .map_err(|e| e.to_string())
    };
    // Each plugin has its own controls.
    let none = ferret_plugins::Options::new();
    let options_of = |p: &Plugin| {
        if p.manifest.id == chosen.plugin {
            &chosen.values
        } else {
            &none
        }
    };
    let previewer = |p: &Plugin| p.previewer_of(&path, props.is_dir).cloned();
    let is_lazy = |p: &Plugin, r: &ferret_plugins::Response| {
        r.total_pages.is_some_and(|n| n > 0)
            && r.scene.is_none()
            && r.frames.iter().all(|f| f.delay_ms == 0)
            && previewer(p).is_some_and(|v| v.lazy_pages)
    };
    let shown_by = |p: &Plugin, r: ferret_plugins::Response| {
        let is_lazy = is_lazy(p, &r);
        let (inline, frames) = split_frames(&r.blocks, r.frames);
        let frames = decode_frames(frames);
        let lazy = r.total_pages.filter(|_| is_lazy).map(|total| {
            let first = frames.first().map(|f| [f.width, f.height]);
            Arc::new(LazySource {
                plugin: p.clone(),
                path: path.clone(),
                dark,
                options: options_of(p).clone(),
                sizes: LazySource::sizes(total, r.page_sizes, first),
            })
        });
        let controls = if r.controls.is_empty() {
            previewer(p).map(|v| v.controls).unwrap_or_default()
        } else {
            r.controls
        };
        Body::Plugin {
            plugin: p.manifest.id.clone(),
            actions: r.actions,
            name: p.manifest.name.clone(),
            text: r.text.unwrap_or_default(),
            blocks: r.blocks,
            frames,
            inline: Arc::new(inline),
            scene: r.scene.and_then(|p| read_scene(&p)),
            overlay: r.overlay.map(Box::new),
            total_pages: r.total_pages,
            controls,
            outline: Arc::new(r.outline),
            fill: r
                .fill
                .filter(|f| lazy.is_some() && p.manifest.actions.iter().any(|b| b.id == f.action))
                .map(Arc::new),
            arrange: r
                .arrange
                .filter(|a| lazy.is_some() && p.manifest.actions.iter().any(|b| b.id == *a)),
            lazy,
        }
    };
    // The first with something to show; when there is none, Ferret's own preview. One that
    // fails with a folder has nothing to say about it, but with a file it says why.
    let mut nothing = Vec::new();
    let mut found = None;
    let mut asked = String::new();
    for p in plugins {
        asked.clone_from(&p.manifest.id);
        if cancel.is_cancelled() {
            return None;
        }
        // A program of its own goes on to the end, so that its pictures are deleted.
        let mut watch = |_| !p.manifest.session || !cancel.is_cancelled();
        match p.render_preview_with(&path, dark, options_of(p), Duration::from_secs(15), &mut watch) {
            Err(ferret_plugins::PluginError::Cancelled) if cancel.is_cancelled() => return None,
            Err(e) if !props.is_dir => found = Some(Err(e.to_string())),
            Ok(r)
                if !r.blocks.is_empty()
                    || !r.frames.is_empty()
                    || r.scene.is_some()
                    || is_lazy(p, &r)
                    || !r.text.as_deref().unwrap_or("").trim().is_empty() =>
            {
                found = Some(Ok(shown_by(p, r)));
            }
            _ => {
                nothing.push(p.manifest.id.clone());
                continue;
            }
        }
        break;
    }
    let body = found.unwrap_or_else(own);
    let body = match body {
        // Animated GIF / WebP play like a plugin's frames.
        Ok(Body::Core(Preview::Image(_))) if !props.is_dir => match animated_frames(&path) {
            Some(frames) => Ok(Body::Plugin {
                plugin: String::new(),
                actions: Vec::new(),
                name: tr("Animation").into(),
                text: String::new(),
                blocks: Vec::new(),
                frames,
                scene: None,
                overlay: None,
                total_pages: None,
                controls: Vec::new(),
                lazy: None,
                arrange: None,
                inline: Arc::default(),
                fill: None,
                outline: Default::default(),
            }),
            None => body,
        },
        other => other,
    };
    let media = (!props.is_dir && (ferret_core::media::has_thumbnail(&path) || ferret_core::media::is_audio(&path)))
        .then(|| ferret_core::media::info(&path).ok())
        .flatten();
    Some(Loaded {
        props,
        body,
        media,
        asked,
        nothing,
    })
}

impl App {
    /// Starts a preview job when the single selected path changed.
    pub fn preview_follow_selection(&mut self) {
        self.follow_preview(self.settings.show_preview || self.preview.lightbox_open);
        if self.other.is_some() {
            self.swap_panes();
            self.follow_preview(self.settings.show_preview || self.preview.lightbox_open);
            self.swap_panes();
        }
    }

    /// With nothing selected inside a repository, it is what there is to see: what a plugin
    /// says of it and offers to do is at hand without leaving it.
    fn repository_in_front(&mut self) -> Option<PathBuf> {
        let crate::tab::Location::Dir(dir) = &self.tab().location else {
            return None;
        };
        if !self.marks.in_repository() || !self.plugins.iter().any(|p| p.previews_directories()) {
            return None;
        }
        let dir = dir.clone();
        if self.preview.root_of.as_ref().is_none_or(|(of, _)| *of != dir) {
            let root = ferret_plugins::repository_of(&dir).map(Path::to_path_buf);
            self.preview.root_of = Some((dir, root));
        }
        self.preview.root_of.as_ref()?.1.clone()
    }

    /// Starts a preview job for the pane currently in front.
    fn follow_preview(&mut self, enabled: bool) {
        if !enabled {
            return;
        }
        let target = match self.tab().selected_paths().as_slice() {
            [one] => Some(one.clone()),
            [] => self.repository_in_front(),
            _ => None,
        };
        // Inside an archive, files are previewed from a temporary copy (folders are not).
        let in_archive = self.tab().location.archive().map(|(a, _)| a.to_path_buf());
        let target = match (&in_archive, target) {
            // Big entries are not unpacked just to preview them.
            (Some(_), Some(t))
                if self
                    .tab()
                    .shown()
                    .iter()
                    .any(|e| e.path == t && (e.is_dir() || e.size > 128 << 20)) =>
            {
                None
            }
            (_, t) => t,
        };
        let archive_job = in_archive.and_then(|a| {
            let inner = crate::tab::archive_inner(&a, target.as_ref()?)?;
            let password = self.archives.passwords.get(&a).cloned();
            Some((a, inner, password))
        });
        // From a server, a small file is brought too.
        let from_server = target
            .as_ref()
            .filter(|_| self.tab().location.server().is_some())
            .and_then(|t| ferret_core::net_client::split(t));
        let listed = from_server.as_ref().and_then(|_| {
            let shown = self.tab().shown();
            shown.iter().find(|e| Some(&e.path) == target.as_ref())
        });
        let small = |e: &ferret_core::Entry| !e.is_dir() && e.size <= crate::server_ui::PREVIEW_LIMIT;
        let target = target.filter(|_| from_server.is_none() || listed.is_some_and(small));
        let dark = self.is_dark();
        let old = std::mem::take(&mut self.preview.old) && target == self.preview.path;
        if target == self.preview.path && dark == self.preview.dark && !old {
            return;
        }
        // The same file, read again because something has been saved or allowed: what there is
        // stays until then, and where it was.
        let again = self
            .preview
            .loaded
            .as_ref()
            .is_some_and(|l| Some(&l.props.path) == target.as_ref());
        let changing = std::mem::take(&mut self.preview.changing) || old || (again && self.preview.shown.pages() > 0);
        if target != self.preview.path && !std::mem::take(&mut self.preview.keep_opts) {
            self.preview.opts = preview::LoadOptions::default();
            self.preview.chosen = Chosen::default();
            self.preview.drafts.clear();
            self.preview.controls.clear();
            self.preview_tools.reset_for_new();
            if self.preview.graph_of != target {
                self.preview.graph = Default::default();
                self.preview.graph_of.clone_from(&target);
            }
        }
        if let Some(fill) = self.preview.shown.fill.as_ref().filter(|f| !f.written.is_empty())
            && let Some(loaded) = &self.preview.loaded
        {
            let of = loaded.props.path.clone();
            self.preview.filled.insert(of, fill.written.clone());
        }
        self.preview.path = target.clone();
        self.preview.dark = dark;
        self.preview.job = None;
        if !changing {
            self.preview.loaded = None;
            self.preview.texture = None;
            self.preview.shown = Default::default();
        }
        if let Some(path) = target {
            // The list knows it already: a server that does not answer must not stop the window.
            let known = self.tab().shown().iter().find(|e| e.path == path);
            // The top of the repository in front is a folder that no list holds, and what it
            // says changes without it changing: never from the ones kept.
            let top = self.preview.root_of.as_ref().and_then(|(_, root)| root.as_ref()) == Some(&path);
            // A top that the list holds is kept like any folder.
            let unlisted = top && known.is_none();
            let (is_dir, modified) = known.map_or((top, None), |e| (e.is_dir(), e.modified));
            self.preview.viewers = self.viewers_of(crate::viewers::kind_of(&path, is_dir));
            let opts = self.preview.opts;
            let chosen = self.preview.chosen.clone();
            if chosen == Chosen::default()
                && !unlisted
                && opts == preview::LoadOptions::default()
                && from_server.is_none()
                && let Some(cached) = self.preview.take_cached(&path, dark, modified)
            {
                self.preview.take_controls(&cached);
                self.preview.loaded = Some(cached);
                return;
            }
            let plugins = if opts.source && preview::has_source_view(&path) {
                Vec::new()
            } else {
                self.viewers_in_order(&self.preview.viewers.kind)
            };
            self.preview.job = Some(worker::spawn("preview", self.waker.clone(), move |out, cancel| {
                // The copy lives until the next one of a server takes its place.
                let mut copy = None;
                if let Some((base, inner)) = &from_server {
                    match ferret_core::net_client::copy_to_preview(base, inner, cancel) {
                        Ok(found) => copy = Some(found),
                        Err(_) => return,
                    }
                }
                let path = match copy {
                    Some((folder, file)) => {
                        if let Ok(mut last) = SERVER_COPY.lock() {
                            *last = Some(folder);
                        }
                        file
                    }
                    None => path,
                };
                let path = match archive_job {
                    Some((archive, inner, password)) => {
                        match ferret_core::archive::materialize(&archive, &inner, password.as_deref()) {
                            Ok(real) => real,
                            Err(_) => return,
                        }
                    }
                    None => path,
                };
                if let Some(loaded) = load(path, dark, &plugins, opts, &chosen, cancel)
                    && !cancel.is_cancelled()
                {
                    out.send(loaded);
                }
            }));
        }
    }

    /// How to get a rendered preview of the file shown, when an official plugin has one,
    /// and the tab of Settings › Plugins to go to.
    pub(super) fn plugin_hint(&self) -> Option<(String, PluginTab)> {
        if self.preview.opts.source {
            return None;
        }
        let name = preview::official_preview_plugin(self.preview.path.as_deref()?)?;
        match self.plugins.iter().find(|p| p.manifest.name == name) {
            Some(p) if self.settings.enabled_plugins.contains(&p.manifest.id) => None,
            Some(_) => Some((
                trf!("Turn on {name} to see this file with its format.", name = name),
                PluginTab::Installed,
            )),
            None => Some((
                trf!("Install {name} to see this file with its format.", name = name),
                PluginTab::Marketplace,
            )),
        }
    }

    fn upload_preview_textures(&mut self, ctx: &egui::Context) {
        let Some(loaded) = &self.preview.loaded else {
            return;
        };
        if let Ok(Body::Plugin { inline, .. }) = &loaded.body
            && self.preview.shown.inline.is_empty()
        {
            show_placed(ctx, inline, &mut self.preview.shown.inline);
        }
        match &loaded.body {
            Ok(Body::Core(Preview::Image(img))) if self.preview.texture.is_none() => {
                let color = ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
                self.preview.clear = img.rgba.chunks_exact(4).any(|p| p[3] < 255);
                self.preview.texture = Some(ctx.load_texture("ferret-preview", color, TextureOptions::LINEAR));
            }
            Ok(Body::Plugin {
                lazy: Some(source),
                text,
                frames,
                fill,
                outline,
                ..
            }) if self.preview.shown.lazy.is_none() => {
                self.preview.shown.outline = outline.clone();
                if let Some(fill) = fill {
                    let before = self.preview.filled.remove(&loaded.props.path);
                    let filling = crate::fill::Filling::new(fill.clone(), before.unwrap_or_default());
                    self.preview.shown.fill = Some(filling);
                }
                let mut pages = LazyPages::new(source.clone(), text, self.waker.clone());
                pages.begin_with(ctx, frames);
                self.preview.shown.start_lazy(pages);
            }
            Ok(Body::Plugin {
                lazy: None,
                frames,
                total_pages,
                ..
            }) if !self.preview.shown.has_frames() && !frames.is_empty() => {
                let load = |(i, frame): (usize, &DecodedFrame)| {
                    let size = [frame.width as usize, frame.height as usize];
                    let color = ColorImage::from_rgba_unmultiplied(size, &frame.rgba);
                    let tex = ctx.load_texture(format!("ferret-plugin-frame-{i}"), color, TextureOptions::LINEAR);
                    (tex, frame.delay_ms, frame.label.clone())
                };
                let pictures = frames.iter().enumerate().map(load).collect();
                let now = ctx.input(|i| i.time);
                self.preview.shown.start(pictures, *total_pages, now);
            }
            Ok(Body::Plugin { scene: Some(scene), .. }) if self.preview.shown.solid.is_none() => {
                self.preview.shown.solid = Some(crate::solid::Solid::new(scene.clone()));
            }
            _ => {}
        }
    }

    /// The previewed picture's texture (a still image or an animation's current frame).
    pub fn preview_texture(&self) -> Option<TextureHandle> {
        self.preview.texture.clone().or_else(|| {
            let shown = &self.preview.shown;
            let i = shown.current.min(shown.pictures.len().saturating_sub(1));
            shown.pictures.get(i).map(|(t, _, _)| t.clone())
        })
    }

    /// Loads the current file again with new options.
    pub fn reload_preview(&mut self, opts: preview::LoadOptions) {
        self.preview.opts = opts;
        self.preview.keep_opts = true;
        self.preview.path = None;
        self.preview_follow_selection();
    }

    /// A control of the plugin has another value: the preview is made again, and the one there
    /// is stays on screen meanwhile.
    pub fn choose_in_preview(&mut self, control: String, value: OptionValue) {
        if self.preview.chosen.plugin != self.preview.controls_of {
            self.preview.chosen = Chosen {
                plugin: self.preview.controls_of.clone(),
                values: Default::default(),
            };
        }
        self.preview.chosen.values.insert(control, value);
        self.preview.changing = true;
        self.preview.keep_opts = true;
        self.preview.path = None;
        self.preview_follow_selection();
    }

    pub fn preview_poll(&mut self, ctx: &egui::Context) {
        self.poll_one_preview(ctx);
        if self.other.is_some() {
            std::mem::swap(&mut self.preview, &mut self.other_preview);
            self.poll_one_preview(ctx);
            std::mem::swap(&mut self.preview, &mut self.other_preview);
        }
    }

    fn poll_one_preview(&mut self, ctx: &egui::Context) {
        self.poll_preview_graph();
        if self.preview.is_old(&self.waker) {
            self.preview.old = true;
        }
        let Some(loaded) = self.preview.job.as_ref().and_then(|job| job.drain().pop()) else {
            self.upload_preview_textures(ctx);
            return;
        };
        self.preview.job = None;
        self.preview.texture = None;
        self.preview.graph.renew_grids();
        let before = std::mem::take(&mut self.preview.shown);
        let changed = self.preview.loaded.is_some();
        if let Some(path) = self.preview.path.clone()
            && self.preview.opts == preview::LoadOptions::default()
            && self.preview.chosen == Chosen::default()
            // The date of a folder does not say that its repository has changed.
            && !(loaded.props.is_dir && matches!(loaded.body, Ok(Body::Plugin { .. })))
            // Several large models would fill the memory.
            && !matches!(&loaded.body, Ok(Body::Plugin { scene: Some(s), .. }) if s.triangles() > 100_000)
        {
            let modified = loaded.props.modified;
            self.preview
                .insert_cache(path, self.preview.dark, modified, loaded.clone());
        }
        self.preview.take_controls(&loaded);
        self.preview.loaded = Some(loaded);
        self.upload_preview_textures(ctx);
        if changed {
            self.preview.shown.go_on_from(before);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_cache_hits_and_zoom_clamps() {
        let mut state = PreviewState::default();
        state.set_zoom(100.0);
        assert_eq!(state.shown.zoom, crate::picture::MAX_ZOOM);
        state.set_zoom(0.01);
        assert_eq!(state.shown.zoom, crate::picture::MIN_ZOOM);

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("note.txt");
        std::fs::write(&file, "hello").unwrap();
        let props = props::properties(&file).unwrap();
        let loaded = Loaded {
            props: props.clone(),
            body: Ok(Body::Core(Preview::Text {
                language: "Plain Text".into(),
                lines: Vec::new(),
                truncated: false,
            })),
            media: None,
            asked: String::new(),
            nothing: Vec::new(),
        };
        state.insert_cache(file.clone(), true, props.modified, loaded);
        assert!(state.take_cached(&file, true, props.modified).is_some());
        assert!(state.take_cached(&file, false, props.modified).is_none());
        assert!(state.take_cached(&file, true, None).is_none());
        state.clear_cache();
        assert!(state.take_cached(&file, true, props.modified).is_none());
    }
}
