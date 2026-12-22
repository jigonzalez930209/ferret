//! Quick image edits: rotate, flip and strip metadata in place; resize and convert
//! into new files next to the original.
use crate::i18n::tr;
use crate::trf;
use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageFormat};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageOp {
    RotateLeft,
    RotateRight,
    Rotate180,
    FlipHorizontal,
    FlipVertical,
    /// Re-encodes the pixels only, dropping EXIF (location, camera) and other metadata.
    StripMetadata,
    /// Fits inside `max` × `max` pixels; written as `name-<max>px.ext`.
    Resize {
        max: u32,
    },
    /// Writes `name.<ext>` in another format.
    Convert {
        ext: String,
    },
}

impl ImageOp {
    pub fn label(&self) -> String {
        match self {
            Self::RotateLeft => tr("Rotate left").into(),
            Self::RotateRight => tr("Rotate right").into(),
            Self::Rotate180 => tr("Rotate 180°").into(),
            Self::FlipHorizontal => tr("Flip horizontally").into(),
            Self::FlipVertical => tr("Flip vertically").into(),
            Self::StripMetadata => tr("Strip metadata").into(),
            Self::Resize { max } => trf!("Resize to {max} px", max = max),
            Self::Convert { ext } => trf!("Convert to {to_uppercase}", to_uppercase = ext.to_uppercase()),
        }
    }

    /// Whether the original file is replaced (the others write a new file).
    pub fn in_place(&self) -> bool {
        !matches!(self, Self::Resize { .. } | Self::Convert { .. })
    }
}

/// Formats that can be written.
pub const WRITABLE: &[&str] = &["png", "jpg", "webp", "bmp", "tiff", "gif"];

pub fn editable(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" | "gif"
    )
}

fn format_for(ext: &str) -> Option<ImageFormat> {
    ImageFormat::from_extension(ext)
}

fn unique(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}).{ext}")))
        .find(|p| !p.exists())
        .unwrap_or(path)
}

fn save(img: &DynamicImage, path: &Path) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let format = format_for(&ext).ok_or_else(|| trf!("cannot write .{ext} files", ext = ext))?;
    // Write next to the target, then replace it, so a failure never leaves half a file.
    let tmp = path.with_extension(format!("{ext}.ferret-tmp"));
    let result = (|| -> Result<(), String> {
        let file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut w = std::io::BufWriter::new(file);
        match format {
            ImageFormat::Jpeg => {
                let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, 92);
                img.to_rgb8().write_with_encoder(enc).map_err(|e| e.to_string())?;
            }
            // Formats without alpha or with limited color get a matching buffer.
            ImageFormat::Bmp | ImageFormat::Gif => {
                img.to_rgba8().write_to(&mut w, format).map_err(|e| e.to_string())?;
            }
            _ => img.write_to(&mut w, format).map_err(|e| e.to_string())?,
        }
        drop(w);
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Applies `op` to `path`; returns the file written.
pub fn apply(path: &Path, op: &ImageOp) -> Result<PathBuf, String> {
    let mut reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(1 << 30);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| e.to_string())?;
    let (out, target) = match op {
        ImageOp::RotateLeft => (img.rotate270(), path.to_path_buf()),
        ImageOp::RotateRight => (img.rotate90(), path.to_path_buf()),
        ImageOp::Rotate180 => (img.rotate180(), path.to_path_buf()),
        ImageOp::FlipHorizontal => (img.fliph(), path.to_path_buf()),
        ImageOp::FlipVertical => (img.flipv(), path.to_path_buf()),
        ImageOp::StripMetadata => (img, path.to_path_buf()),
        ImageOp::Resize { max } => {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_default();
            let resized = if img.width() > *max || img.height() > *max {
                img.resize(*max, *max, image::imageops::FilterType::Lanczos3)
            } else {
                img
            };
            (resized, unique(path.with_file_name(format!("{stem}-{max}px.{ext}"))))
        }
        ImageOp::Convert { ext } => (img, unique(path.with_extension(ext))),
    };
    save(&out, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotate_resize_convert() -> Result<(), String> {
        let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let p = tmp.path().join("pic.png");
        let mut img = image::RgbaImage::new(40, 20);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        img.save(&p).map_err(|e| e.to_string())?;
        apply(&p, &ImageOp::RotateRight)?;
        let r = image::open(&p).map_err(|e| e.to_string())?.into_rgba8();
        assert_eq!((r.width(), r.height()), (20, 40));
        assert_eq!(r.get_pixel(19, 0).0, [255, 0, 0, 255], "top-left moved to top-right");
        let small = apply(&p, &ImageOp::Resize { max: 10 })?;
        assert!(small.ends_with("pic-10px.png"));
        let s = image::open(&small).map_err(|e| e.to_string())?;
        assert_eq!((s.width(), s.height()), (5, 10));
        let jpg = apply(&p, &ImageOp::Convert { ext: "jpg".into() })?;
        assert!(jpg.ends_with("pic.jpg") && image::open(&jpg).is_ok());
        // A second convert does not overwrite.
        let jpg2 = apply(&p, &ImageOp::Convert { ext: "jpg".into() })?;
        assert!(jpg2.ends_with("pic (2).jpg"));
        assert!(apply(&tmp.path().join("missing.png"), &ImageOp::FlipVertical).is_err());
        Ok(())
    }
}
