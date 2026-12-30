//! Grid thumbnails: decoded by two background threads, uploaded as textures on the UI
//! thread, kept in a bounded memory cache and saved to disk between runs.
//!
//! Images, videos (a frame through ffmpeg, with their length) and HEIC / AVIF get
//! thumbnails.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use crisol::egui::{self, ColorImage, TextureHandle, TextureOptions};
use crossbeam_channel::{Receiver, Sender};
use ferret_core::entry::Entry;
use ferret_core::media;
use ferret_core::preview::Image;
use ferret_core::thumbcache::ThumbCache;
use ferret_core::worker::Waker;
use ferret_plugins::Plugin;

/// Thumbnail side in pixels: normal grid and gallery.
pub const SIZE: u32 = 128;
pub const GALLERY_SIZE: u32 = 320;
const CAPACITY: usize = 600;

enum Slot {
    Pending,
    Ready(TextureHandle),
    Failed,
}

type Decoded = (PathBuf, u32, Option<(Image, Option<f64>)>);

pub struct Thumbs {
    cache: HashMap<PathBuf, Slot>,
    /// Video lengths in seconds, for the badge on their tiles.
    durations: HashMap<PathBuf, f64>,
    requests: Sender<(PathBuf, u32)>,
    results: Receiver<Decoded>,
    disk: Arc<ThumbCache>,
    /// The plugins that draw the formats that Ferret does not know.
    drawers: Arc<RwLock<Vec<Plugin>>>,
    /// Pixel size of the thumbnails in `cache`.
    size: u32,
}

impl Thumbs {
    pub fn new(waker: Waker, disk: ThumbCache) -> Self {
        let disk = Arc::new(disk);
        let (requests, req_rx) = crossbeam_channel::unbounded::<(PathBuf, u32)>();
        let (res_tx, results) = crossbeam_channel::unbounded();
        let drawers: Arc<RwLock<Vec<Plugin>>> = Arc::default();
        for n in 0..2 {
            let drawers = drawers.clone();
            let rx = req_rx.clone();
            let tx = res_tx.clone();
            let waker = waker.clone();
            let disk = disk.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("ferret-thumb-{n}"))
                .spawn(move || {
                    for (path, size) in rx.iter() {
                        let image = match disk.get(&path, size) {
                            Some(hit) => Some((hit.image, hit.duration)),
                            None => draw(&path, size, &drawers).inspect(|(img, dur)| {
                                disk.put(&path, size, img, *dur);
                            }),
                        };
                        if tx.send((path, size, image)).is_err() {
                            break;
                        }
                        waker();
                    }
                });
            if let Err(e) = spawned {
                log::warn!("thumbnail worker not started: {e}");
            }
        }
        Self {
            cache: HashMap::new(),
            durations: HashMap::new(),
            requests,
            results,
            disk,
            drawers,
            size: SIZE,
        }
    }

    /// Changes the plugins that draw. What they could not draw is tried again.
    pub fn set_drawers(&mut self, plugins: Vec<Plugin>) {
        let mut drawers = self.drawers.write().unwrap_or_else(PoisonError::into_inner);
        if *drawers != plugins {
            *drawers = plugins;
            self.cache.retain(|_, s| matches!(s, Slot::Ready(_)));
        }
    }

    /// Whether a file has a small picture, by its name.
    pub fn has(&self, entry: &Entry) -> bool {
        media::has_thumbnail(&entry.path)
            // Something in the cloud would be brought here.
            || (!entry.is_dir() && entry.cloud.is_none() && {
                let drawers = self.drawers.read().unwrap_or_else(PoisonError::into_inner);
                drawers.iter().any(|p| p.manifest.draws(&entry.name))
            })
    }

    /// Switches between grid and gallery thumbnails (drops those of the other size).
    pub fn set_size(&mut self, size: u32) {
        if size != self.size {
            self.size = size;
            self.cache.clear();
        }
    }

    /// The texture if ready; queues a decode the first time a path is asked for.
    pub fn get(&mut self, path: &Path) -> Option<TextureHandle> {
        match self.cache.get(path) {
            Some(Slot::Ready(t)) => Some(t.clone()),
            Some(_) => None,
            None => {
                if self.cache.len() >= CAPACITY {
                    self.cache.retain(|_, s| matches!(s, Slot::Pending));
                }
                self.cache.insert(path.to_path_buf(), Slot::Pending);
                let _ = self.requests.send((path.to_path_buf(), self.size));
                None
            }
        }
    }

    pub fn duration(&self, path: &Path) -> Option<f64> {
        self.durations.get(path).copied()
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        for (path, size, image) in self.results.try_iter() {
            if size != self.size {
                continue;
            }
            let slot = match image {
                Some((img, duration)) => {
                    if let Some(d) = duration {
                        self.durations.insert(path.clone(), d);
                    }
                    let color =
                        ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
                    Slot::Ready(ctx.load_texture(format!("thumb:{}", path.display()), color, TextureOptions::LINEAR))
                }
                None => Slot::Failed,
            };
            self.cache.insert(path, slot);
        }
    }

    /// Forget a path (it changed on disk).
    pub fn invalidate(&mut self, path: &Path) {
        self.cache.remove(path);
        self.durations.remove(path);
    }

    pub fn set_disk_limit(&self, mb: u32) {
        self.disk.set_cap(mb);
    }

    /// Bytes of saved thumbnails on disk.
    pub fn disk_size(&self) -> u64 {
        self.disk.size()
    }

    /// Deletes every saved thumbnail.
    pub fn clear_disk(&mut self) -> std::io::Result<()> {
        self.cache.clear();
        self.disk.clear()
    }
}

/// The picture of a file, by Ferret or by a plugin.
fn draw(path: &Path, size: u32, drawers: &RwLock<Vec<Plugin>>) -> Option<(Image, Option<f64>)> {
    if media::has_thumbnail(path)
        && let Ok(drawn) = media::thumbnail_any(path, size)
    {
        return Some(drawn);
    }
    let name = path.file_name()?.to_str()?;
    let plugin = {
        let drawers = drawers.read().unwrap_or_else(PoisonError::into_inner);
        drawers.iter().find(|p| p.manifest.draws(name))?.clone()
    };
    let frame = match plugin.thumbnail(path, size, Duration::from_secs(20)) {
        Ok(frame) => crate::preview::decode_frame(frame, false)?,
        Err(e) => {
            log::debug!("the picture of {}: {e}", path.display());
            return None;
        }
    };
    let (width, height) = (frame.width, frame.height);
    let whole = image::RgbaImage::from_raw(width, height, frame.rgba)?;
    let small = if width.max(height) > size {
        image::DynamicImage::ImageRgba8(whole).thumbnail(size, size).to_rgba8()
    } else {
        whole
    };
    let img = Image {
        width: small.width(),
        height: small.height(),
        rgba: small.into_raw(),
        source_width: width,
        source_height: height,
    };
    Some((img, None))
}
