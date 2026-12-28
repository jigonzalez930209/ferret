//! Listeners (`[[listeners]]`, API 4): programs that wait for something in the background,
//! as another device that wants to send a file. They run only while the user wants, and what
//! they are about to do is asked first.
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use serde::{Deserialize, Serialize};

use crate::manifest::{Permission, PluginError};
use crate::protocol::sanitize_text;
use crate::runner::{Child, Plugin};
use crate::sandbox;

/// Longest message of a listener.
const MAX_LINE: usize = 64 * 1024;
/// Messages in a second. A program that says more is made to wait.
const MOST_IN_A_SECOND: u32 = 20;
/// What it has to finish by itself when it is stopped.
const GRACE: Duration = Duration::from_secs(2);

/// Something a plugin can do in the background, when the user turns it on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listener {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub titles: BTreeMap<String, String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub descriptions: BTreeMap<String, String>,
    /// Lucide icon name.
    #[serde(default)]
    pub icon: Option<String>,
    /// It saves files in the Downloads folder, if it may write.
    #[serde(default)]
    pub saves: bool,
}

impl Listener {
    pub fn title_in(&self, language: &str) -> &str {
        self.titles.get(language).unwrap_or(&self.title)
    }

    pub fn description_in(&self, language: &str) -> &str {
        self.descriptions.get(language).unwrap_or(&self.description)
    }
}

/// Something that happened, to be told or to be asked about.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Event {
    /// Sent back with the answer.
    pub id: String,
    pub title: String,
    pub text: String,
    /// It waits for the user to accept or to refuse.
    pub ask: bool,
    /// How long it waits. After that, it is refused.
    pub expires_secs: Option<u64>,
    /// How far it is, from 0 to 1 (capability `listener-cards`). It is told again with the same
    /// `id`, until one without it. If the user cancels, it is answered that it is not accepted.
    pub progress: Option<f32>,
    /// What it has saved in the Downloads folder: a file or a folder (capability
    /// `listener-cards`).
    pub saved: Option<PathBuf>,
}

/// The ports where a listener waits for others (capability `listener-cards`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Ports {
    pub tcp: Vec<u16>,
    pub udp: Vec<u16>,
    /// Whether nothing gets to them, when the listener could find it out.
    pub blocked: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Happened {
    /// What it is doing now.
    Status(String),
    Event(Event),
    /// Where it waits for others.
    Ports(Ports),
    /// What it asked about does not matter any more.
    Withdrawn(String),
    /// It is over, and why if something went wrong. The last one.
    Ended(Option<String>),
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A listener that is running. It ends when this is dropped.
pub struct Listening {
    /// What to write to it. Its input ends when there is none.
    to: Option<Sender<String>>,
    child: Arc<Mutex<Option<Child>>>,
    stopped: Arc<AtomicBool>,
}

impl Listening {
    /// What the user said about an event.
    pub fn answer(&self, event: &str, accepted: bool) {
        self.say(
            "listener/answer",
            serde_json::json!({"id": event, "accepted": accepted}),
        );
    }

    fn say(&self, method: &str, params: serde_json::Value) {
        if let Some(to) = &self.to {
            let _ = to.send(serde_json::json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string());
        }
    }

    /// Asks it to finish, and ends it if it does not. It does not wait.
    pub fn stop(self) {
        std::thread::spawn(move || self.finish(GRACE));
    }

    /// The same, waiting for it this long at most.
    pub fn finish(mut self, wait: Duration) {
        self.stopped.store(true, Ordering::SeqCst);
        self.say("listener/stop", serde_json::json!({}));
        self.to = None;
        let begun = Instant::now();
        while begun.elapsed() < wait {
            let over = match lock(&self.child).as_mut() {
                Some(child) => !matches!(child.try_wait(), Ok(None)),
                None => true,
            };
            if over {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // Dropped here, which ends it.
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.to = None;
        if let Some(child) = lock(&self.child).as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Plugin {
    /// Starts a listener. `on` hears what happens, in another thread, until
    /// [`Happened::Ended`]. `downloads` is where it saves files, if it does.
    pub fn listen(
        &self,
        listener: &str,
        downloads: Option<&Path>,
        on: impl FnMut(Happened) + Send + 'static,
    ) -> Result<Listening, PluginError> {
        let def = self.manifest.listeners.iter().find(|l| l.id == listener);
        let def = def.ok_or(PluginError::NoResponse)?;
        let may_write = self.policy.granted.contains(&Permission::Write);
        let folder = downloads.filter(|_| def.saves && may_write).map(Path::to_path_buf);
        let folders: Vec<_> = folder.iter().cloned().collect();
        let launch = self.launch(&folders, &folders)?;
        let params = self.with_ferret(serde_json::json!({"listener": listener, "folder": folder}));
        let start = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "listener/start", "params": params});
        let (to, said) = crossbeam_channel::unbounded::<String>();
        let child = Arc::new(Mutex::new(None));
        let stopped = Arc::new(AtomicBool::new(false));
        let listening = Listening {
            to: Some(to),
            child: child.clone(),
            stopped: stopped.clone(),
        };
        // The thread that starts it stays until it ends: bubblewrap ends with that thread.
        std::thread::Builder::new()
            .name("ferret-listener".into())
            .spawn(move || {
                let mut on = on;
                let mut attempt = 0;
                let why = loop {
                    let mut heard = false;
                    let end = run(&launch, &said, &start.to_string(), &child, &stopped, &mut |h| {
                        heard = true;
                        on(h);
                    });
                    match end {
                        Err(e) if !heard && sandbox::lost_a_mount(&e) && attempt < sandbox::RETRIES => {
                            attempt += 1;
                            std::thread::sleep(sandbox::RETRY_AFTER);
                        }
                        other => break other.err(),
                    }
                };
                // Ended by the user: whatever it says about it does not matter.
                on(Happened::Ended(why.filter(|_| !stopped.load(Ordering::SeqCst))));
            })
            .map_err(PluginError::Spawn)?;
        Ok(listening)
    }
}

/// One run of the program, to its end.
fn run(
    launch: &crate::runner::Launch,
    said: &crossbeam_channel::Receiver<String>,
    start: &str,
    place: &Mutex<Option<Child>>,
    stopped: &AtomicBool,
    on: &mut dyn FnMut(Happened),
) -> Result<(), String> {
    let mut child = launch.start().map_err(|e| PluginError::Spawn(e).to_string())?;
    let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (Some(mut stdin), Some(out), Some(mut err)) = pipes else {
        return Err(PluginError::NoResponse.to_string());
    };
    {
        let mut place = lock(place);
        *place = Some(child);
        // Stopped while it was starting: nobody else would end it.
        if stopped.load(Ordering::SeqCst)
            && let Some(child) = place.as_mut()
        {
            let _ = child.kill();
        }
    }
    let (said, first) = (said.clone(), start.to_owned());
    // Dropped at the end of this run, so that no message goes to a program that is gone.
    let (_running, over) = crossbeam_channel::bounded::<()>(0);
    std::thread::spawn(move || {
        let mut write = |line: String| writeln!(stdin, "{line}").and_then(|()| stdin.flush());
        let mut line = Some(first);
        while let Some(next) = line {
            if write(next).is_err() {
                return;
            }
            line = crossbeam_channel::select! {
                recv(said) -> next => next.ok(),
                recv(over) -> _ => None,
            };
        }
    });
    let words = std::thread::spawn(move || {
        let mut first = Vec::new();
        let _ = (&mut err).take(4096).read_to_end(&mut first);
        let _ = std::io::copy(&mut err, &mut std::io::sink());
        String::from_utf8_lossy(&first).trim().to_owned()
    });
    let end = hear(out, on);
    if let Some(mut child) = lock(place).take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    match end {
        Some(end) => end,
        None => {
            // Something it has started could keep this open.
            let begun = Instant::now();
            while !words.is_finished() && begun.elapsed() < Duration::from_secs(1) {
                std::thread::sleep(Duration::from_millis(10));
            }
            let words = words
                .is_finished()
                .then(|| words.join().ok())
                .flatten()
                .unwrap_or_default();
            Err(if words.is_empty() {
                PluginError::NoResponse.to_string()
            } else {
                words
            })
        }
    }
}

/// Reads what a listener says until it answers the first request, which is its end. None when
/// it ends without a word.
fn hear(out: impl Read, on: &mut dyn FnMut(Happened)) -> Option<Result<(), String>> {
    #[derive(Deserialize)]
    struct Message {
        method: Option<String>,
        #[serde(default)]
        params: serde_json::Value,
        error: Option<crate::protocol::RpcError>,
    }
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Status {
        text: String,
    }
    let mut out = BufReader::new(out);
    let (mut second, mut count) = (Instant::now(), 0);
    loop {
        let mut line = Vec::new();
        let read = (&mut out).take(MAX_LINE as u64 + 1).read_until(b'\n', &mut line);
        if !matches!(read, Ok(1..)) {
            return None;
        }
        if line.len() > MAX_LINE {
            return Some(Err(PluginError::Protocol("the message is too long".into()).to_string()));
        }
        let line = String::from_utf8_lossy(&line);
        if line.trim().is_empty() {
            continue;
        }
        let message: Message = match serde_json::from_str(line.trim()) {
            Ok(message) => message,
            Err(e) => return Some(Err(PluginError::Protocol(e.to_string()).to_string())),
        };
        if second.elapsed() > Duration::from_secs(1) {
            (second, count) = (Instant::now(), 0);
        }
        count += 1;
        if count > MOST_IN_A_SECOND {
            std::thread::sleep(Duration::from_millis(50));
        }
        let Some(method) = message.method else {
            return Some(match message.error {
                Some(error) => Err(sanitize_text(error.message, 4096)),
                None => Ok(()),
            });
        };
        match method.as_str() {
            "listener/status" => {
                let status: Status = serde_json::from_value(message.params).unwrap_or_default();
                on(Happened::Status(one_line(status.text, 200)));
            }
            "listener/event" => {
                let Ok(mut event) = serde_json::from_value::<Event>(message.params) else {
                    continue;
                };
                event.title = one_line(event.title, 200);
                event.text = sanitize_text(event.text, 2000);
                event.progress = event.progress.filter(|p| p.is_finite()).map(|p| p.clamp(0.0, 1.0));
                on(Happened::Event(event));
            }
            "listener/ports" => {
                let mut ports: Ports = serde_json::from_value(message.params).unwrap_or_default();
                ports.tcp.truncate(4);
                ports.udp.truncate(4);
                on(Happened::Ports(ports));
            }
            "listener/withdraw" => {
                let event: Event = serde_json::from_value(message.params).unwrap_or_default();
                on(Happened::Withdrawn(event.id));
            }
            _ => {}
        }
    }
}

fn one_line(text: String, most: usize) -> String {
    sanitize_text(text.replace(['\n', '\r', '\t', '\u{c}'], " "), most)
}
