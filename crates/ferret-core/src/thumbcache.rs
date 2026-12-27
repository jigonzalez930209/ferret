//! Thumbnails kept on disk between runs, keyed by path + modification time + size,
//! evicted least-recently-used first when the cache passes its size limit.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::preview::Image;

pub struct ThumbCache {
    dir: PathBuf,
    /// Size limit in bytes; 0 turns the cache off.
    cap: AtomicU64,
    writes: AtomicU32,
}

/// What a cached thumbnail carries besides its pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Cached {
    pub image: Image,
    /// Video length in seconds.
    pub duration: Option<f64>,
}

impl ThumbCache {
    pub fn new(dir: PathBuf, cap_mb: u32) -> Self {
        Self {
            dir,
            cap: AtomicU64::new(u64::from(cap_mb) << 20),
            writes: AtomicU32::new(0),
        }
    }

    /// Changes the size limit (0 turns saving off).
    pub fn set_cap(&self, cap_mb: u32) {
        self.cap.store(u64::from(cap_mb) << 20, Ordering::Relaxed);
        self.evict();
    }

    fn cap(&self) -> u64 {
        self.cap.load(Ordering::Relaxed)
    }

    /// The default place: `<cache dir>/ferret/thumbnails`.
    pub fn default_dir() -> Option<PathBuf> {
        Some(dirs::cache_dir()?.join(crate::settings::APP).join("thumbnails"))
    }

    fn key(path: &Path, max: u32) -> Option<String> {
        let meta = fs::metadata(path).ok()?;
        let mtime = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
        let mut h = blake3::Hasher::new();
        h.update(path.as_os_str().as_encoded_bytes());
        h.update(&mtime.to_le_bytes());
        h.update(&meta.len().to_le_bytes());
        h.update(&max.to_le_bytes());
        // Those of videos made before Ferret skipped the black starts are not used.
        if crate::media::is_video(path) {
            h.update(b"2");
        }
        // Nor those of photos made before Ferret put them upright.
        let photo = |e: &std::ffi::OsStr| {
            ["jpg", "jpeg", "tif", "tiff", "webp", "png"]
                .iter()
                .any(|known| e.eq_ignore_ascii_case(known))
        };
        if path.extension().is_some_and(photo) {
            h.update(b"upright");
        }
        Some(h.finalize().to_hex()[..32].to_owned())
    }

    /// The thumbnail of `path` made at `max` pixels, if cached and the file is unchanged.
    pub fn get(&self, path: &Path, max: u32) -> Option<Cached> {
        if self.cap() == 0 {
            return None;
        }
        let file = self.dir.join(format!("{}.png", Self::key(path, max)?));
        let img = image::open(&file).ok()?.into_rgba8();
        // Touch it: eviction removes the least recently used first.
        if let Ok(f) = fs::File::options().append(true).open(&file) {
            let _ = f.set_modified(SystemTime::now());
        }
        let duration = fs::read_to_string(file.with_extension("dur"))
            .ok()
            .and_then(|s| s.trim().parse().ok());
        Some(Cached {
            image: Image {
                width: img.width(),
                height: img.height(),
                source_width: img.width(),
                source_height: img.height(),
                rgba: img.into_raw(),
            },
            duration,
        })
    }

    pub fn put(&self, path: &Path, max: u32, image: &Image, duration: Option<f64>) {
        if self.cap() == 0 {
            return;
        }
        let Some(key) = Self::key(path, max) else { return };
        if fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let file = self.dir.join(format!("{key}.png"));
        let tmp = self.dir.join(format!("{key}.tmp"));
        let saved = image::save_buffer_with_format(
            &tmp,
            &image.rgba,
            image.width,
            image.height,
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Png,
        );
        if saved.is_err() || fs::rename(&tmp, &file).is_err() {
            let _ = fs::remove_file(&tmp);
            return;
        }
        if let Some(d) = duration {
            let _ = fs::write(file.with_extension("dur"), d.to_string());
        }
        if self.writes.fetch_add(1, Ordering::Relaxed).is_multiple_of(64) {
            self.evict();
        }
    }

    /// Bytes used on disk.
    pub fn size(&self) -> u64 {
        fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.metadata().ok())
            .map(|m| m.len())
            .sum()
    }

    /// Removes least-recently-used thumbnails until the cache fits in 90 % of its limit.
    pub fn evict(&self) {
        let mut files: Vec<(SystemTime, u64, PathBuf)> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "png"))
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((m.modified().ok()?, m.len(), e.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        if total <= self.cap() {
            return;
        }
        files.sort();
        let target = self.cap() / 10 * 9;
        for (_, len, path) in files {
            if total <= target {
                break;
            }
            let _ = fs::remove_file(&path);
            let _ = fs::remove_file(path.with_extension("dur"));
            total = total.saturating_sub(len);
        }
    }

    pub fn clear(&self) -> std::io::Result<()> {
        match fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(px: u8) -> Image {
        Image {
            width: 64,
            height: 64,
            source_width: 64,
            source_height: 64,
            rgba: (0..64 * 64 * 4).map(|i| (i as u8).wrapping_mul(px)).collect(),
        }
    }

    #[test]
    fn hit_miss_on_change_and_lru_eviction() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let cache = ThumbCache::new(tmp.path().join("c"), 1);
        let a = tmp.path().join("a.jpg");
        fs::write(&a, "one")?;
        assert!(cache.get(&a, 64).is_none());
        cache.put(&a, 64, &img(3), Some(12.5));
        let hit = cache.get(&a, 64).ok_or(std::io::ErrorKind::NotFound)?;
        assert_eq!(hit.image, img(3));
        assert_eq!(hit.duration, Some(12.5));
        // A changed file misses.
        fs::write(&a, "changed!")?;
        assert!(cache.get(&a, 64).is_none());
        // Past the limit the oldest go first.
        for i in 0..80 {
            let p = tmp.path().join(format!("f{i}.png"));
            fs::write(&p, format!("{i}"))?;
            cache.put(&p, 64, &img(i as u8 | 1), None);
        }
        cache.evict();
        assert!(cache.size() <= 1 << 20, "{}", cache.size());
        cache.clear()?;
        assert_eq!(cache.size(), 0);
        // Off when the limit is 0.
        let off = ThumbCache::new(tmp.path().join("off"), 0);
        off.put(&a, 64, &img(5), None);
        assert!(off.get(&a, 64).is_none());
        Ok(())
    }
}
