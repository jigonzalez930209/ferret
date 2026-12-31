//! Video and audio support through optional tools, and image metadata.
//!
//! Frames come from `ffmpegthumbnailer` or `ffmpeg`, stream details from `ffprobe`;
//! when none is installed, videos keep their file icon. HEIC / AVIF images go
//! through `ffmpeg` too when the built-in decoders cannot read them. EXIF is read
//! directly.
use crate::i18n::tr;
use crate::trf;
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

use crate::preview::Image;

pub const VIDEO_EXT: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "mov", "avi", "wmv", "flv", "mpg", "mpeg", "3gp", "ts", "mts", "ogv",
];
pub const AUDIO_EXT: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "wav", "m4a", "aac", "wma", "aiff", "ape",
];
/// Images the built-in decoders cannot read; ffmpeg can when built with them.
pub const FFMPEG_IMAGE_EXT: &[&str] = &["heic", "heif", "avif", "jxl"];

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn is_video(path: &Path) -> bool {
    VIDEO_EXT.contains(&ext_of(path).as_str())
}

/// TypeScript has the extensions of a kind of video, whose files start with a `G`.
pub fn is_typescript(path: &Path) -> bool {
    use std::io::Read;
    let mut first = [0u8];
    matches!(ext_of(path).as_str(), "ts" | "mts")
        && File::open(path).is_ok_and(|mut f| f.read_exact(&mut first).is_err() || !matches!(first[0], b'G' | 0))
}

pub fn is_audio(path: &Path) -> bool {
    AUDIO_EXT.contains(&ext_of(path).as_str())
}

pub fn is_ffmpeg_image(path: &Path) -> bool {
    FFMPEG_IMAGE_EXT.contains(&ext_of(path).as_str())
}

fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Whether a command-line tool is installed (checked once per run).
pub fn has_tool(name: &'static str) -> bool {
    static FOUND: OnceLock<Mutex<HashMap<&'static str, bool>>> = OnceLock::new();
    let map = FOUND.get_or_init(Default::default);
    if let Ok(m) = map.lock()
        && let Some(&known) = m.get(name)
    {
        return known;
    }
    let mut cmd = Command::new(name);
    cmd.arg(if name == "ffmpegthumbnailer" { "-h" } else { "-version" })
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let found = no_window(&mut cmd).status().is_ok();
    if let Ok(mut m) = map.lock() {
        m.insert(name, found);
    }
    found
}

fn decode_png(bytes: &[u8]) -> Result<Image, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let rgba = img.into_rgba8();
    Ok(Image {
        width: rgba.width(),
        height: rgba.height(),
        source_width: rgba.width(),
        source_height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

/// Whether a frame says nothing of its video: almost black, or all of one color.
fn is_dull(image: &Image) -> bool {
    let light = |p: &[u8]| (f64::from(p[0]) * 0.3) + (f64::from(p[1]) * 0.59) + (f64::from(p[2]) * 0.11);
    let (mut sum, mut squares, mut n) = (0.0, 0.0, 0.0f64);
    for p in image.rgba.chunks_exact(4) {
        let l = light(p);
        sum += l;
        squares += l * l;
        n += 1.0;
    }
    let mean = sum / n.max(1.0);
    let spread = (squares / n.max(1.0) - mean * mean).max(0.0).sqrt();
    mean < 14.0 || spread < 5.0
}

/// One frame of a video (or a HEIC / AVIF image) as an image no larger than `max`.
pub fn ffmpeg_frame(path: &Path, max: u32) -> Result<Image, String> {
    frame_of(path, max, None)
}

/// [`ffmpeg_frame`] of a file whose length may be known. Films start in black and with
/// titles: of a video, the first frame with something to see.
fn frame_of(path: &Path, max: u32, length: Option<f64>) -> Result<Image, String> {
    let mut dull = None;
    if is_video(path) && has_tool("ffmpegthumbnailer") {
        let mut cmd = Command::new("ffmpegthumbnailer");
        cmd.arg("-i")
            .arg(path)
            .args(["-o", "-", "-c", "png", "-t", "10%", "-s", &max.to_string()])
            .stderr(Stdio::null());
        let out = no_window(&mut cmd).output().map_err(|e| e.to_string())?;
        if out.status.success()
            && let Ok(image) = decode_png(&out.stdout)
        {
            if !is_dull(&image) {
                return Ok(image);
            }
            dull = Some(image);
        }
    }
    if !has_tool("ffmpeg") {
        if let Some(image) = dull {
            return Ok(image);
        }
        return Err(tr("install ffmpeg to see video thumbnails").into());
    }
    let scale = format!("scale=w='min({max},iw)':h='min({max},ih)':force_original_aspect_ratio=decrease");
    let places = if is_video(path) {
        match length.or_else(|| duration(path)).filter(|d| *d > 0.0) {
            Some(d) => vec![d * 0.1, d * 0.3, d * 0.5, d * 0.75, 0.0],
            None => vec![1.0, 30.0, 0.0],
        }
    } else {
        vec![0.0]
    };
    for seek in places {
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-v", "error", "-nostdin", "-ss", &format!("{seek:.3}"), "-i"])
            .arg(path)
            .args([
                "-frames:v",
                "1",
                "-vf",
                &scale,
                "-f",
                "image2pipe",
                "-vcodec",
                "png",
                "-",
            ])
            .stderr(Stdio::null());
        let out = no_window(&mut cmd).output().map_err(|e| e.to_string())?;
        if out.status.success()
            && let Ok(image) = decode_png(&out.stdout)
        {
            if !is_video(path) || !is_dull(&image) {
                return Ok(image);
            }
            dull.get_or_insert(image);
        }
    }
    dull.ok_or_else(|| tr("no frame could be decoded").into())
}

/// Whether a thumbnail can be made: images, videos, and HEIC / AVIF through ffmpeg.
pub fn has_thumbnail(path: &Path) -> bool {
    crate::preview::is_image(path) || is_video(path) || is_ffmpeg_image(path)
}

/// A thumbnail of any supported file, with the length of a video.
pub fn thumbnail_any(path: &Path, max: u32) -> Result<(Image, Option<f64>), String> {
    if is_video(path) {
        let length = duration(path);
        return Ok((frame_of(path, max, length)?, length));
    }
    match crate::preview::thumbnail(path, max) {
        Ok(img) => Ok((img, None)),
        Err(_) if is_ffmpeg_image(path) => ffmpeg_frame(path, max).map(|i| (i, None)),
        Err(e) => Err(e.to_string()),
    }
}

/// Details of an audio or video file, or of an image's EXIF.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaInfo {
    pub duration: Option<f64>,
    /// `(section, key, value)` rows in display order.
    pub rows: Vec<(String, String, String)>,
    /// Latitude, longitude from GPS tags.
    pub gps: Option<(f64, f64)>,
}

impl MediaInfo {
    /// Everything as text, for "Copy all".
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let mut section = "";
        for (s, k, v) in &self.rows {
            if s != section {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&format!("[{s}]\n"));
                section = s;
            }
            out.push_str(&format!("{k}: {v}\n"));
        }
        out
    }

    pub fn map_link(&self) -> Option<String> {
        self.gps.map(|(lat, lon)| {
            format!("https://www.openstreetmap.org/?mlat={lat:.6}&mlon={lon:.6}#map=16/{lat:.6}/{lon:.6}")
        })
    }
}

/// `3:05`, `1:02:03`.
pub fn format_duration(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Duration in seconds via ffprobe.
pub fn duration(path: &Path) -> Option<f64> {
    if !has_tool("ffprobe") {
        return None;
    }
    let mut cmd = Command::new("ffprobe");
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "format=duration",
        "-of",
        "default=nw=1:nk=1",
    ])
    .arg(path)
    .stderr(Stdio::null());
    let out = no_window(&mut cmd).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// How long a sound or a video is, and how large a picture or a video.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measures {
    pub seconds: Option<f64>,
    pub size: Option<(u32, u32)>,
}

/// Those of a file, by its extension. Sound and video need ffprobe.
pub fn measures(path: &Path) -> Measures {
    let kind = crate::query::media_kind(path);
    let none = Measures::default();
    if kind == Some("image") {
        let reader = image::ImageReader::open(path).and_then(image::ImageReader::with_guessed_format);
        let size = reader.ok().and_then(|r| r.into_dimensions().ok());
        return Measures { seconds: None, size };
    }
    if kind.is_none() || !has_tool("ffprobe") {
        return none;
    }
    let mut cmd = Command::new("ffprobe");
    cmd.args(["-v", "error", "-of", "json", "-show_entries"])
        .arg("format=duration:stream=codec_type,width,height")
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    let Ok(out) = no_window(&mut cmd).output() else {
        return none;
    };
    let mut found = parse_measures(&out.stdout);
    if kind == Some("audio") {
        // That is its cover.
        found.size = None;
    }
    found
}

fn parse_measures(json: &[u8]) -> Measures {
    let v: serde_json::Value = serde_json::from_slice(json).unwrap_or_default();
    let seconds = v.pointer("/format/duration").and_then(|d| d.as_str()?.parse().ok());
    let video = |s: &&serde_json::Value| s["codec_type"] == "video";
    let stream = v["streams"].as_array().and_then(|all| all.iter().find(video));
    let side = |key: &str| stream.and_then(|s| u32::try_from(s[key].as_u64()?).ok());
    Measures {
        seconds,
        size: side("width").zip(side("height")),
    }
}

/// Streams, container and tags of an audio / video file via ffprobe.
pub fn probe(path: &Path) -> Result<MediaInfo, String> {
    if !has_tool("ffprobe") {
        return Err(tr("install ffmpeg (ffprobe) to see media details").into());
    }
    let mut cmd = Command::new("ffprobe");
    cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .stderr(Stdio::null());
    let out = no_window(&mut cmd).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(tr("ffprobe could not read this file").into());
    }
    parse_probe(&out.stdout)
}

/// The name of a tag as it is shown; those nobody knows stay as the file has them.
fn tag_name(key: &str) -> String {
    let known = match key.to_lowercase().as_str() {
        "title" => tr("Title"),
        "artist" => tr("Artist"),
        "album" => tr("Album"),
        "album_artist" => tr("Album artist"),
        "track" => tr("Track"),
        "disc" => tr("Disc"),
        "genre" => tr("Genre"),
        "composer" => tr("Composer"),
        "comment" => tr("Comment"),
        "copyright" => tr("Copyright"),
        "date" => tr("Date"),
        // The year, as old MP3 tags call it.
        "tyer" => tr("Year"),
        _ => {
            let mut name = key.replace('_', " ");
            if let Some(first) = name.get(..1) {
                name = first.to_uppercase() + name.get(1..).unwrap_or("");
            }
            return name;
        }
    };
    known.into()
}

pub fn parse_probe(json: &[u8]) -> Result<MediaInfo, String> {
    use serde_json::Value;
    let v: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let mut info = MediaInfo::default();
    let s = |v: &Value| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    if let Some(format) = v.get("format") {
        info.duration = format.get("duration").and_then(|d| s(d).parse().ok());
        let mut push = |k: &str, val: String| info.rows.push((tr("File").into(), k.into(), val));
        if let Some(name) = format.get("format_long_name") {
            push(tr("Container"), s(name));
        }
        if let Some(d) = info.duration {
            push(tr("Duration"), format_duration(d));
        }
        if let Some(rate) = format.get("bit_rate").and_then(|b| s(b).parse::<u64>().ok()) {
            push(tr("Bit rate"), trf!("{x} kb/s", x = rate / 1000));
        }
        if let Some(tags) = format.get("tags").and_then(Value::as_object) {
            let mut keys: Vec<_> = tags.keys().collect();
            keys.sort_by_key(|k| {
                ["title", "artist", "album", "album_artist", "date", "track", "genre"]
                    .iter()
                    .position(|p| p.eq_ignore_ascii_case(k))
                    .unwrap_or(99)
            });
            // About how the file was made, not about what is in it.
            let of_the_file = ["major_brand", "minor_version", "compatible_brands", "encoder"];
            for k in keys
                .into_iter()
                .filter(|k| !of_the_file.contains(&k.to_lowercase().as_str()))
            {
                if let Some(val) = tags.get(k) {
                    info.rows.push((tr("Tags").into(), tag_name(k), s(val)));
                }
            }
        }
    }
    for (i, stream) in v
        .get("streams")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let kind = stream.get("codec_type").map(&s).unwrap_or_default();
        let section = trf!("Stream {x} ({kind})", x = i + 1, kind = kind);
        let mut push = |k: &str, val: String| info.rows.push((section.clone(), k.into(), val));
        if let Some(c) = stream.get("codec_long_name").or_else(|| stream.get("codec_name")) {
            push(tr("Codec"), s(c));
        }
        if let (Some(w), Some(h)) = (stream.get("width"), stream.get("height")) {
            push(tr("Size"), format!("{} × {}", s(w), s(h)));
        }
        if let Some(rate) = stream.get("avg_frame_rate").map(&s)
            && let Some((n, d)) = rate.split_once('/')
            && let (Ok(n), Ok(d)) = (n.parse::<f64>(), d.parse::<f64>())
            && d > 0.0
            && n > 0.0
        {
            push(
                tr("Frame rate"),
                trf!("{d} fps", d = format!("{:.3}", n / d)).replace(".000", ""),
            );
        }
        if let Some(r) = stream.get("sample_rate") {
            push(tr("Sample rate"), trf!("{s} Hz", s = s(r)));
        }
        if let Some(c) = stream.get("channel_layout").or_else(|| stream.get("channels")) {
            push(tr("Channels"), s(c));
        }
        if let Some(lang) = stream.get("tags").and_then(|t| t.get("language")) {
            let lang = s(lang);
            // "Undetermined".
            if lang != "und" {
                push(tr("Language"), lang);
            }
        }
    }
    Ok(info)
}

/// EXIF fields of a photo, camera first, with GPS as decimal degrees.
pub fn exif(path: &Path) -> Result<MediaInfo, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let data = exif::Reader::new()
        .read_from_container(&mut BufReader::new(file))
        .map_err(|_| tr("no EXIF data").to_string())?;
    let mut info = MediaInfo::default();
    // How the photo is turned and its size are left out: it is shown upright, and with its size.
    let order = [
        (exif::Tag::Make, tr("Brand")),
        (exif::Tag::Model, tr("Model")),
        (exif::Tag::LensModel, tr("Lens")),
        (exif::Tag::DateTimeOriginal, tr("Taken on")),
        (exif::Tag::ExposureTime, tr("Exposure")),
        (exif::Tag::FNumber, tr("Aperture")),
        (exif::Tag::PhotographicSensitivity, tr("Sensitivity (ISO)")),
        (exif::Tag::FocalLength, tr("Focal length")),
        (exif::Tag::Flash, tr("Flash")),
        (exif::Tag::Software, tr("Program")),
        (exif::Tag::Artist, tr("Author")),
        (exif::Tag::Copyright, tr("Copyright")),
    ];
    for (tag, name) in order {
        let Some(f) = data.get_field(tag, exif::In::PRIMARY) else {
            continue;
        };
        let value = match (tag, f.value.get_uint(0)) {
            // Its first bit says whether it was used.
            (exif::Tag::Flash, Some(bits)) => if bits & 1 == 1 { tr("Yes") } else { tr("No") }.to_owned(),
            _ => f.display_value().with_unit(&data).to_string(),
        };
        let value = value.trim_matches(|c: char| c == '"' || c.is_whitespace());
        if !value.is_empty() {
            info.rows.push((tr("Camera").into(), name.into(), value.to_owned()));
        }
    }
    let coord = |tag: exif::Tag, reference: exif::Tag| -> Option<f64> {
        let f = data.get_field(tag, exif::In::PRIMARY)?;
        let exif::Value::Rational(parts) = &f.value else {
            return None;
        };
        let [d, m, s] = parts.as_slice() else { return None };
        let mut deg = d.to_f64() + m.to_f64() / 60.0 + s.to_f64() / 3600.0;
        let r = data
            .get_field(reference, exif::In::PRIMARY)?
            .display_value()
            .to_string();
        if r.contains('S') || r.contains('W') {
            deg = -deg;
        }
        Some(deg)
    };
    if let (Some(lat), Some(lon)) = (
        coord(exif::Tag::GPSLatitude, exif::Tag::GPSLatitudeRef),
        coord(exif::Tag::GPSLongitude, exif::Tag::GPSLongitudeRef),
    ) {
        info.gps = Some((lat, lon));
        info.rows
            .push((tr("Location").into(), "GPS".into(), format!("{lat:.6}, {lon:.6}")));
    }
    if info.rows.is_empty() {
        return Err(tr("no EXIF data").into());
    }
    Ok(info)
}

/// Metadata for any media file: EXIF for photos, ffprobe for audio / video.
pub fn info(path: &Path) -> Result<MediaInfo, String> {
    if is_video(path) || is_audio(path) {
        probe(path)
    } else {
        exif(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_says_it_in_plain_words() -> Result<(), String> {
        // How it is turned, how sensitive it was, and a flash that did not fire.
        let mut tags = Vec::new();
        for (tag, value) in [(0x0112u16, 6u16), (0x8827, 200), (0x9209, 16)] {
            tags.extend(tag.to_be_bytes());
            tags.extend([0, 3, 0, 0, 0, 1]);
            tags.extend(value.to_be_bytes());
            tags.extend([0, 0]);
        }
        let mut exif = b"MM\0\x2a\0\0\0\x08".to_vec();
        // The first one is of the picture; the others are of how it was taken.
        exif.extend(b"\0\x02");
        exif.extend(&tags[..12]);
        exif.extend(b"\x87\x69\0\x04\0\0\0\x01\0\0\0\x26\0\0\0\0");
        exif.extend(b"\0\x02");
        exif.extend(&tags[12..]);
        exif.extend([0; 4]);
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let file = dir.path().join("photo.tif");
        std::fs::write(&file, exif).map_err(|e| e.to_string())?;
        let rows = super::exif(&file)?.rows;
        let said: Vec<_> = rows.iter().map(|r| (r.1.as_str(), r.2.as_str())).collect();
        assert_eq!(said, [("Sensitivity (ISO)", "200"), ("Flash", "No")]);
        Ok(())
    }

    #[test]
    fn durations_and_probe_json() {
        assert_eq!(format_duration(65.4), "1:05");
        assert_eq!(format_duration(3723.0), "1:02:03");
        let json = br#"{"streams":[{"codec_type":"video","codec_name":"h264","width":1920,"height":1080,"avg_frame_rate":"30/1"},
            {"codec_type":"audio","codec_name":"aac","sample_rate":"48000","channel_layout":"stereo","tags":{"language":"eng"}}],
            "format":{"format_long_name":"QuickTime / MOV","duration":"125.5","bit_rate":"4000000","tags":{"genre":"Doc","title":"Trip"}}}"#;
        let info = parse_probe(json).unwrap_or_default();
        assert_eq!(info.duration, Some(125.5));
        let text = info.to_text();
        assert!(text.contains("Duration: 2:06"), "{text}");
        assert!(text.contains("Size: 1920 × 1080"), "{text}");
        assert!(text.contains("Frame rate: 30 fps"), "{text}");
        assert!(text.contains("Channels: stereo"), "{text}");
        // Title sorts before genre.
        assert!(
            text.find("Title").unwrap_or(0) < text.find("Genre").unwrap_or(0),
            "{text}"
        );
    }

    #[test]
    fn a_video_that_starts_in_black_shows_something() {
        if !has_tool("ffmpeg") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("film.mp4");
        let made = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "color=black:s=160x120:d=4:r=10"])
            .args(["-f", "lavfi", "-i", "testsrc=s=160x120:d=6:r=10"])
            .args(["-filter_complex", "[0][1]concat=n=2:v=1", "-pix_fmt", "yuv420p"])
            .arg(&file)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        assert!(!is_dull(&ffmpeg_frame(&file, 160).unwrap()));
    }

    #[test]
    fn map_link() {
        let info = MediaInfo {
            gps: Some((40.4168, -3.7038)),
            ..Default::default()
        };
        assert!(
            info.map_link()
                .unwrap_or_default()
                .contains("mlat=40.416800&mlon=-3.703800")
        );
    }
}
