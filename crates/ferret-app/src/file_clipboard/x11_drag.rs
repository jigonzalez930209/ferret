//! Files dragged from Ferret to other programs on X11 (the XDND protocol).
//!
//! The window where the button was pressed keeps the pointer, so another thread looks where it
//! is, tells the window below what is coming, and gives it the files when the button is let go.
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::Event;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ClipOrdering, ConfigureWindowAux, ConnectionExt, CreateGCAux, CreateWindowAux,
    EventMask, GrabMode, ImageFormat, KeyButMask, ModMask, Rectangle, Window, WindowClass,
};
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

use super::x11::{Client, Offered};

const VERSION: u32 = 5;
const EVERY: Duration = Duration::from_millis(12);
/// To ask again one that says no.
const AGAIN: Duration = Duration::from_millis(60);
/// For a program that does not answer.
const PATIENCE: Duration = Duration::from_millis(500);
/// For one that is taking the files.
const TO_FINISH: Duration = Duration::from_secs(5);

/// What follows the pointer: BGRA, premultiplied.
pub struct Badge {
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<u8>,
}

struct Atoms {
    aware: Atom,
    proxy: Atom,
    enter: Atom,
    position: Atom,
    status: Atom,
    leave: Atom,
    drop: Atom,
    finished: Atom,
    selection: Atom,
    copy: Atom,
    r#move: Atom,
}

#[derive(Clone, Copy, PartialEq)]
struct Target {
    window: Window,
    /// Who gets the messages: some windows have another one for it.
    to: Window,
    version: u32,
}

struct Drag {
    client: Client,
    atoms: Atoms,
    root: Window,
    offered: Offered,
    badge: Option<Window>,
    escape: Option<u8>,
    cancelled: bool,
    target: Option<Target>,
    accepted: bool,
    /// Since when the answer to the last position is awaited.
    asked: Option<Instant>,
    finished: bool,
    last: (i16, i16, Atom),
    /// When the last position was told.
    told: Instant,
    /// The button is up, and it has been asked again since then.
    asked_at_end: bool,
}

/// The drag that has not left the window yet.
static INSIDE: Mutex<Option<Drag>> = Mutex::new(None);

/// Says that these files are being dragged, while they are still over the window. GNOME takes
/// a drag of X11 to the windows of Wayland only when it hears of it with the pointer there.
pub fn prepare(files: Vec<(String, Vec<u8>)>) {
    let drag = Drag::new(files).unwrap_or_else(|e| {
        log::warn!("the files cannot be dragged out: {e}");
        None
    });
    *INSIDE.lock().unwrap_or_else(PoisonError::into_inner) = drag;
}

/// It has ended inside.
pub fn forget() {
    INSIDE.lock().unwrap_or_else(PoisonError::into_inner).take();
}

/// Takes them out of the window, if the button is down.
pub fn start(badge: Option<Badge>) -> bool {
    let inside = INSIDE.lock().unwrap_or_else(PoisonError::into_inner).take();
    let Some(mut drag) = inside else { return false };
    match drag.leave(badge) {
        Ok(true) => {}
        Ok(false) => return false,
        Err(e) => {
            log::warn!("the files cannot be dragged out: {e}");
            return false;
        }
    }
    let run = move || {
        if let Err(e) = drag.run() {
            log::warn!("dragging stopped: {e}");
        }
    };
    std::thread::Builder::new().name("x11-drag".into()).spawn(run).is_ok()
}

impl Drag {
    fn new(files: Vec<(String, Vec<u8>)>) -> Result<Option<Self>, ReplyOrIdError> {
        let client = Client::new()?;
        let root = client.root;
        let pointer = client.conn.query_pointer(root)?.reply()?;
        if !pointer.mask.contains(KeyButMask::BUTTON1) {
            return Ok(None);
        }
        let atoms = Atoms {
            aware: client.atom("XdndAware")?,
            proxy: client.atom("XdndProxy")?,
            enter: client.atom("XdndEnter")?,
            position: client.atom("XdndPosition")?,
            status: client.atom("XdndStatus")?,
            leave: client.atom("XdndLeave")?,
            drop: client.atom("XdndDrop")?,
            finished: client.atom("XdndFinished")?,
            selection: client.atom("XdndSelection")?,
            copy: client.atom("XdndActionCopy")?,
            r#move: client.atom("XdndActionMove")?,
        };
        let offered: Result<Offered, ReplyOrIdError> = files
            .into_iter()
            .map(|(name, bytes)| Ok((client.atom(&name)?, bytes)))
            .collect();
        client
            .conn
            .set_selection_owner(client.window, atoms.selection, CURRENT_TIME)?;
        client.conn.flush()?;
        Ok(Some(Self {
            atoms,
            root,
            offered: offered?,
            badge: None,
            escape: None,
            cancelled: false,
            target: None,
            accepted: false,
            asked: None,
            finished: false,
            last: (i16::MIN, 0, NONE),
            told: Instant::now(),
            asked_at_end: false,
            client,
        }))
    }

    /// The pointer goes out: from here on this follows it. False when the button is up.
    fn leave(&mut self, badge: Option<Badge>) -> Result<bool, ReplyOrIdError> {
        let pointer = self.client.conn.query_pointer(self.root)?.reply()?;
        if !pointer.mask.contains(KeyButMask::BUTTON1) {
            return Ok(false);
        }
        // Without them it works just the same.
        self.escape = self.escape_key().unwrap_or_default();
        if let Some(escape) = self.escape {
            // Every press comes here until the end, that closes this connection. Not with all
            // the modifiers: window managers have Alt+Escape, and then none would be given.
            let locks = [
                ModMask::default(),
                ModMask::LOCK,
                ModMask::M2,
                ModMask::LOCK | ModMask::M2,
            ];
            for held in locks.into_iter().flat_map(|m| [m, m | ModMask::CONTROL]) {
                self.client
                    .conn
                    .grab_key(false, self.root, held, escape, GrabMode::ASYNC, GrabMode::ASYNC)?
                    .ignore_error();
            }
        }
        if let Some(badge) = badge {
            self.badge = self.draw(&badge, (pointer.root_x, pointer.root_y)).unwrap_or_default();
        }
        Ok(true)
    }

    fn escape_key(&self) -> Result<Option<u8>, ReplyOrIdError> {
        const ESCAPE: u32 = 0xff1b;
        let (first, last) = (
            self.client.conn.setup().min_keycode,
            self.client.conn.setup().max_keycode,
        );
        let keys = self
            .client
            .conn
            .get_keyboard_mapping(first, last - first + 1)?
            .reply()?;
        let each = usize::from(keys.keysyms_per_keycode).max(1);
        let at = keys.keysyms.chunks(each).position(|k| k.contains(&ESCAPE));
        Ok(at.and_then(|at| u8::try_from(usize::from(first) + at).ok()))
    }

    /// A small window with the name, that lets the pointer through.
    fn draw(&self, badge: &Badge, at: (i16, i16)) -> Result<Option<Window>, ReplyOrIdError> {
        let conn = &self.client.conn;
        let depth = conn.get_geometry(self.root)?.reply()?.depth;
        let bytes = u32::from(badge.width) * u32::from(badge.height) * 4;
        if depth != 24 || bytes as usize != badge.pixels.len() || bytes > 200_000 {
            return Ok(None);
        }
        let window = conn.generate_id()?;
        let look = CreateWindowAux::new().override_redirect(1);
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            window,
            self.root,
            at.0,
            at.1,
            badge.width,
            badge.height,
            0,
            WindowClass::INPUT_OUTPUT,
            COPY_FROM_PARENT,
            &look,
        )?;
        // Only where something is drawn.
        let mut rows = Vec::new();
        let width = usize::from(badge.width).max(1);
        for (y, row) in badge.pixels.chunks(width * 4).enumerate() {
            let solid = |p: &[u8]| p.get(3).is_some_and(|a| *a > 127);
            let first = row.chunks(4).position(solid);
            let last = row.chunks(4).rposition(solid);
            if let Some((first, last)) = first.zip(last) {
                rows.push(Rectangle {
                    x: first as i16,
                    y: y as i16,
                    width: (last - first + 1) as u16,
                    height: 1,
                });
            }
        }
        conn.shape_rectangles(SO::SET, SK::BOUNDING, ClipOrdering::UNSORTED, window, 0, 0, &rows)?;
        conn.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, window, 0, 0, &[])?;
        conn.map_window(window)?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, window, &CreateGCAux::new())?;
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            window,
            gc,
            badge.width,
            badge.height,
            0,
            0,
            0,
            depth,
            &badge.pixels,
        )?;
        conn.free_gc(gc)?;
        conn.flush()?;
        Ok(Some(window))
    }

    fn number(&self, window: Window, property: Atom, kind: AtomEnum) -> Option<u32> {
        let asked = self
            .client
            .conn
            .get_property(false, window, property, kind, 0, 1)
            .ok()?;
        asked.reply().ok()?.value32()?.next()
    }

    /// The window that takes files at a place: the outer one that says so.
    fn below(&self, at: (i16, i16)) -> Result<Option<Target>, ReplyOrIdError> {
        let conn = &self.client.conn;
        let mut window = self.root;
        // Windows are not nested deeper than this.
        for _ in 0..32 {
            let to = self
                .number(window, self.atoms.proxy, AtomEnum::WINDOW)
                .filter(|p| self.number(*p, self.atoms.proxy, AtomEnum::WINDOW) == Some(*p))
                .unwrap_or(window);
            if let Some(version) = self.number(to, self.atoms.aware, AtomEnum::ATOM).filter(|v| *v >= 3) {
                let version = version.min(VERSION);
                return Ok(Some(Target { window, to, version }));
            }
            let child = conn
                .translate_coordinates(self.root, window, at.0, at.1)?
                .reply()?
                .child;
            if child == NONE {
                return Ok(None);
            }
            window = child;
        }
        Ok(None)
    }

    fn tell(&self, target: Target, what: Atom, data: [u32; 4]) -> Result<(), ReplyOrIdError> {
        let data = [self.client.window, data[0], data[1], data[2], data[3]];
        let message = ClientMessageEvent::new(32, target.window, what, data);
        // It may have been closed: then nobody hears it.
        self.client
            .conn
            .send_event(false, target.to, EventMask::NO_EVENT, message)?
            .ignore_error();
        Ok(())
    }

    fn listen(&mut self) -> Result<(), ReplyOrIdError> {
        while let Some(event) = self.client.conn.poll_for_event()? {
            match event {
                Event::SelectionRequest(asked) => {
                    // Whoever asked may be gone.
                    let _ = self.client.give(&asked, Some(&self.offered));
                }
                Event::KeyPress(key) if Some(key.detail) == self.escape => self.cancelled = true,
                Event::ClientMessage(m) => {
                    let data = m.data.as_data32();
                    let from = self.target.is_some_and(|t| t.window == data[0] || t.to == data[0]);
                    if m.type_ == self.atoms.status && from {
                        self.accepted = data[1] & 1 != 0;
                        self.asked = None;
                    } else if m.type_ == self.atoms.finished {
                        self.finished = true;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn enter(&mut self, target: Option<Target>) -> Result<(), ReplyOrIdError> {
        if target == self.target {
            return Ok(());
        }
        if let Some(old) = self.target {
            self.tell(old, self.atoms.leave, [0; 4])?;
        }
        (self.target, self.accepted, self.asked) = (target, false, None);
        self.last = (i16::MIN, 0, NONE);
        if let Some(new) = target {
            let kind = |n: usize| self.offered.get(n).map_or(NONE, |(a, _)| *a);
            self.tell(new, self.atoms.enter, [new.version << 24, kind(0), kind(1), kind(2)])?;
        }
        Ok(())
    }

    fn run(&mut self) -> Result<(), ReplyOrIdError> {
        let answer = self.follow();
        if let Some(badge) = self.badge {
            self.client.conn.destroy_window(badge)?;
        }
        self.client.conn.flush()?;
        answer
    }

    fn follow(&mut self) -> Result<(), ReplyOrIdError> {
        loop {
            self.listen()?;
            let p = self.client.conn.query_pointer(self.root)?.reply()?;
            let at = (p.root_x, p.root_y);
            let held = p.mask.contains(KeyButMask::BUTTON1);
            if let Some(badge) = self.badge {
                let place = ConfigureWindowAux::new()
                    .x(i32::from(at.0))
                    .y(i32::from(at.1))
                    .stack_mode(x11rb::protocol::xproto::StackMode::ABOVE);
                self.client.conn.configure_window(badge, &place)?;
            }
            if self.cancelled {
                return self.enter(None);
            }
            if held {
                let target = self.below(at)?;
                self.enter(target)?;
            }
            let copy = p.mask.contains(KeyButMask::CONTROL);
            let now = (at.0, at.1, if copy { self.atoms.copy } else { self.atoms.r#move });
            let waiting = self.asked.is_some_and(|t| t.elapsed() < PATIENCE);
            // GNOME answers for the windows of Wayland before they have said anything: a no is
            // asked again, also with the pointer still, and once more when the button is up.
            let again = !self.accepted
                && if held {
                    self.told.elapsed() > AGAIN
                } else {
                    !self.asked_at_end
                };
            if let Some(target) = self.target
                && (now != self.last || again)
                && !waiting
            {
                self.asked_at_end = !held;
                self.told = Instant::now();
                let place = (at.0 as u16 as u32) << 16 | at.1 as u16 as u32;
                self.tell(target, self.atoms.position, [0, place, CURRENT_TIME, now.2])?;
                (self.last, self.asked) = (now, Some(Instant::now()));
            } else if !held && !waiting {
                return self.let_go();
            }
            self.client.conn.flush()?;
            std::thread::sleep(EVERY);
        }
    }

    fn let_go(&mut self) -> Result<(), ReplyOrIdError> {
        if !self.accepted {
            return self.enter(None);
        }
        if let Some(badge) = self.badge.take() {
            self.client.conn.destroy_window(badge)?;
        }
        if let Some(target) = self.target {
            self.tell(target, self.atoms.drop, [0, CURRENT_TIME, 0, 0])?;
        }
        let since = Instant::now();
        while !self.finished && since.elapsed() < TO_FINISH {
            self.client.conn.flush()?;
            std::thread::sleep(EVERY);
            self.listen()?;
        }
        Ok(())
    }
}
