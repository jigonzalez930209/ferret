//! Playing audio and video through `ffplay` and `ffmpeg`, when they are installed.
//!
//! `ffplay` plays the sound without a window and `ffmpeg` sends the pictures, both from
//! the same second. Pausing stops both; going on starts them again where they were.
use crate::i18n::tr;
use crate::trf;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, TryRecvError, bounded};

use crate::media::{self, has_tool};
use crate::preview::Image;
use crate::worker::Waker;

const MAX_SIDE: u32 = 960;
const FPS: u32 = 30;

/// Whether this file can be played here, and what is missing if not.
pub fn can_play(path: &Path) -> Result<(), &'static str> {
    if !(media::is_audio(path) || media::is_video(path)) || media::is_typescript(path) {
        return Err(tr("not a sound or a video"));
    }
    if !has_tool("ffplay") || !has_tool("ffmpeg") {
        return Err(tr("Install FFmpeg to play sound and video here"));
    }
    Ok(())
}

/// Picture size for a video of `w` × `h`: fits [`MAX_SIDE`], even numbers.
fn fit(w: u32, h: u32) -> (u32, u32) {
    let scale = (f64::from(MAX_SIDE) / f64::from(w.max(h).max(1))).min(1.0);
    let even = |v: u32| (((f64::from(v) * scale) as u32) & !1).max(2);
    (even(w), even(h))
}

/// Size of the first picture stream.
fn video_size(path: &Path) -> Option<(u32, u32)> {
    let mut cmd = Command::new("ffprobe");
    cmd.args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=width,height:stream_side_data=rotation"])
        .args(["-of", "default=noprint_wrappers=1", "-i"])
        .arg(path);
    crate::platform::hide_console(&mut cmd);
    parse_size(&String::from_utf8_lossy(&cmd.output().ok()?.stdout))
}

fn parse_size(text: &str) -> Option<(u32, u32)> {
    let value = |key: &str| text.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='));
    let (w, h) = (value("width")?.parse().ok()?, value("height")?.parse().ok()?);
    // Phones record upright video lying down, with a note to turn it.
    let turned = value("rotation").and_then(|r| r.parse::<i32>().ok()).unwrap_or(0) % 180 != 0;
    Some(if turned { (h, w) } else { (w, h) })
}

struct Running {
    since: Instant,
    sound: Option<Child>,
    pictures: Option<(Child, Receiver<Image>)>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let children = self.sound.iter_mut().chain(self.pictures.iter_mut().map(|(c, _)| c));
        for child in children {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// One file being played. Dropping it stops the sound.
pub struct Player {
    pub path: PathBuf,
    pub duration: Option<f64>,
    /// 0 to 100.
    volume: u8,
    /// The stream of sound chosen; the usual one without it.
    sound: Option<u32>,
    size: Option<(u32, u32)>,
    /// Second where the current run started.
    from: f64,
    running: Option<Running>,
    waker: Waker,
}

impl Player {
    /// Reads what it needs from the file; call it from a worker for slow drives.
    pub fn open(path: &Path, volume: u8, waker: Waker) -> Result<Self, String> {
        can_play(path)?;
        let size = media::is_video(path).then(|| video_size(path)).flatten();
        Ok(Self {
            path: path.to_path_buf(),
            duration: media::duration(path),
            volume,
            sound: None,
            size: size.map(|(w, h)| fit(w, h)),
            from: 0.0,
            running: None,
            waker,
        })
    }

    pub fn is_playing(&self) -> bool {
        self.running.is_some()
    }

    pub fn volume(&self) -> u8 {
        self.volume
    }

    /// Second being played.
    pub fn position(&self) -> f64 {
        let played = self.running.as_ref().map_or(0.0, |r| r.since.elapsed().as_secs_f64());
        let at = self.from + played;
        self.duration.map_or(at, |d| at.min(d))
    }

    pub fn play(&mut self) -> Result<(), String> {
        if self.running.is_some() {
            return Ok(());
        }
        if self.duration.is_some_and(|d| self.from >= d - 0.1) {
            self.from = 0.0;
        }
        let at = format!("{:.3}", self.from);
        let mut cmd = Command::new("ffplay");
        cmd.args(["-v", "quiet", "-nodisp", "-autoexit", "-vn", "-ss", &at])
            .args(["-volume", &self.volume.min(100).to_string()]);
        if let Some(index) = self.sound {
            cmd.args(["-ast", &index.to_string()]);
        }
        cmd.arg("-i")
            .arg(&self.path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        crate::platform::hide_console(&mut cmd);
        let sound = cmd.spawn().map_err(|e| trf!("Cannot play: {e}", e = e))?;
        // From here on, `Running` stops what was started if something fails.
        let mut running = Running {
            since: Instant::now(),
            sound: Some(sound),
            pictures: None,
        };
        if let Some((w, h)) = self.size {
            running.pictures = Some(self.pictures(&at, w, h)?);
        }
        self.running = Some(running);
        Ok(())
    }

    fn pictures(&self, at: &str, w: u32, h: u32) -> Result<(Child, Receiver<Image>), String> {
        let mut cmd = Command::new("ffmpeg");
        // Without `-re`: ffmpeg fills all its threads at that pace before the first picture,
        // which left it far behind the sound. The pace is kept below.
        cmd.args(["-v", "quiet", "-nostdin", "-ss", at, "-i"])
            .arg(&self.path)
            .args(["-an", "-sn", "-vf", &format!("scale={w}:{h},fps={FPS}")])
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        crate::platform::hide_console(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| trf!("Cannot play: {e}", e = e))?;
        let mut out = child.stdout.take().ok_or(tr("Cannot play"))?;
        let (tx, rx) = bounded(2);
        let waker = self.waker.clone();
        let start = Instant::now();
        std::thread::spawn(move || {
            let mut frame = vec![0u8; w as usize * h as usize * 4];
            for n in 0u32.. {
                if out.read_exact(&mut frame).is_err() {
                    break;
                }
                // Each picture at its time; those that come too late are left out.
                let due = Duration::from_secs_f64(f64::from(n) / f64::from(FPS));
                let now = start.elapsed();
                if now < due {
                    std::thread::sleep(due - now);
                } else if n % 10 != 0 && now - due > Duration::from_millis(100) {
                    continue;
                }
                let image = Image {
                    width: w,
                    height: h,
                    rgba: frame.clone(),
                    source_width: w,
                    source_height: h,
                };
                if tx.send(image).is_err() {
                    break;
                }
                waker();
            }
        });
        Ok((child, rx))
    }

    pub fn pause(&mut self) {
        self.from = self.position();
        self.running = None;
    }

    /// Goes to a second, playing or paused as it was.
    pub fn seek(&mut self, to: f64) -> Result<(), String> {
        let playing = self.running.take().is_some();
        self.from = to.clamp(0.0, self.duration.unwrap_or(f64::MAX));
        if playing { self.play() } else { Ok(()) }
    }

    /// The stream of sound that was chosen.
    pub fn sound(&self) -> Option<u32> {
        self.sound
    }

    pub fn set_sound(&mut self, index: u32) -> Result<(), String> {
        let at = self.position();
        self.sound = Some(index);
        self.seek(at)
    }

    pub fn set_volume(&mut self, volume: u8) -> Result<(), String> {
        let at = self.position();
        self.volume = volume.min(100);
        self.seek(at)
    }

    /// The newest picture since the last call. Notices the end of the file.
    pub fn poll(&mut self) -> Option<Image> {
        let running = self.running.as_mut()?;
        let mut image = None;
        let mut over = false;
        if let Some((_, rx)) = &running.pictures {
            loop {
                match rx.try_recv() {
                    Ok(newer) => image = Some(newer),
                    Err(e) => {
                        over = e == TryRecvError::Disconnected;
                        break;
                    }
                }
            }
        }
        let ended = |c: &mut Child| matches!(c.try_wait(), Ok(Some(_)));
        let quiet = running.sound.as_mut().is_none_or(ended);
        // A video may have no sound: then the pictures say when it is over.
        let done = if running.pictures.is_some() { over } else { quiet };
        if done && image.is_none() {
            self.running = None;
            self.from = self.duration.unwrap_or(0.0);
        }
        image
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(fit(1920, 1080), (960, 540));
        assert_eq!(fit(321, 241), (320, 240));
        assert_eq!(
            parse_size("width=1920\nheight=1080\nrotation=-90\n"),
            Some((1080, 1920))
        );
        assert_eq!(parse_size("width=640\nheight=480\n"), Some((640, 480)));
        assert_eq!(parse_size(""), None);
        assert!(can_play(Path::new("a.txt")).is_err());
    }

    /// A video whose light grows with the time says which moment each picture is of.
    #[test]
    fn the_picture_goes_with_the_clock() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.mp4");
        if can_play(&file).is_err() {
            return;
        }
        let made = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "color=black:s=160x120:d=6:r=10"])
            .args(["-vf", "geq=lum='30+T*30':cb=128:cr=128", "-pix_fmt", "yuv420p"])
            .arg(&file)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        let mut p = Player::open(&file, 0, crate::worker::noop_waker()).unwrap();
        p.play().unwrap();
        let mut behind = f64::MAX;
        while p.is_playing() && p.position() < 4.0 {
            if let Some(i) = p.poll() {
                // Limited range: 16 to 235 are black to white.
                let light = f64::from(i.rgba[0]) * 219.0 / 255.0 + 16.0;
                behind = p.position() - (light - 30.0) / 30.0;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(behind.abs() < 0.4, "{behind} s behind");
    }

    #[test]
    fn plays_pauses_and_seeks_a_silent_video() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.mp4");
        if can_play(&file).is_err() {
            return;
        }
        let made = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=s=320x240:d=3",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&file)
            .status()
            .unwrap();
        if !made.success() {
            return;
        }
        let mut p = Player::open(&file, 0, crate::worker::noop_waker()).unwrap();
        let frame = |p: &mut Player| {
            for _ in 0..500 {
                if let Some(i) = p.poll() {
                    return Some((i.width, i.height));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            None
        };
        p.play().unwrap();
        assert_eq!(frame(&mut p), Some((320, 240)));
        p.pause();
        let at = p.position();
        assert!(!p.is_playing() && at > 0.0);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(p.position(), at, "paused");
        p.seek(2.5).unwrap();
        p.play().unwrap();
        assert!(frame(&mut p).is_some());
        for _ in 0..500 {
            p.poll();
            if !p.is_playing() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!p.is_playing(), "it ends by itself");
        p.play().unwrap();
        assert!(p.position() < 1.0, "playing again starts over");
    }
}
