//! Quick image edits: rotate, flip and strip metadata in place; resize and convert
//! into new files next to the original.
use crate::i18n::tr;
use crate::preview::Image;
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
    let reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(1 << 30);
    // The file written says nothing of how to turn it, so its pixels have to be right.
    let img = crate::preview::upright(reader, limits).map_err(|e| e.to_string())?;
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

/// The channels of a pixel may change this much and nobody sees it.
const UNSEEN: u8 = 20;

/// The first picture in gray with what the second one changes in red, and how much of it
/// that is, from 0 to 1. The second one is taken to the size of the first.
pub fn differences(one: &Image, other: &Image) -> Option<(Image, f64)> {
    let read = |i: &Image| image::RgbaImage::from_raw(i.width, i.height, i.rgba.clone());
    let a = read(one)?;
    let mut b = read(other)?;
    if b.dimensions() != a.dimensions() {
        b = image::imageops::resize(&b, a.width(), a.height(), image::imageops::FilterType::Triangle);
    }
    let mut changed = 0u64;
    let mut out = a;
    for (p, q) in out.pixels_mut().zip(b.pixels()) {
        // What cannot be seen has no color.
        let seen = |c: &image::Rgba<u8>| {
            let [r, g, b, a] = c.0;
            [r, g, b, 255].map(|v| (u16::from(v) * u16::from(a) / 255) as u8)
        };
        let (x, y) = (seen(p), seen(q));
        let most = x.iter().zip(&y).map(|(m, n)| m.abs_diff(*n)).max().unwrap_or(0);
        let gray = (u32::from(x[0]) * 3 + u32::from(x[1]) * 6 + u32::from(x[2])) / 10;
        let gray = (gray / 2 + 90) as u8;
        p.0 = if most > UNSEEN {
            changed += 1;
            [230, gray / 4, gray / 4, 255]
        } else {
            [gray, gray, gray, 255]
        };
    }
    let all = u64::from(out.width()) * u64::from(out.height());
    let (width, height) = out.dimensions();
    let picture = Image {
        width,
        height,
        rgba: out.into_raw(),
        ..one.clone()
    };
    (all > 0).then(|| (picture, changed as f64 / all as f64))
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

    /// A photo of 40 × 20, red at the left, that a phone took on its side.
    fn phone_photo(path: &Path) -> Result<(), String> {
        let mut img = image::RgbImage::from_pixel(40, 20, image::Rgb([0, 0, 255]));
        for (x, _, px) in img.enumerate_pixels_mut() {
            if x < 20 {
                *px = image::Rgb([255, 0, 0]);
            }
        }
        let mut plain = std::io::Cursor::new(Vec::new());
        img.write_to(&mut plain, ImageFormat::Jpeg).map_err(|e| e.to_string())?;
        let plain = plain.into_inner();
        // The tag 0x0112 with a 6: a quarter of a turn to the right.
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01".to_vec();
        exif.extend(b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0");
        let mut out = plain[..2].to_vec();
        out.extend([0xff, 0xe1]);
        out.extend((exif.len() as u16 + 2).to_be_bytes());
        out.extend(exif);
        out.extend(&plain[2..]);
        std::fs::write(path, out).map_err(|e| e.to_string())
    }

    #[test]
    fn a_photo_taken_on_its_side_is_upright() -> Result<(), String> {
        let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let p = tmp.path().join("photo.jpg");
        phone_photo(&p)?;
        let seen = crate::preview::thumbnail(&p, 100).map_err(|e| e.to_string())?;
        assert_eq!((seen.width, seen.height), (20, 40));
        assert_eq!((seen.source_width, seen.source_height), (20, 40));
        assert!(seen.rgba[0] > 200, "the red goes above");
        // What is made from it has no tag, so its pixels have to be upright.
        let png = apply(&p, &ImageOp::Convert { ext: "png".into() })?;
        let made = image::open(&png).map_err(|e| e.to_string())?.into_rgba8();
        assert_eq!(made.dimensions(), (20, 40));
        assert!(made.get_pixel(10, 2).0[0] > 200);
        apply(&p, &ImageOp::RotateRight)?;
        let turned = crate::preview::thumbnail(&p, 100).map_err(|e| e.to_string())?;
        assert_eq!((turned.width, turned.height), (40, 20));
        assert!(turned.rgba[0] < 60, "the blue goes to the left");
        Ok(())
    }
}
