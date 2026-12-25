//! The right-hand previewer. Loading runs on a worker per selection; changing the
//! selection drops (and so cancels) the previous job.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, Color32, ColorImage, RichText, Sense, TextureHandle, TextureOptions};
use crisol::theme;
use ferret_core::format;
use ferret_core::preview::{self, Preview};
use ferret_core::props::{self, Properties};
use ferret_core::scene::Scene;
use ferret_core::settings::DEFAULT_PREVIEW_WIDTH;
use ferret_core::worker::{self, Job};
use ferret_plugins::{Plugin, PreviewBlock, StyledSpan};

use crate::app::App;
use crate::commands::Command;
use crate::plugin_graph::GraphUi;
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
        /// A 3D model.
        scene: Option<Arc<Scene>>,
        total_pages: Option<u32>,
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
    /// Reload with `opts` kept (Load more, source toggle).
    keep_opts: bool,
    /// The plugins that can show the item.
    pub viewers: crate::viewers::Viewers,
}

impl PreviewState {
    /// Whether a preview is still being made.
    pub fn loading(&self) -> bool {
        self.job.is_some()
    }

    /// Makes the preview again, with nothing of before.
    pub(crate) fn start_again(&mut self) {
        self.cache.clear();
        self.path = None;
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

fn decode_frames(frames: Vec<ferret_plugins::ImageFrame>) -> Vec<DecodedFrame> {
    let shared = ferret_plugins::sandbox::frames_dir().canonicalize().ok();
    frames
        .into_iter()
        .enumerate()
        .filter_map(|(i, frame)| {
            let img = (i < MAX_PLUGIN_FRAMES).then(|| image::open(&frame.path));
            // Written for this one preview: once read, it would only fill the disk.
            if shared.as_ref().is_some_and(|dir| frame.path.starts_with(dir)) {
                let _ = std::fs::remove_file(&frame.path);
            }
            let img = img?.ok()?.to_rgba8();
            let (width, height) = img.dimensions();
            Some(DecodedFrame {
                rgba: img.into_raw(),
                width,
                height,
                delay_ms: frame.delay_ms,
                label: frame.label,
            })
        })
        .collect()
}

/// A 3D model, read once as the frames are.
fn read_scene(path: &Path) -> Option<Arc<Scene>> {
    let scene = Scene::open(path);
    let shared = ferret_plugins::sandbox::frames_dir().canonicalize().ok();
    if shared.is_some_and(|dir| path.starts_with(dir)) {
        let _ = std::fs::remove_file(path);
    }
    scene.map(Arc::new)
}

fn load(
    path: PathBuf,
    dark: bool,
    plugins: &[Plugin],
    opts: preview::LoadOptions,
    cancel: &worker::Cancel,
) -> Option<Loaded> {
    let props = props::properties(&path).ok()?;
    let own = || {
        preview::load_with(&path, dark, 600, opts, cancel)
            .map(Body::Core)
            .map_err(|e| e.to_string())
    };
    let shown_by = |p: &Plugin, r: ferret_plugins::Response| Body::Plugin {
        plugin: p.manifest.id.clone(),
        actions: r.actions,
        name: p.manifest.name.clone(),
        text: r.text.unwrap_or_default(),
        blocks: r.blocks,
        frames: decode_frames(r.frames),
        scene: r.scene.and_then(|p| read_scene(&p)),
        total_pages: r.total_pages,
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
        match p.render_preview(&path, dark, Duration::from_secs(15)) {
            Err(e) if !props.is_dir => found = Some(Err(e.to_string())),
            Ok(r)
                if !r.blocks.is_empty()
                    || !r.frames.is_empty()
                    || r.scene.is_some()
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
                total_pages: None,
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

    /// Starts a preview job for the pane currently in front.
    fn follow_preview(&mut self, enabled: bool) {
        if !enabled {
            return;
        }
        let target = match self.tab().selected_paths().as_slice() {
            [one] => Some(one.clone()),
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
        if target == self.preview.path && dark == self.preview.dark {
            return;
        }
        if target != self.preview.path && !std::mem::take(&mut self.preview.keep_opts) {
            self.preview.opts = preview::LoadOptions::default();
            self.preview_tools.reset_for_new();
            if self.preview.graph_of != target {
                self.preview.graph = Default::default();
                self.preview.graph_of.clone_from(&target);
            }
        }
        self.preview.path = target.clone();
        self.preview.dark = dark;
        self.preview.loaded = None;
        self.preview.texture = None;
        self.preview.shown = Default::default();
        self.preview.job = None;
        if let Some(path) = target {
            self.preview.viewers = self.viewers_of(crate::viewers::kind_of(&path, path.is_dir()));
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            let opts = self.preview.opts;
            if opts == preview::LoadOptions::default()
                && from_server.is_none()
                && let Some(cached) = self.preview.take_cached(&path, dark, modified)
            {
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
                if let Some(loaded) = load(path, dark, &plugins, opts, cancel)
                    && !cancel.is_cancelled()
                {
                    out.send(loaded);
                }
            }));
        }
    }

    /// How to get a rendered preview of the file shown, when an official plugin has one,
    /// and the tab of Settings › Plugins to go to.
    fn plugin_hint(&self) -> Option<(String, PluginTab)> {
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
        match &loaded.body {
            Ok(Body::Core(Preview::Image(img))) if self.preview.texture.is_none() => {
                let color = ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
                self.preview.clear = img.rgba.chunks_exact(4).any(|p| p[3] < 255);
                self.preview.texture = Some(ctx.load_texture("ferret-preview", color, TextureOptions::LINEAR));
            }
            Ok(Body::Plugin {
                frames, total_pages, ..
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
        if self.preview.loaded.is_some() {
            self.upload_preview_textures(ctx);
            return;
        }
        let Some(job) = &self.preview.job else { return };
        let Some(loaded) = job.drain().pop() else { return };
        self.preview.job = None;
        self.preview.shown = Default::default();
        if let Some(path) = self.preview.path.clone()
            && self.preview.opts == preview::LoadOptions::default()
            // The date of a folder does not say that its repository has changed.
            && !(loaded.props.is_dir && matches!(loaded.body, Ok(Body::Plugin { .. })))
            // Several large models would fill the memory.
            && !matches!(&loaded.body, Ok(Body::Plugin { scene: Some(s), .. }) if s.triangles() > 100_000)
        {
            let modified = loaded.props.modified;
            self.preview
                .insert_cache(path, self.preview.dark, modified, loaded.clone());
        }
        self.preview.loaded = Some(loaded);
        self.upload_preview_textures(ctx);
    }

    pub fn ui_preview(&mut self, ui: &mut egui::Ui) -> Vec<Command> {
        let mut commands = Vec::new();
        let t = theme::current(ui.ctx());
        let panel_rect = ui.max_rect();
        // Inside a split the column width is a share of that pane, not the window edge.
        if self.other.is_none() {
            let drag_rect =
                egui::Rect::from_min_max(panel_rect.min, egui::pos2(panel_rect.min.x + 6.0, panel_rect.max.y));
            let drag_resp = ui.interact(
                drag_rect,
                ui.scope_id().with("preview-resize-handle"),
                Sense::drag() | Sense::click(),
            );
            if drag_resp.hovered() || drag_resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if drag_resp.dragged() {
                let new_w = (f32::from(self.settings.preview_width) - drag_resp.drag_delta().x)
                    .round()
                    .clamp(160.0, 560.0) as u16;
                self.settings.preview_width = new_w;
            }
            if drag_resp.double_clicked() {
                self.settings.preview_width = DEFAULT_PREVIEW_WIDTH;
                self.save_settings();
            } else if drag_resp.drag_stopped() {
                self.save_settings();
            }
        }

        self.preview_tools.hovered = ui.rect_contains_pointer(panel_rect);
        if self.ui_mypc_device_details(ui, &mut commands) {
            return commands;
        }

        let has_image = matches!(
            self.preview.loaded.as_ref().and_then(|l| l.body.as_ref().ok()),
            Some(Body::Core(Preview::Image(_)))
        ) || self.preview.shown.has_frames();
        let is_animated = self.preview.shown.is_animated();
        let copyable_text = self
            .preview
            .loaded
            .as_ref()
            .and_then(|l| l.body.as_ref().ok())
            .and_then(extract_copyable_text);
        let text_language = match self.preview.loaded.as_ref().and_then(|l| l.body.as_ref().ok()) {
            Some(Body::Core(Preview::Text { language, .. })) => Some(language.clone()),
            Some(Body::Plugin { blocks, .. }) => blocks.iter().find_map(|b| match b {
                PreviewBlock::Code { language, .. } => language.clone(),
                _ => None,
            }),
            _ => None,
        };
        // With Ferret's own preview the source is what is shown already.
        let own = self.settings.preview_with.get(&self.preview.viewers.kind);
        let own = own.is_some_and(|v| v == crate::viewers::FERRET);
        let source_toggle = !own && self.preview.path.as_deref().is_some_and(preview::has_source_view);
        let mut reload: Option<preview::LoadOptions> = None;

        ui.horizontal(|ui| {
            Label::new(tr("Previewer")).strong().show(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.preview.loaded.is_some()
                    && IconButton::new("maximize-2", tr("Expand preview (Shift+Space)"))
                        .show(ui, &mut self.icons)
                        .clicked()
                {
                    commands.push(Command::TogglePreviewLightbox);
                }
                if self.preview.loaded.is_some()
                    && IconButton::new("external-link", tr("Open with default app (Ctrl+Enter)"))
                        .show(ui, &mut self.icons)
                        .clicked()
                {
                    commands.push(Command::OpenWithDefault);
                }
                if let Some(txt) = &copyable_text
                    && IconButton::new("copy", tr("Copy preview text"))
                        .show(ui, &mut self.icons)
                        .clicked()
                {
                    ui.ctx().copy_text(txt.clone());
                    self.toasts
                        .add(Toast::new(ToastKind::Success, tr("Copied preview text")));
                }
                if let (Some(txt), Some(lang)) = (&copyable_text, &text_language)
                    && IconButton::new("file-code", tr("Copy as Markdown code block"))
                        .show(ui, &mut self.icons)
                        .clicked()
                {
                    ui.ctx().copy_text(crate::preview_tools::as_markdown(lang, txt));
                    self.toasts
                        .add(Toast::new(ToastKind::Success, tr("Copied as Markdown")));
                }
                let searchable = match self.preview.loaded.as_ref().and_then(|l| l.body.as_ref().ok()) {
                    Some(Body::Core(Preview::Text { .. })) => true,
                    // Only pictures: nothing to find.
                    Some(Body::Plugin { text, blocks, .. }) => !text.is_empty() || !blocks.is_empty(),
                    _ => false,
                };
                if searchable
                    && IconButton::new("search", tr("Find in preview (Ctrl+F over the preview)"))
                        .show(ui, &mut self.icons)
                        .clicked()
                {
                    let open = self.preview_tools.search.is_some();
                    self.preview_tools.search = if open { None } else { Some(String::new()) };
                }
                if source_toggle {
                    let (icon, tip) = if self.preview.opts.source {
                        ("eye", tr("Show rendered"))
                    } else {
                        ("code", tr("Show source"))
                    };
                    if IconButton::new(icon, tip).show(ui, &mut self.icons).clicked() {
                        reload = Some(preview::LoadOptions {
                            source: !self.preview.opts.source,
                            ..self.preview.opts
                        });
                    }
                }
                if has_image && self.preview.shown.pages() == 0 && self.preview.shown.solid.is_none() {
                    self.preview.shown.ui_zoom(ui);
                }
                if is_animated {
                    let label = if self.preview.shown.paused {
                        tr("Play")
                    } else {
                        tr("Pause")
                    };
                    if Button::new(label)
                        .size(Size::Sm)
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                    {
                        self.preview.shown.paused = !self.preview.shown.paused;
                    }
                }
            });
        });
        ui.separator();
        let selection = self.tab().selected.len();
        let plugin_hint = self.plugin_hint();
        let playable = self.preview.loaded.as_ref().filter(|l| !l.props.is_dir);
        if let Some(path) = playable.map(|l| l.props.path.clone()) {
            self.ui_player(ui, &path);
        }
        let Some(loaded) = &self.preview.loaded else {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                if self.preview.job.is_some() {
                    ui.spinner();
                } else {
                    let msg = if selection > 1 {
                        trf!("{selection} items selected", selection = selection)
                    } else {
                        tr("Select a file to preview").into()
                    };
                    ui.label(RichText::new(msg).color(t.text_muted));
                }
            });
            return commands;
        };
        let p = &loaded.props;
        ui.label(RichText::new(&p.name).strong().size(crate::fonts::size(ui.ctx(), 15.0)));
        let kind = if p.is_dir {
            tr("Folder").to_owned()
        } else {
            let kind = format!("{} · {}", p.kind, format::size(p.size));
            let length = loaded.media.as_ref().and_then(|m| m.duration);
            match (&loaded.body, length) {
                (_, Some(length)) => format!("{kind} · {}", ferret_core::media::format_duration(length)),
                (Ok(Body::Core(Preview::Image(img))), _) => {
                    format!("{kind} · {} × {} px", img.source_width, img.source_height)
                }
                _ => kind,
            }
        };
        ui.label(
            RichText::new(kind)
                .color(t.text_muted)
                .size(crate::fonts::size(ui.ctx(), 12.0)),
        );
        ui.add_space(4.0);
        self.ui_viewers(ui);
        // The choice may ask for another preview.
        let Some(loaded) = &self.preview.loaded else {
            return commands;
        };
        let p = &loaded.props;
        if self.preview_tools.search.is_some() {
            let found = match &loaded.body {
                Ok(Body::Core(Preview::Text { lines, .. })) => {
                    crate::preview_tools::matches(lines, self.preview_tools.search.as_deref().unwrap_or(""))
                }
                Ok(Body::Plugin { text, blocks, .. }) => {
                    let lines = plugin_lines(text, blocks);
                    plugin_matches(&lines, self.preview_tools.search.as_deref().unwrap_or(""))
                }
                _ => Vec::new(),
            };
            if matches!(
                &loaded.body,
                Ok(Body::Core(Preview::Text { .. })) | Ok(Body::Plugin { .. })
            ) {
                crate::preview_tools::search_bar(ui, &mut self.icons, &mut self.preview_tools, &found);
            }
        }
        if self.preview.shown.pages() > 0 {
            ui.horizontal(|ui| {
                self.preview.shown.ui_page_bar(ui, &mut self.icons);
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| self.preview.shown.ui_zoom(ui));
            });
            // A match in the text takes to its page.
            if let Ok(Body::Plugin { text, blocks, .. }) = &loaded.body
                && blocks.is_empty()
                && let Some(line) = self.preview_tools.scroll_to_line.take()
            {
                let page = text.lines().take(line + 1).filter(|l| l.starts_with(PAGE_BREAK));
                self.preview.shown.turn_to(page.count());
            }
        }
        let rows = 1.0 + f32::from(u8::from(p.read_only)) + 2.0 * f32::from(u8::from(p.link_target.is_some()));
        // In a narrow panel the buttons take two lines.
        let buttons = if ui.available_width() < 250.0 { 100.0 } else { 68.0 };
        let body_height = (ui.available_height() - buttons - rows * 26.0).max(120.0);
        // The video itself is over this: a still of it would only be in the way.
        let in_player = self.playback.picture_of(&p.path).is_some();
        let mut to_plugins = None;
        let mut action: Option<PreviewAction> = None;
        let mut expand = false;
        let graph_menu = self.preview_graph_menu(loaded);
        let light = !self.is_dark();
        let is_folder_preview = matches!(&loaded.body, Ok(Body::Core(Preview::Folder { .. })));
        egui::Frame::new()
            .fill(t.sunken)
            .corner_radius(crisol::style::get(ui.ctx()).container())
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(body_height);
                let scroll = if is_folder_preview {
                    egui::ScrollArea::vertical()
                } else {
                    egui::ScrollArea::both()
                };
                let width = ui.available_width();
                scroll.auto_shrink([false, false]).show(ui, |ui| {
                    match &loaded.body {
                        Err(e) => {
                            ui.label(RichText::new(e).color(t.text_muted));
                        }
                        Ok(Body::Plugin {
                            plugin,
                            actions,
                            text,
                            blocks,
                            ..
                        }) => {
                            let more = !blocks.is_empty();
                            let still = self.settings.reduced_motion;
                            // At full window, the pages are read there.
                            if !self.preview.lightbox_open {
                                let mut floor = !self.preview.no_floor;
                                let around = crate::solid::Around {
                                    icons: &mut self.icons,
                                    waker: &self.waker,
                                    floor: &mut floor,
                                    still,
                                    dark: !light,
                                };
                                expand |= self.preview.shown.ui_frames(ui, more, still, around);
                                self.preview.no_floor = !floor;
                            }
                            let tools = &mut self.preview_tools;
                            let query = tools.search.as_deref().unwrap_or("");
                            let lines = if query.is_empty() {
                                Vec::new()
                            } else {
                                plugin_lines(text, blocks)
                            };
                            let found = plugin_matches(&lines, query);
                            let mut find = (!found.is_empty()).then(|| PluginFind {
                                current: found.get(tools.search_index.min(found.len() - 1)).copied(),
                                lines: &lines,
                                found: &found,
                                scroll_to: &mut tools.scroll_to_line,
                            });
                            if !blocks.is_empty() {
                                let mut graph = GraphUi {
                                    icons: &mut self.icons,
                                    state: &mut self.preview.graph,
                                    menu: &graph_menu,
                                    event: None,
                                };
                                let pressed = graph.buttons(ui, actions);
                                show_plugin_blocks(ui, blocks, &t, find.as_mut(), Some(&mut graph));
                                if let Some(event) = graph.event.take().or(pressed) {
                                    let path = loaded.props.path.clone();
                                    self.preview.graph.chosen = Some((plugin.clone(), path, event));
                                    ui.ctx().request_repaint();
                                }
                            } else if !self.preview.shown.has_frames() && !text.is_empty() {
                                let r = ui.label(RichText::new(text).font(crate::fonts::monospace(ui.ctx(), 12.0)));
                                if let Some(find) = &mut find {
                                    find.mark(ui, 0, r.rect, t.warning);
                                }
                            }
                        }
                        Ok(Body::Core(Preview::Folder { items, entries })) => {
                            action = show_folder_preview(ui, &mut self.icons, &self.sizes, light, *items, entries, &t);
                        }
                        Ok(Body::Core(Preview::Text {
                            language,
                            lines,
                            truncated,
                        })) => {
                            to_plugins = plugin_hint_card(ui, plugin_hint.as_ref(), width);
                            let tools = &mut self.preview_tools;
                            let found = tools
                                .search
                                .as_deref()
                                .map(|q| crate::preview_tools::matches(lines, q))
                                .unwrap_or_default();
                            let current = found
                                .get(tools.search_index.min(found.len().saturating_sub(1)))
                                .copied();
                            let query = tools.search.clone();
                            if crate::preview_tools::text_body(
                                ui,
                                language,
                                lines,
                                *truncated,
                                query.as_deref(),
                                current,
                                &mut tools.scroll_to_line,
                            ) {
                                reload = Some(preview::LoadOptions {
                                    text_limit: self.preview.opts.text_limit.saturating_mul(4),
                                    ..self.preview.opts
                                });
                            }
                        }
                        Ok(Body::Core(Preview::Binary { size, .. })) => {
                            to_plugins = plugin_hint_card(ui, plugin_hint.as_ref(), width);
                            let bytes = self.preview_tools.show_bytes;
                            if !bytes {
                                nothing_to_see(ui, &mut self.icons, &loaded.props, light, width);
                            }
                            let label = if bytes {
                                tr("Hide its bytes")
                            } else {
                                tr("Show its bytes")
                            };
                            ui.allocate_ui(egui::vec2(width, 28.0), |ui| {
                                ui.vertical_centered(|ui| {
                                    let button = Button::new(label).size(Size::Sm).variant(ButtonVariant::Ghost);
                                    if button.show(ui).clicked() {
                                        self.preview_tools.show_bytes = !bytes;
                                    }
                                });
                            });
                            if bytes {
                                crate::preview_tools::hex_view(
                                    ui,
                                    &mut self.icons,
                                    &mut self.preview_tools,
                                    &loaded.props.path,
                                    *size,
                                );
                            }
                        }
                        Ok(Body::Core(Preview::Image(_))) if in_player => {}
                        Ok(Body::Core(Preview::Image(_))) => {
                            if let Some(tex) = &self.preview.texture {
                                let mut room = ui.available_size();
                                if loaded.media.is_some() {
                                    // Its details go right under it.
                                    let size = tex.size_vec2();
                                    room.y = room.y.min(size.y * crate::picture::fit(size, room));
                                }
                                let zoom = &mut self.preview.shown.zoom;
                                let shown =
                                    crate::picture::show(ui, tex, tr("Picture"), room, zoom, self.preview.clear);
                                expand |= shown.double_clicked();
                            }
                        }
                        Ok(Body::Core(body)) => show_body(ui, body, t.text_muted),
                    }
                    if let Some(info) = &loaded.media {
                        media_details(ui, &mut self.icons, info, width);
                    }
                });
            });
        if expand {
            commands.push(Command::TogglePreviewLightbox);
        }
        if let Some(tab) = to_plugins {
            if tab == PluginTab::Marketplace {
                commands.push(Command::OpenMarketplace);
            } else {
                self.settings_open = true;
                self.settings_page = crate::app::SettingsPage::Plugins;
                self.plugin_catalog.tab = tab;
            }
        }
        match action {
            Some(PreviewAction::OpenFile(target)) => commands.push(Command::Open(target)),
            Some(PreviewAction::LaunchFolder { path, label, rect }) => {
                let now = ui.input(|i| i.time);
                self.anim.ripple(rect.center(), t.accent, now);
                self.anim.start_window_launch(path, label, rect, now);
            }
            None => {}
        }
        ui.add_space(8.0);
        egui::Grid::new("preview-meta")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                let row = |ui: &mut egui::Ui, k: &str, v: String| {
                    ui.label(
                        RichText::new(k)
                            .color(t.text_muted)
                            .size(crate::fonts::size(ui.ctx(), 12.0)),
                    );
                    let text = RichText::new(v).size(crate::fonts::size(ui.ctx(), 12.0));
                    ui.scope(|ui| {
                        ui.set_max_width((panel_rect.width() - 110.0).max(80.0));
                        ui.add(egui::Label::new(text).wrap());
                    });
                    ui.end_row();
                };
                if p.read_only {
                    row(ui, tr("Changes"), tr("Read only").into());
                }
                if let Some(m) = p.modified {
                    row(ui, tr("Modified"), format::absolute(m));
                }
                if let Some(target) = &p.link_target {
                    row(ui, tr("Link to"), target.display().to_string());
                }
            });
        let path = p.path.clone();
        let copy_target = path.clone();
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if Button::new(tr("Details"))
                .size(Size::Sm)
                .variant(ButtonVariant::Secondary)
                .show(ui)
                .clicked()
            {
                commands.push(Command::Details);
            }
            if Button::new(tr("Copy path"))
                .size(Size::Sm)
                .variant(ButtonVariant::Secondary)
                .show(ui)
                .clicked()
            {
                ui.ctx().copy_text(copy_target.display().to_string());
                self.toasts.add(Toast::new(ToastKind::Success, tr("Path copied")));
            }
            if Button::new(tr("Open"))
                .size(Size::Sm)
                .variant(ButtonVariant::Primary)
                .show(ui)
                .clicked()
            {
                commands.push(Command::Open(path));
            }
        });
        if let Some(opts) = reload {
            self.reload_preview(opts);
        }
        commands
    }
}

fn show_body(ui: &mut egui::Ui, body: &Preview, muted: Color32) {
    match body {
        Preview::Text {
            language,
            lines,
            truncated,
        } => {
            ui.label(
                RichText::new(language)
                    .size(crate::fonts::size(ui.ctx(), 11.0))
                    .color(muted),
            );
            let mut job = egui::text::LayoutJob::default();
            for (i, line) in lines.iter().enumerate() {
                if i > 0 {
                    job.append(
                        "\n",
                        0.0,
                        egui::TextFormat::simple(crate::fonts::monospace(ui.ctx(), 12.0), muted),
                    );
                }
                for span in line {
                    let mut format = egui::TextFormat::simple(
                        crate::fonts::monospace(ui.ctx(), 12.0),
                        Color32::from_rgb(span.color[0], span.color[1], span.color[2]),
                    );
                    format.italics = span.italic;
                    job.append(&span.text, 0.0, format);
                }
            }
            ui.add(
                egui::Label::new(job)
                    .wrap_mode(egui::TextWrapMode::Extend)
                    .selectable(true),
            );
            if *truncated {
                ui.label(
                    RichText::new(tr("… preview truncated"))
                        .color(muted)
                        .size(crate::fonts::size(ui.ctx(), 11.0)),
                );
            }
        }
        // Drawn by `picture::show`.
        Preview::Image(_) => {}
        Preview::Binary { .. } => {
            ui.label(RichText::new(tr("There is no preview for this kind of file.")).color(muted));
        }
        Preview::Folder { .. } | Preview::Audio => {}
    }
}

fn parse_hex_color(hex: &str) -> Option<Color32> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

#[derive(Clone)]
struct RenderSpan {
    text: String,
    color: Color32,
    bold: bool,
    italic: bool,
    code: bool,
    highlight: bool,
    url: Option<String>,
}

fn styled_to_render_spans(spans: &[StyledSpan], default_color: Color32) -> Vec<RenderSpan> {
    let mut out = Vec::with_capacity(spans.len());
    for s in spans {
        let color = s.color.as_deref().and_then(parse_hex_color).unwrap_or(default_color);
        let base = RenderSpan {
            text: s.text.clone(),
            color,
            bold: s.bold,
            italic: s.italic,
            code: false,
            highlight: s.highlight,
            url: s.url.clone(),
        };
        if base.url.is_some() || base.highlight {
            out.push(base);
        } else {
            expand_plugin_inline(&base, &mut out);
        }
    }
    out
}

fn expand_plugin_inline(span: &RenderSpan, out: &mut Vec<RenderSpan>) {
    let mut hl_parts = Vec::new();
    let mut rest = span.text.as_str();
    while let Some(open) = rest.find("==") {
        let before = &rest[..open];
        let after_open = &rest[open + 2..];
        if let Some(close) = after_open.find("==")
            && close > 0
        {
            if !before.is_empty() {
                hl_parts.push(RenderSpan {
                    text: before.to_owned(),
                    ..span.clone()
                });
            }
            hl_parts.push(RenderSpan {
                text: after_open[..close].to_owned(),
                highlight: true,
                ..span.clone()
            });
            rest = &after_open[close + 2..];
        } else {
            break;
        }
    }
    if !rest.is_empty() {
        hl_parts.push(RenderSpan {
            text: rest.to_owned(),
            ..span.clone()
        });
    }
    for part in hl_parts {
        let mut s = part.text.as_str();
        while let Some(pos) = match (s.find("https://"), s.find("http://")) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        } {
            if pos > 0 {
                out.push(RenderSpan {
                    text: s[..pos].to_owned(),
                    ..part.clone()
                });
            }
            let cand = &s[pos..];
            let end = cand.find(char::is_whitespace).unwrap_or(cand.len());
            let raw = &cand[..end];
            let url = raw.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']']);
            if url.len() > "http://".len() {
                out.push(RenderSpan {
                    text: url.to_owned(),
                    url: Some(url.to_owned()),
                    ..part.clone()
                });
                let trail = &raw[url.len()..];
                if !trail.is_empty() {
                    out.push(RenderSpan {
                        text: trail.to_owned(),
                        ..part.clone()
                    });
                }
            } else {
                out.push(RenderSpan {
                    text: raw.to_owned(),
                    ..part.clone()
                });
            }
            s = &cand[end..];
        }
        if !s.is_empty() {
            out.push(RenderSpan {
                text: s.to_owned(),
                ..part.clone()
            });
        }
    }
}

fn highlight_bg(t: &crisol::Theme) -> Color32 {
    if t.background.r() < 128 {
        Color32::from_rgba_unmultiplied(234, 179, 8, 80)
    } else {
        Color32::from_rgba_unmultiplied(255, 224, 102, 120)
    }
}

fn show_inline_spans(ui: &mut egui::Ui, spans: &[RenderSpan], font_size: f32, t: &crisol::Theme) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        paint_inline_spans(ui, spans, font_size, t);
    });
}

fn paint_inline_spans(ui: &mut egui::Ui, spans: &[RenderSpan], font_size: f32, t: &crisol::Theme) {
    let hl_bg = highlight_bg(t);
    let size = crate::fonts::size(ui.ctx(), font_size);
    for span in spans {
        let mut rich = RichText::new(&span.text).size(size);
        if span.code {
            rich = rich.font(crate::fonts::monospace(ui.ctx(), (font_size - 0.5).max(10.0)));
        }
        if span.bold {
            rich = rich.strong();
        }
        if span.italic {
            rich = rich.italics();
        }
        if span.highlight {
            rich = rich.background_color(hl_bg);
        }
        if let Some(url) = &span.url {
            rich = rich.color(t.link);
            ui.add(egui::Hyperlink::from_label_and_url(rich, url))
                .on_hover_text(url);
        } else {
            rich = rich.color(span.color);
            ui.add(egui::Label::new(rich).selectable(true));
        }
    }
}

fn append_styled_spans(
    job: &mut egui::text::LayoutJob,
    spans: &[StyledSpan],
    font: egui::FontId,
    default_color: Color32,
) {
    for span in spans {
        let color = span.color.as_deref().and_then(parse_hex_color).unwrap_or(default_color);
        let mut format = egui::TextFormat::simple(font.clone(), color);
        format.italics = span.italic;
        if span.bold {
            format.color = color;
        }
        job.append(&span.text, 0.0, format);
    }
}

pub(crate) fn show_plugin_blocks(
    ui: &mut egui::Ui,
    blocks: &[PreviewBlock],
    t: &crisol::Theme,
    mut find: Option<&mut PluginFind<'_>>,
    mut graph: Option<&mut GraphUi<'_>>,
) {
    let text_color = t.text;
    let muted = t.text_muted;
    for (idx, block) in blocks.iter().enumerate() {
        let top = ui.cursor().top();
        match block {
            PreviewBlock::Heading { level, text } => {
                let size = match level {
                    1 => 20.0,
                    2 => 17.0,
                    _ => 15.0,
                };
                ui.label(RichText::new(text).strong().size(crate::fonts::size(ui.ctx(), size)));
                if *level == 1 {
                    ui.separator();
                }
            }
            PreviewBlock::Paragraph { spans } => {
                let render = styled_to_render_spans(spans, text_color);
                show_inline_spans(ui, &render, 13.0, t);
            }
            PreviewBlock::Code { language, lines } => {
                egui::Frame::new()
                    .fill(t.surface)
                    .stroke(egui::Stroke::new(1.0, t.border))
                    .corner_radius(6.0)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        if let Some(lang) = language {
                            ui.label(
                                RichText::new(lang)
                                    .size(crate::fonts::size(ui.ctx(), 11.0))
                                    .color(muted),
                            );
                            ui.add_space(2.0);
                        }
                        let mut job = egui::text::LayoutJob::default();
                        let font = crate::fonts::monospace(ui.ctx(), 12.0);
                        let num_width = lines.len().max(1).to_string().len();
                        for (i, line) in lines.iter().enumerate() {
                            if i > 0 {
                                job.append("\n", 0.0, egui::TextFormat::simple(font.clone(), muted));
                            }
                            let gutter = format!("{:>width$}  ", i + 1, width = num_width);
                            job.append(&gutter, 0.0, egui::TextFormat::simple(font.clone(), muted));
                            append_styled_spans(&mut job, line, font.clone(), text_color);
                        }
                        egui::ScrollArea::horizontal()
                            .id_salt(("plugin-code-scroll", idx))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(job)
                                        .wrap_mode(egui::TextWrapMode::Extend)
                                        .selectable(true),
                                );
                            });
                    });
            }
            PreviewBlock::Table { title, headers, rows } => {
                if let Some(title) = title {
                    ui.label(RichText::new(title).strong());
                }
                egui::ScrollArea::horizontal()
                    .id_salt(("plugin-table-scroll", idx))
                    .show(ui, |ui| {
                        egui::Grid::new(("plugin-table", idx))
                            .striped(true)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                if !headers.is_empty() {
                                    for h in headers {
                                        ui.label(RichText::new(h).strong());
                                    }
                                    ui.end_row();
                                }
                                for row in rows {
                                    for cell in row {
                                        ui.label(cell);
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            }
            PreviewBlock::Slide {
                number,
                title,
                lines,
                notes,
            } => {
                egui::Frame::new()
                    .fill(t.surface)
                    .stroke(egui::Stroke::new(1.0, t.border))
                    .corner_radius(6.0)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        let heading = match title {
                            Some(title) if !title.is_empty() => {
                                trf!("Slide {number}: {title}", number = number, title = title)
                            }
                            _ => trf!("Slide {number}", number = number),
                        };
                        ui.label(RichText::new(heading).strong());
                        for line in lines {
                            ui.label(format!("• {line}"));
                        }
                        if let Some(notes) = notes
                            && !notes.is_empty()
                        {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(notes)
                                    .italics()
                                    .size(crate::fonts::size(ui.ctx(), 11.0))
                                    .color(muted),
                            );
                        }
                    });
            }
            PreviewBlock::Quote { text } => {
                let resp = ui.horizontal_wrapped(|ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(text).italics().color(muted));
                });
                let bar = egui::Rect::from_min_max(
                    resp.response.rect.min,
                    egui::pos2(resp.response.rect.min.x + 3.0, resp.response.rect.max.y),
                );
                ui.painter().rect_filled(bar, 1.5, t.accent);
            }
            PreviewBlock::Item {
                ordered,
                index,
                checked,
                spans,
                depth,
            } => {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(f32::from((*depth).min(8)) * 14.0);
                    let prefix = match checked {
                        Some(true) => "☑ ".to_string(),
                        Some(false) => "☐ ".to_string(),
                        None if *ordered => format!("{}. ", index.unwrap_or(1)),
                        None => "• ".to_string(),
                    };
                    ui.label(prefix);
                    let render = styled_to_render_spans(spans, text_color);
                    paint_inline_spans(ui, &render, 13.0, t);
                });
            }
            PreviewBlock::Rule => {
                ui.separator();
            }
            PreviewBlock::Choices { items } => {
                if let Some(graph) = &mut graph {
                    graph.choices(ui, items, t);
                }
            }
            PreviewBlock::Graph { headers, rows } => {
                if let Some(graph) = &mut graph {
                    graph.show(ui, headers, rows, t);
                }
            }
        }
        if let Some(find) = &mut find {
            let bottom = ui.cursor().top() - ui.spacing().item_spacing.y;
            let rect = egui::Rect::from_x_y_ranges(ui.min_rect().x_range(), top..=bottom.max(top));
            find.mark(ui, idx, rect, t.warning);
        }
        ui.add_space(4.0);
    }
}

/// The text of a plugin preview, line by line, with the block each line is in.
/// Starts the line where another page begins, in the text of a document shown as pages.
pub(crate) const PAGE_BREAK: char = '\u{c}';

fn plugin_lines(text: &str, blocks: &[PreviewBlock]) -> Vec<(usize, String)> {
    if !text.is_empty() {
        return text.lines().map(|l| (0, l.to_owned())).collect();
    }
    let joined = |spans: &[StyledSpan]| spans.iter().map(|s| s.text.as_str()).collect::<String>();
    let mut lines = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        let mut push = |line: String| lines.push((i, line));
        match block {
            PreviewBlock::Heading { text, .. } | PreviewBlock::Quote { text } => push(text.clone()),
            PreviewBlock::Paragraph { spans } | PreviewBlock::Item { spans, .. } => push(joined(spans)),
            PreviewBlock::Code { lines, .. } => lines.iter().for_each(|l| push(joined(l))),
            PreviewBlock::Table { headers, rows, .. } => {
                if !headers.is_empty() {
                    push(headers.join("\t"));
                }
                rows.iter().for_each(|r| push(r.join("\t")));
            }
            PreviewBlock::Slide { title, lines, .. } => {
                title.iter().chain(lines).for_each(|l| push(l.clone()));
            }
            PreviewBlock::Choices { items } => items.iter().for_each(|i| push(format!("{}\t{}", i.title, i.detail))),
            PreviewBlock::Rule => push("---".into()),
            PreviewBlock::Graph { rows, .. } => rows.iter().for_each(|r| {
                let names = r.badges.iter().map(|b| b.text.as_str());
                let cells = r.columns.iter().map(String::as_str);
                push(
                    names
                        .chain([r.text.as_str()])
                        .chain(cells)
                        .collect::<Vec<_>>()
                        .join("\t"),
                );
            }),
        }
    }
    lines
}

fn plugin_matches(lines: &[(usize, String)], needle: &str) -> Vec<usize> {
    let needle = needle.to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    (0..lines.len())
        .filter(|i| lines[*i].1.to_lowercase().contains(&needle))
        .collect()
}

/// Search matches to mark in a plugin preview.
pub(crate) struct PluginFind<'a> {
    lines: &'a [(usize, String)],
    found: &'a [usize],
    current: Option<usize>,
    scroll_to: &'a mut Option<usize>,
}

impl PluginFind<'_> {
    /// Marks the matches of block `index`, drawn in `rect`. Its lines share the height.
    fn mark(&mut self, ui: &egui::Ui, index: usize, rect: egui::Rect, color: Color32) {
        let first = self.lines.partition_point(|(b, _)| *b < index);
        let count = self.lines.partition_point(|(b, _)| *b <= index) - first;
        let height = rect.height() / count.max(1) as f32;
        let from = self.found.partition_point(|l| *l < first);
        for line in self.found[from..].iter().take_while(|l| **l < first + count) {
            let top = rect.top() + (line - first) as f32 * height;
            let strip = egui::Rect::from_min_size(egui::pos2(rect.left(), top), egui::vec2(rect.width(), height));
            let strength = if self.current == Some(*line) { 0.35 } else { 0.14 };
            ui.painter().rect_filled(strip, 2.0, color.gamma_multiply(strength));
            if *self.scroll_to == Some(*line) {
                let target = egui::Rect::from_min_size(strip.left_top(), egui::vec2(1.0, height));
                ui.scroll_to_rect(target, Some(egui::Align::Center));
                *self.scroll_to = None;
            }
        }
    }
}

/// The plugin that would show it better, with a button to the place where it is. Gives
/// the tab to open when it is pressed.
fn plugin_hint_card(ui: &mut egui::Ui, hint: Option<&(String, PluginTab)>, width: f32) -> Option<PluginTab> {
    let (hint, tab) = hint?;
    let t = theme::current(ui.ctx());
    let mut pressed = false;
    egui::Frame::new()
        .fill(t.surface)
        .stroke(egui::Stroke::new(1.0, t.border))
        .corner_radius(crisol::style::get(ui.ctx()).control())
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(80.0));
            let text = RichText::new(hint).size(crate::fonts::size(ui.ctx(), 12.0));
            ui.add(egui::Label::new(text).wrap());
            pressed = Button::new(tr("Settings › Plugins"))
                .size(Size::Sm)
                .variant(ButtonVariant::Outline)
                .show(ui)
                .clicked();
        });
    ui.add_space(6.0);
    pressed.then_some(*tab)
}

/// The icon of a file that only its program understands.
fn nothing_to_see(ui: &mut egui::Ui, icons: &mut crisol::Icons, props: &Properties, light: bool, width: f32) {
    let t = theme::current(ui.ctx());
    ui.allocate_ui(egui::vec2(width, 150.0), |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(20.0);
            let id = icons.material.file_icon(&props.path, light);
            if let Some(tex) = icons.material.texture_sized(ui.ctx(), &id, light, 64.0) {
                ui.image((tex.id(), egui::vec2(64.0, 64.0)));
            }
            ui.add_space(8.0);
            let text = RichText::new(tr("There is no preview for this kind of file.")).color(t.text_muted);
            ui.add(egui::Label::new(text).wrap());
        });
    });
}

fn extract_copyable_text(body: &Body) -> Option<String> {
    match body {
        Body::Core(Preview::Text { lines, .. }) => Some(
            lines
                .iter()
                .map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Body::Plugin { text, blocks, .. } => {
            if !text.is_empty() {
                return Some(text.replace(PAGE_BREAK, ""));
            }
            if blocks.is_empty() {
                return None;
            }
            let out: Vec<String> = plugin_lines(text, blocks).into_iter().map(|(_, l)| l).collect();
            Some(out.join("\n"))
        }
        _ => None,
    }
}

impl App {
    pub fn ui_preview_lightbox(&mut self, ctx: &egui::Context) -> Vec<Command> {
        let mut commands = Vec::new();
        if !self.preview.lightbox_open || self.ui_image_lightbox(ctx) {
            return commands;
        }
        let Some(loaded) = self.preview.loaded.clone() else {
            self.preview.lightbox_open = false;
            return commands;
        };
        let t = theme::current(ctx);
        let light = !self.is_dark();
        let mut open = true;
        let width = (ctx.content_rect().width() - 80.0).clamp(480.0, 1040.0);
        let height = (ctx.content_rect().height() - 140.0).clamp(320.0, 720.0);
        let title = loaded.props.name.clone();
        let is_folder_preview = matches!(&loaded.body, Ok(Body::Core(Preview::Folder { .. })));
        let mut action: Option<PreviewAction> = None;
        let graph_menu = self.preview_graph_menu(&loaded);
        Dialog::new("ferret-preview-lightbox", &title, &mut open)
            .width(width)
            .show(ctx, |ui| {
                ui.set_max_height(height);
                let scroll = if is_folder_preview {
                    egui::ScrollArea::vertical()
                } else {
                    egui::ScrollArea::both()
                };
                scroll
                    .max_height(height - 16.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match &loaded.body {
                        Err(e) => {
                            ui.label(RichText::new(e).color(t.text_muted));
                        }
                        Ok(Body::Plugin {
                            plugin,
                            actions,
                            name,
                            text,
                            blocks,
                            ..
                        }) => {
                            ui.label(
                                RichText::new(trf!("via {name}", name = name))
                                    .size(crate::fonts::size(ui.ctx(), 11.0))
                                    .color(t.text_muted),
                            );
                            ui.add_space(4.0);
                            let more = !blocks.is_empty();
                            let still = self.settings.reduced_motion;
                            let mut floor = !self.preview.no_floor;
                            let around = crate::solid::Around {
                                icons: &mut self.icons,
                                waker: &self.waker,
                                floor: &mut floor,
                                still,
                                dark: !light,
                            };
                            self.preview.shown.ui_frames(ui, more, still, around);
                            self.preview.no_floor = !floor;
                            if !blocks.is_empty() {
                                let mut graph = GraphUi {
                                    icons: &mut self.icons,
                                    state: &mut self.preview.graph,
                                    menu: &graph_menu,
                                    event: None,
                                };
                                let pressed = graph.buttons(ui, actions);
                                show_plugin_blocks(ui, blocks, &t, None, Some(&mut graph));
                                if let Some(event) = graph.event.take().or(pressed) {
                                    let path = loaded.props.path.clone();
                                    self.preview.graph.chosen = Some((plugin.clone(), path, event));
                                    ui.ctx().request_repaint();
                                }
                            } else if !self.preview.shown.has_frames() && !text.is_empty() {
                                ui.label(RichText::new(text).font(crate::fonts::monospace(ui.ctx(), 12.0)));
                            }
                        }
                        Ok(Body::Core(Preview::Folder { items, entries })) => {
                            action = show_folder_preview(ui, &mut self.icons, &self.sizes, light, *items, entries, &t);
                        }
                        Ok(Body::Core(body)) => {
                            show_body(ui, body, t.text_muted);
                        }
                    });
            });
        match action {
            Some(PreviewAction::OpenFile(target)) => {
                self.preview.lightbox_open = false;
                commands.push(Command::Open(target));
            }
            Some(PreviewAction::LaunchFolder { path, .. }) => {
                self.preview.lightbox_open = false;
                commands.push(Command::Go(crate::tab::Location::Dir(path)));
            }
            None => {}
        }
        if !open {
            self.preview.lightbox_open = false;
        }
        commands
    }
}

/// EXIF or stream details under the preview, with Copy all and a map link for GPS.
fn media_details(ui: &mut egui::Ui, icons: &mut crisol::Icons, info: &ferret_core::media::MediaInfo, width: f32) {
    let t = theme::current(ui.ctx());
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Details")).strong());
        ui.spacing_mut().item_spacing.x = 2.0;
        if IconButton::new("copy", tr("Copy all"))
            .size(IconButtonSize::Small)
            .show(ui, icons)
            .clicked()
        {
            ui.ctx().copy_text(info.to_text());
        }
        if let Some(url) = info.map_link()
            && IconButton::new("map", tr("Open map"))
                .size(IconButtonSize::Small)
                .show(ui, icons)
                .on_hover_text(&url)
                .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    });
    let mut section = "";
    egui::Grid::new("media-details")
        .num_columns(2)
        .spacing([10.0, 2.0])
        .show(ui, |ui| {
            for (s, k, v) in &info.rows {
                if s != section {
                    section = s;
                    ui.label(
                        RichText::new(s)
                            .color(t.accent)
                            .size(crate::fonts::size(ui.ctx(), 11.0)),
                    );
                    ui.end_row();
                }
                ui.label(
                    RichText::new(k)
                        .color(t.text_muted)
                        .size(crate::fonts::size(ui.ctx(), 11.0)),
                );
                let text = RichText::new(v).size(crate::fonts::size(ui.ctx(), 11.5));
                ui.scope(|ui| {
                    // Long values go on under themselves, not out of the panel.
                    ui.set_max_width((width - 130.0).max(80.0));
                    ui.add(egui::Label::new(text).wrap());
                });
                ui.end_row();
            }
        });
}

enum PreviewAction {
    OpenFile(PathBuf),
    LaunchFolder {
        path: PathBuf,
        label: String,
        rect: egui::Rect,
    },
}

fn show_folder_preview(
    ui: &mut egui::Ui,
    icons: &mut crisol::Icons,
    sizes: &crate::sizes::Sizes,
    light: bool,
    items: u64,
    entries: &[preview::FolderEntry],
    t: &crisol::Theme,
) -> Option<PreviewAction> {
    let mut action = None;
    let width = ui.available_width();
    let header_h = 18.0f32.max((crate::fonts::size(ui.ctx(), 11.0) * 1.6).round());
    let (hrect, _) = ui.allocate_exact_size(egui::vec2(width, header_h), egui::Sense::hover());
    let small_font = crate::fonts::proportional(ui.ctx(), 11.0);
    let name_hdr = crate::fonts::one_line(ui, tr("Name"), small_font.clone(), t.text_muted, width * 0.5);
    ui.painter().galley(
        egui::pos2(hrect.left() + 24.0, hrect.center().y - name_hdr.size().y * 0.5),
        name_hdr,
        t.text_muted,
    );
    let size_hdr = crate::fonts::one_line(ui, tr("Size"), small_font, t.text_muted, width * 0.4);
    ui.painter().galley(
        egui::pos2(
            hrect.right() - 4.0 - size_hdr.size().x,
            hrect.center().y - size_hdr.size().y * 0.5,
        ),
        size_hdr,
        t.text_muted,
    );
    ui.painter().hline(
        hrect.left()..=hrect.right(),
        hrect.bottom(),
        egui::Stroke::new(1.0, t.border),
    );
    ui.add_space(2.0);

    let row_h = 24.0f32.max((crate::fonts::size(ui.ctx(), 12.5) * 1.9).round());
    let name_font = crate::fonts::proportional(ui.ctx(), 12.5);
    let mono_font = crate::fonts::monospace(ui.ctx(), 11.5);
    let radius = crisol::style::get(ui.ctx()).control();

    for entry in entries {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, row_h), egui::Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, radius, t.hover);
            if entry.is_dir {
                let bar = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 1.0, rect.top() + 4.0),
                    egui::vec2(2.5, rect.height() - 8.0),
                );
                ui.painter().rect_filled(bar, 1.5, t.accent);
            }
        }
        let icon_id = if entry.is_dir {
            icons.material.folder_icon(&entry.name, false, false, light)
        } else {
            icons.material.file_icon(&entry.path, light)
        };
        if let Some(tex) = icons.material.texture_sized(ui.ctx(), &icon_id, light, 16.0) {
            let icon_rect =
                egui::Rect::from_center_size(egui::pos2(rect.left() + 12.0, rect.center().y), egui::vec2(16.0, 16.0));
            ui.painter().image(
                tex.id(),
                icon_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        let hint_w = if resp.hovered() && entry.is_dir { 16.0 } else { 0.0 };
        if hint_w > 0.0 {
            icons.paint(
                ui,
                "external-link",
                egui::pos2(rect.right() - 10.0, rect.center().y),
                12.0,
                t.accent,
            );
        }
        let size_str = if entry.is_dir {
            sizes
                .totals(&entry.path)
                .map(|tot| format::size(tot.bytes))
                .or_else(|| entry.items.map(format::items))
                .unwrap_or_default()
        } else {
            format::size(entry.size)
        };
        let size_g = crate::fonts::one_line(ui, &size_str, mono_font.clone(), t.text_muted, (width * 0.4).max(32.0));
        let size_w = size_g.size().x;
        ui.painter().galley(
            egui::pos2(
                rect.right() - 4.0 - hint_w - size_w,
                rect.center().y - size_g.size().y * 0.5,
            ),
            size_g,
            t.text_muted,
        );
        let name_max = (rect.width() - 34.0 - hint_w - size_w - 8.0).max(20.0);
        let name_g = crate::fonts::one_line(ui, &entry.name, name_font.clone(), t.text, name_max);
        ui.painter().galley(
            egui::pos2(rect.left() + 25.0, rect.center().y - name_g.size().y * 0.5),
            name_g,
            t.text,
        );
        let acc_name = trf!("{name} (preview)", name = entry.name);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &acc_name));
        let resp = if entry.is_dir {
            resp.on_hover_text(tr("Double-click to open in a new window"))
        } else {
            resp
        };
        if resp.double_clicked() {
            action = Some(if entry.is_dir {
                PreviewAction::LaunchFolder {
                    path: entry.path.clone(),
                    label: entry.name.clone(),
                    rect,
                }
            } else {
                PreviewAction::OpenFile(entry.path.clone())
            });
        }
    }

    if items > entries.len() as u64 {
        ui.add_space(4.0);
        ui.label(
            RichText::new(trf!("… and {u64} more", u64 = items - entries.len() as u64))
                .color(t.text_muted)
                .size(crate::fonts::size(ui.ctx(), 11.5)),
        );
    }
    action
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
