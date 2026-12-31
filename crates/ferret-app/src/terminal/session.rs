//! One shell: its pseudo terminal, and the screen that alacritty keeps of what it writes.
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::tty;
use crossbeam_channel::{Receiver, Sender};
use ferret_core::worker::Waker;

/// Lines that can be scrolled back to.
const HISTORY: usize = 20_000;

#[derive(Clone)]
pub struct Listener {
    events: Sender<Event>,
    waker: Waker,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        // That there is something new to draw needs no more than a new picture.
        if !matches!(event, Event::Wakeup) {
            let _ = self.events.send(event);
        }
        (self.waker)();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub columns: u16,
    pub lines: u16,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }
    fn screen_lines(&self) -> usize {
        usize::from(self.lines)
    }
    fn columns(&self) -> usize {
        usize::from(self.columns)
    }
}

fn window_size(size: Size) -> WindowSize {
    WindowSize {
        num_lines: size.lines,
        num_cols: size.columns,
        cell_width: 8,
        cell_height: 16,
    }
}

pub struct Session {
    pub term: Arc<FairMutex<Term<Listener>>>,
    input: EventLoopSender,
    events: Receiver<Event>,
    pub size: Size,
    /// The one the program gives itself.
    pub title: Option<String>,
    /// The process of the shell, where the system tells about it.
    shell: Option<u32>,
    /// The folder it started in or was last taken to.
    pub folder: PathBuf,
    /// Something has been written since the last Enter.
    typed: bool,
    pub closed: bool,
}

impl Session {
    pub fn open(folder: &Path, size: Size, waker: Waker) -> std::io::Result<Self> {
        let env = [("TERM", "xterm-256color"), ("COLORTERM", "truecolor")];
        let options = tty::Options {
            working_directory: Some(folder.to_path_buf()),
            env: env
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .into_iter()
                .collect::<HashMap<_, _>>(),
            ..Default::default()
        };
        let pty = tty::new(&options, window_size(size), 0)?;
        #[cfg(unix)]
        let shell = Some(pty.child().id());
        #[cfg(not(unix))]
        let shell = None;
        let (events_in, events) = crossbeam_channel::unbounded();
        let listener = Listener {
            events: events_in,
            waker,
        };
        let config = Config {
            scrolling_history: HISTORY,
            ..Default::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener.clone())));
        let event_loop = EventLoop::new(Arc::clone(&term), listener, pty, false, false)?;
        let input = event_loop.channel();
        event_loop.spawn();
        Ok(Self {
            term,
            input,
            events,
            size,
            title: None,
            shell,
            folder: folder.to_path_buf(),
            typed: false,
            closed: false,
        })
    }

    fn send(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let _ = self.input.send(Msg::Input(bytes.into()));
    }

    /// What the user writes: the view goes back to the end.
    pub fn write(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        self.typed = !matches!(bytes.last(), Some(b'\r' | 0x03));
        let mut term = self.term.lock();
        term.scroll_display(Scroll::Bottom);
        term.selection = None;
        drop(term);
        self.send(bytes);
    }

    pub fn resize(&mut self, size: Size) {
        if size != self.size {
            self.size = size;
            self.term.lock().resize(size);
            let _ = self.input.send(Msg::Resize(window_size(size)));
        }
    }

    /// Answers the program and takes note. Gives back what it wants on the clipboard.
    pub fn poll(&mut self) -> Option<String> {
        let mut clipboard = None;
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::PtyWrite(text) => self.send(text.into_bytes()),
                Event::TextAreaSizeRequest(say) => self.send(say(window_size(self.size)).into_bytes()),
                Event::Title(title) => self.title = Some(title),
                Event::ResetTitle => self.title = None,
                Event::ClipboardStore(_, text) => clipboard = Some(text),
                Event::ChildExit(_) | Event::Exit => self.closed = true,
                _ => {}
            }
        }
        clipboard
    }

    /// Whether it can be told whether a program has the terminal. Where it cannot, the shell
    /// is never written to on its own.
    pub fn can_follow(&self) -> bool {
        self.shell.is_some() && Path::new("/proc/self/stat").exists()
    }

    /// The shell waits for a command and nothing is half written: it can be told to go
    /// elsewhere without breaking what somebody is doing.
    pub fn at_rest(&self) -> bool {
        !self.typed && !self.closed && self.shell.is_some_and(in_front)
    }

    /// Where the shell is, where the system tells.
    pub fn shell_folder(&self) -> Option<PathBuf> {
        let id = self.shell?;
        std::fs::read_link(format!("/proc/{id}/cwd")).ok()
    }

    /// Takes the shell to a folder.
    pub fn change_folder(&mut self, folder: &Path) {
        self.folder = folder.to_path_buf();
        if self.shell_folder().as_deref() == Some(folder) {
            return;
        }
        // The space keeps it out of the history of most shells.
        if let Some(word) = word(folder) {
            self.send(format!(" cd {word}\r").into_bytes());
        }
    }

    /// The text of what is on the screen, line by line.
    pub fn screen_text(&self) -> String {
        let term = self.term.lock();
        let offset = term.grid().display_offset() as i32;
        let last = Column(term.columns().saturating_sub(1));
        let lines = (0..term.screen_lines() as i32).map(|row| {
            let line = Line(row - offset);
            term.bounds_to_string(Point::new(line, Column(0)), Point::new(line, last))
                .trim_end()
                .to_owned()
        });
        lines.collect::<Vec<_>>().join("\n")
    }
}

/// A path as the shell of this system reads it.
pub fn word(path: &Path) -> Option<String> {
    super::keys::quoted(&path.to_string_lossy(), cfg!(windows))
}

/// Whether the shell itself has the terminal, and not a program it started.
fn in_front(shell: u32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{shell}/stat")) else {
        return false;
    };
    // After the name, which may have spaces: state, parent, group, session, terminal, front.
    let after = stat.rsplit_once(')').map(|(_, a)| a).unwrap_or_default();
    let fields: Vec<&str> = after.split_whitespace().collect();
    matches!((fields.get(2), fields.get(5)), (Some(group), Some(front)) if group == front)
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.input.send(Msg::Shutdown);
    }
}
