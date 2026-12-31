//! The sound and subtitle tracks of a video, and the lines of a subtitle, read with `ffprobe` and
//! `ffmpeg`.
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::i18n::tr;
use crate::trf;

/// The most `.srt` files of a folder that are offered.
const MOST_FILES: usize = 40;

#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// Index of the stream in the file.
    pub index: u32,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Stream(u32),
    File(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Subtitle {
    pub source: Source,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct Tracks {
    pub sounds: Vec<Sound>,
    pub subtitles: Vec<Subtitle>,
    /// The one of a file named as the video, which is shown without asking.
    pub own: Option<usize>,
}

/// One line, from a second to another.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub from: f64,
    pub to: f64,
    pub text: String,
}

/// What the file has inside and the subtitle files beside it. It reads: call it from a worker.
pub fn tracks(video: &Path) -> Tracks {
    let mut cmd = Command::new("ffprobe");
    cmd.args(["-v", "error", "-of", "compact=p=0"])
        .args([
            "-show_entries",
            "stream=index,codec_type,codec_name:stream_tags=language,title",
        ])
        .arg("-i")
        .arg(video);
    crate::platform::hide_console(&mut cmd);
    let text = cmd.output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let mut found = streams(&text.unwrap_or_default());
    let beside = files_beside(video);
    let stem = video.file_stem().map(|s| s.to_string_lossy().to_lowercase());
    for file in beside {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ours = stem.as_deref().is_some_and(|s| name.to_lowercase().starts_with(s));
        if ours && found.own.is_none() {
            found.own = Some(found.subtitles.len());
        }
        found.subtitles.push(Subtitle {
            source: Source::File(file),
            label: name,
        });
    }
    found
}

fn streams(text: &str) -> Tracks {
    let mut found = Tracks::default();
    for line in text.lines() {
        let value = |key: &str| {
            line.split('|')
                .find_map(|part| part.strip_prefix(key)?.strip_prefix('='))
                .map(str::trim)
        };
        let Some(index) = value("index").and_then(|i| i.parse().ok()) else {
            continue;
        };
        let kind = value("codec_type").unwrap_or_default();
        let number = match kind {
            "audio" => found.sounds.len(),
            "subtitle" => found.subtitles.len(),
            _ => continue,
        } + 1;
        let said = [value("tag:title"), value("tag:language")];
        let said: Vec<&str> = said
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty() && *s != "und")
            .collect();
        let label = if said.is_empty() {
            trf!("Track {n}", n = number)
        } else {
            said.join(" · ")
        };
        if kind == "audio" {
            found.sounds.push(Sound { index, label });
        // Those of discs are pictures: there is no text to show.
        } else if !matches!(
            value("codec_name"),
            Some("hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle" | "xsub")
        ) {
            found.subtitles.push(Subtitle {
                source: Source::Stream(index),
                label,
            });
        }
    }
    found
}

/// The subtitle files of the folder of the video, those with its name first.
fn files_beside(video: &Path) -> Vec<PathBuf> {
    let Some(folder) = video.parent() else {
        return Vec::new();
    };
    let is = |p: &Path| {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase());
        matches!(ext.as_deref(), Some("srt" | "vtt" | "ass" | "ssa"))
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is(p))
        .collect();
    let stem = video
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    files.sort_by_key(|p| {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        (!name.starts_with(&stem), name)
    });
    files.truncate(MOST_FILES);
    files
}

/// The lines of a subtitle. It reads and may convert: call it from a worker.
pub fn cues(video: &Path, source: &Source) -> Result<Vec<Cue>, String> {
    let failed = || tr("These subtitles cannot be read").to_owned();
    let srt = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("srt"));
    let text = match source {
        Source::File(file) if srt(file) => decode(std::fs::read(file).map_err(|e| trf!("Cannot play: {e}", e = e))?),
        other => {
            let mut cmd = Command::new("ffmpeg");
            cmd.args(["-v", "error", "-nostdin", "-i"]);
            match other {
                Source::File(file) => cmd.arg(file),
                Source::Stream(index) => cmd.arg(video).args(["-map", &format!("0:{index}")]),
            };
            cmd.args(["-f", "srt", "-"]);
            crate::platform::hide_console(&mut cmd);
            let out = cmd.output().map_err(|_| failed())?;
            decode(out.stdout)
        }
    };
    let cues = parse(&text);
    if cues.is_empty() { Err(failed()) } else { Ok(cues) }
}

/// UTF-8, UTF-16 with its mark, or else the western encoding of old subtitle files.
fn decode(bytes: Vec<u8>) -> String {
    if let [a @ (0xfe | 0xff), b @ (0xfe | 0xff), rest @ ..] = bytes.as_slice()
        && a != b
    {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| match (*a, c) {
                (0xff, &[x, y]) => u16::from_le_bytes([x, y]),
                (_, &[x, y]) => u16::from_be_bytes([x, y]),
                _ => 0,
            })
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().into_iter().map(char::from).collect())
}

fn seconds(text: &str) -> Option<f64> {
    let mut parts = text
        .trim()
        .replace(',', ".")
        .rsplit(':')
        .map(str::parse::<f64>)
        .collect::<Vec<_>>();
    parts.truncate(3);
    let mut total = 0.0;
    for (i, part) in parts.into_iter().enumerate() {
        total += part.ok()? * [1.0, 60.0, 3600.0].get(i)?;
    }
    Some(total)
}

/// The text without the marks of style: `<i>`, `{\an8}`.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut inside = None;
    for c in line.chars() {
        match (inside, c) {
            (None, '<') => inside = Some('>'),
            (None, '{') => inside = Some('}'),
            (None, c) => out.push(c),
            (Some(end), c) if c == end => inside = None,
            _ => {}
        }
    }
    out.trim().to_owned()
}

/// The lines of an `.srt` text, in the order of their time.
pub fn parse(text: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    while let Some(line) = lines.next() {
        let Some((from, to)) = line.split_once("-->") else {
            continue;
        };
        // What follows the end says where to put it.
        let to = to.split_whitespace().next().unwrap_or_default();
        let (Some(from), Some(to)) = (seconds(from), seconds(to)) else {
            continue;
        };
        let said: Vec<String> = lines
            .by_ref()
            .take_while(|l| !l.trim().is_empty())
            .map(plain)
            .filter(|l| !l.is_empty())
            .collect();
        if !said.is_empty() {
            cues.push(Cue {
                from,
                to,
                text: said.join("\n"),
            });
        }
    }
    cues.sort_by(|a, b| a.from.total_cmp(&b.from));
    cues
}

/// What is said at that second.
pub fn at(cues: &[Cue], second: f64) -> Option<&str> {
    let started = cues.partition_point(|c| c.from <= second);
    let lately = cues.get(started.saturating_sub(4)..started)?;
    lately.iter().rev().find(|c| second < c.to).map(|c| c.text.as_str())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn an_srt_is_read_with_its_times_and_without_its_marks() {
        let text = "\u{feff}1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Hola</i>\r\n{\\an8}adiós\r\n\r\n2\r\n01:00:00.000 --> 01:00:02.000 X1:0\r\nLuego\r\n";
        let cues = parse(text);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].text, "Hola\nadiós");
        assert_eq!((cues[0].from, cues[1].from), (1.5, 3600.0));
        assert_eq!(at(&cues, 2.0), Some("Hola\nadiós"));
        assert_eq!(at(&cues, 3.0), None);
        assert_eq!(at(&cues, 0.0), None);
        assert_eq!(decode(b"Adi\xf3s".to_vec()), "Adiós");
        assert_eq!(decode(vec![0xff, 0xfe, b'a', 0]), "a");
    }

    #[test]
    fn the_tracks_are_told_apart() {
        let found = streams(
            "index=0|codec_name=h264|codec_type=video\n\
             index=1|codec_name=aac|codec_type=audio|tag:language=spa\n\
             index=2|codec_name=ac3|codec_type=audio|tag:language=und\n\
             index=3|codec_name=subrip|codec_type=subtitle|tag:language=eng|tag:title=Forced\n\
             index=4|codec_name=hdmv_pgs_subtitle|codec_type=subtitle\n",
        );
        let sounds: Vec<(u32, &str)> = found.sounds.iter().map(|s| (s.index, s.label.as_str())).collect();
        assert_eq!(sounds, [(1, "spa"), (2, "Track 2")]);
        assert_eq!(found.subtitles.len(), 1);
        assert_eq!(found.subtitles[0].label, "Forced · eng");
    }

    #[test]
    fn the_file_named_as_the_video_comes_first() {
        let tmp = tempfile::tempdir().unwrap();
        for name in ["Show 1x02.srt", "Show 1x01.es.srt", "notes.txt", "Show 1x01.mkv"] {
            std::fs::write(tmp.path().join(name), "").unwrap();
        }
        let found = files_beside(&tmp.path().join("Show 1x01.mkv"));
        let names: Vec<_> = found.iter().map(|p| p.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(names, ["Show 1x01.es.srt", "Show 1x02.srt"]);
    }

    #[test]
    fn those_inside_the_file_are_read() {
        let tmp = tempfile::tempdir().unwrap();
        let (srt, film) = (tmp.path().join("a.txt.srt"), tmp.path().join("film.mkv"));
        std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nDentro\n").unwrap();
        let made = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "color=s=64x48:d=3", "-i"])
            .arg(&srt)
            .args(["-c:s", "srt", "-metadata:s:s:0", "language=spa"])
            .arg(&film)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        let found = tracks(&film);
        let inside = found
            .subtitles
            .iter()
            .find(|s| matches!(s.source, Source::Stream(_)))
            .unwrap();
        assert_eq!(inside.label, "spa");
        let lines = cues(&film, &inside.source).unwrap();
        assert_eq!(at(&lines, 1.5), Some("Dentro"));
    }
}
