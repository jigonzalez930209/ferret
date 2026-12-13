//! Grid thumbnails: decoded by two background threads, uploaded as textures on the UI
//! thread, kept in a bounded cache.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crisol::egui::{self, ColorImage, TextureHandle, TextureOptions};
use crossbeam_channel::{Receiver, Sender};
use ferret_core::preview::{self, Image};
use ferret_core::worker::Waker;

const SIZE: u32 = 128;
const CAPACITY: usize = 600;

enum Slot {
    Pending,
    Ready(TextureHandle),
    Failed,
}

pub struct Thumbs {
    cache: HashMap<PathBuf, Slot>,
    requests: Sender<PathBuf>,
    results: Receiver<(PathBuf, Option<Image>)>,
}

impl Thumbs {
    pub fn new(waker: Waker) -> Self {
        let (requests, req_rx) = crossbeam_channel::unbounded::<PathBuf>();
        let (res_tx, results) = crossbeam_channel::unbounded();
        for n in 0..2 {
            let rx = req_rx.clone();
            let tx = res_tx.clone();
            let waker = waker.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("ferret-thumb-{n}"))
                .spawn(move || {
                    for path in rx.iter() {
                        let image = preview::thumbnail(&path, SIZE).ok();
                        if tx.send((path, image)).is_err() {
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
            requests,
            results,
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
                let _ = self.requests.send(path.to_path_buf());
                None
            }
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        for (path, image) in self.results.try_iter() {
            let slot = match image {
                Some(img) => {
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
    }
}
