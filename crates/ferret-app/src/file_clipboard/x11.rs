//! The clipboard of X11 with several formats at once.
//!
//! The content stays in this program: a thread with a window nobody sees gives it to whoever
//! asks.
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt, CreateWindowAux, EventMask, PropMode, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
    SelectionRequestEvent, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

type Formats = Vec<(String, Vec<u8>)>;
pub(super) type Offered = Vec<(Atom, Vec<u8>)>;

/// A program that does not answer does not stop the window for longer.
const PATIENCE: Duration = Duration::from_millis(400);

pub(super) struct Client {
    pub conn: RustConnection,
    pub window: Window,
    pub root: Window,
    clipboard: Atom,
    targets: Atom,
}

impl Client {
    pub fn new() -> Result<Self, ReplyOrIdError> {
        let (conn, screen) = x11rb::connect(None).map_err(|e| {
            log::debug!("no X11 clipboard: {e}");
            ReplyOrIdError::IdsExhausted
        })?;
        let root = conn.setup().roots.get(screen).map_or(0, |s| s.root);
        let window = conn.generate_id()?;
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            COPY_FROM_PARENT,
            &CreateWindowAux::new(),
        )?;
        let clipboard = conn.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;
        let targets = conn.intern_atom(false, b"TARGETS")?.reply()?.atom;
        Ok(Self {
            conn,
            window,
            root,
            clipboard,
            targets,
        })
    }

    pub fn atom(&self, name: &str) -> Result<Atom, ReplyOrIdError> {
        Ok(self.conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
    }

    /// Answers a program that wants the content in a format.
    pub fn give(&self, asked: &SelectionRequestEvent, offered: Option<&Offered>) -> Result<(), ReplyOrIdError> {
        // Old programs do not say where.
        let property = if asked.property == NONE {
            asked.target
        } else {
            asked.property
        };
        let given = match offered {
            Some(all) if asked.target == self.targets => {
                let mut names: Vec<Atom> = all.iter().map(|(a, _)| *a).collect();
                names.push(self.targets);
                self.conn
                    .change_property32(PropMode::REPLACE, asked.requestor, property, AtomEnum::ATOM, &names)?;
                true
            }
            Some(all) => match all.iter().find(|(a, _)| *a == asked.target) {
                Some((kind, bytes)) => {
                    self.conn
                        .change_property8(PropMode::REPLACE, asked.requestor, property, *kind, bytes)?;
                    true
                }
                None => false,
            },
            None => false,
        };
        let answer = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: asked.time,
            requestor: asked.requestor,
            selection: asked.selection,
            target: asked.target,
            property: if given { property } else { NONE },
        };
        self.conn
            .send_event(false, asked.requestor, EventMask::NO_EVENT, answer)?;
        self.conn.flush()?;
        Ok(())
    }

    fn ask(&self, format: &str) -> Result<Option<Vec<u8>>, ReplyOrIdError> {
        let (target, place) = (self.atom(format)?, self.atom("FERRET_CLIPBOARD")?);
        self.conn
            .convert_selection(self.window, self.clipboard, target, place, CURRENT_TIME)?;
        self.conn.flush()?;
        let since = Instant::now();
        while since.elapsed() < PATIENCE {
            match self.conn.poll_for_event()? {
                Some(Event::SelectionNotify(e)) if e.target == target => {
                    if e.property == NONE {
                        return Ok(None);
                    }
                    let got = self
                        .conn
                        .get_property(true, self.window, place, AtomEnum::ANY, 0, u32::MAX / 4)?
                        .reply()?;
                    // Another type: a very long list, given in pieces. Its text is read instead.
                    return Ok((got.type_ != self.atom("INCR")?).then_some(got.value));
                }
                Some(_) => {}
                None => std::thread::sleep(Duration::from_millis(2)),
            }
        }
        Ok(None)
    }
}

struct Owner {
    client: Arc<Client>,
    offered: Arc<Mutex<Option<Offered>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Started the first time that something is put on the clipboard.
static OWNER: OnceLock<Option<Owner>> = OnceLock::new();

fn owner() -> Option<Owner> {
    let client = Arc::new(Client::new().ok()?);
    let offered = Arc::new(Mutex::new(None));
    let (here, given) = (client.clone(), offered.clone());
    let serve = move || {
        while let Ok(event) = here.conn.wait_for_event() {
            match event {
                Event::SelectionRequest(asked) => {
                    if let Err(e) = here.give(&asked, lock(&given).as_ref()) {
                        log::debug!("the clipboard was not given: {e}");
                    }
                }
                // Something else was copied: here, or in another program.
                Event::SelectionClear(_) => *lock(&given) = None,
                _ => {}
            }
        }
    };
    std::thread::Builder::new()
        .name("x11-clipboard".into())
        .spawn(serve)
        .ok()?;
    Some(Owner { client, offered })
}

pub fn offer(formats: Formats) -> bool {
    let Some(owner) = OWNER.get_or_init(owner) else {
        return false;
    };
    let c = &owner.client;
    let put = || -> Result<bool, ReplyOrIdError> {
        let ready: Result<Offered, ReplyOrIdError> = formats
            .into_iter()
            .map(|(name, bytes)| Ok((c.atom(&name)?, bytes)))
            .collect();
        *lock(&owner.offered) = Some(ready?);
        c.conn.set_selection_owner(c.window, c.clipboard, CURRENT_TIME)?;
        Ok(c.conn.get_selection_owner(c.clipboard)?.reply()?.owner == c.window)
    };
    put().unwrap_or_else(|e| {
        log::warn!("the files were not put on the clipboard: {e}");
        false
    })
}

/// What the clipboard has in a format, of this program or another one.
pub fn read(format: &str) -> Option<Vec<u8>> {
    static READER: Mutex<Option<Client>> = Mutex::new(None);
    let mut reader = lock(&READER);
    if reader.is_none() {
        *reader = Client::new().ok();
    }
    let answer = reader.as_ref()?.ask(format);
    answer.unwrap_or_else(|_| {
        // Connected again the next time.
        *reader = None;
        None
    })
}
