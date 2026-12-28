//! What Ferret puts on the clipboard of Wayland besides text: its files, in several formats.
//!
//! It is given from a thread of its own. The thread of the windows may be waiting for the
//! clipboard (`smithay-clipboard` blocks it), and it would wait for itself.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

use sctk::data_device_manager::data_offer::SelectionOffer;
use sctk::data_device_manager::data_source::{CopyPasteSource, DataSourceData, DataSourceHandler};
use sctk::data_device_manager::{DataDeviceManagerState, WritePipe};
use sctk::reexports::client::backend::ObjectId;
use sctk::reexports::client::protocol::wl_data_source::WlDataSource;
use sctk::reexports::client::{Connection, Proxy, QueueHandle};

use crate::platform_impl::wayland::state::WinitState;

/// Format and bytes.
type Formats = Vec<(String, Vec<u8>)>;

/// The last key or button: a compositor wants to know what asked for the clipboard.
static SERIAL: AtomicU32 = AtomicU32::new(0);
/// What is offered to others now.
static OURS: Mutex<Option<(ObjectId, Formats)>> = Mutex::new(None);
/// What others offer.
static THEIRS: Mutex<Option<SelectionOffer>> = Mutex::new(None);
static WAITING: Mutex<Option<Formats>> = Mutex::new(None);
static CONNECTED: OnceLock<(Connection, QueueHandle<Giver>)> = OnceLock::new();

/// A program that does not answer does not stop the window for longer.
const PATIENCE: Duration = Duration::from_millis(400);

pub(crate) fn init(conn: &Connection) {
    let mut queue = conn.new_event_queue::<Giver>();
    if CONNECTED.set((conn.clone(), queue.handle())).is_err() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("winit-clipboard".into())
        .spawn(move || while queue.blocking_dispatch(&mut Giver).is_ok() {});
}

pub(crate) fn connected() -> bool {
    CONNECTED.get().is_some()
}

pub(crate) fn used(serial: u32) {
    SERIAL.store(serial, Ordering::Relaxed);
}

pub(crate) fn offer(formats: Formats) -> bool {
    if !connected() {
        return false;
    }
    let Ok(mut waiting) = WAITING.lock() else {
        return false;
    };
    *waiting = Some(formats);
    drop(waiting);
    super::dnd::ping()
}

pub(crate) fn read(format: &str) -> Option<Vec<u8>> {
    let find = |all: &Formats| all.iter().find(|(f, _)| f == format).map(|(_, bytes)| bytes.clone());
    if let Some(waiting) = WAITING.lock().ok()?.as_ref() {
        return find(waiting);
    }
    if let Some((_, ours)) = OURS.lock().ok()?.as_ref() {
        return find(ours);
    }
    let theirs = THEIRS.lock().ok()?.clone()?;
    if !theirs.with_mime_types(|all| all.iter().any(|m| m == format)) {
        return None;
    }
    let mut pipe = theirs.receive(format.to_owned()).ok()?;
    let _ = CONNECTED.get()?.0.flush();
    let (send, answer) = mpsc::channel();
    std::thread::Builder::new()
        .name("winit-clipboard-read".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            if pipe.read_to_end(&mut bytes).is_ok() {
                let _ = send.send(bytes);
            }
        })
        .ok()?;
    answer.recv_timeout(PATIENCE).ok()
}

impl WinitState {
    /// Puts on the clipboard what waits for it.
    pub(super) fn give_clipboard(&mut self) {
        let Some((conn, queue)) = CONNECTED.get() else {
            return;
        };
        let (Some(dnd), Some(device)) =
            (self.dnd.as_mut(), self.seats.values().find_map(|s| s.data_device.as_ref()))
        else {
            return;
        };
        let Some(formats) = WAITING.lock().ok().and_then(|mut w| w.take()) else {
            return;
        };
        let source = dnd.manager.create_copy_paste_source(queue, formats.iter().map(|(f, _)| f));
        if let Ok(mut ours) = OURS.lock() {
            *ours = Some((source.inner().id(), formats));
        }
        source.set_selection(device, SERIAL.load(Ordering::Relaxed));
        // The one before is destroyed.
        dnd.clipboard = Some(source);
        let _ = conn.flush();
    }

    pub(super) fn clipboard_changed(&mut self, offer: Option<SelectionOffer>) {
        if let Ok(mut theirs) = THEIRS.lock() {
            *theirs = offer;
        }
    }
}

pub(crate) struct Giver;

impl DataSourceHandler for Giver {
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &WlDataSource,
        format: String,
        mut pipe: WritePipe,
    ) {
        let ours = OURS.lock().ok().and_then(|ours| {
            let (_, formats) = ours.as_ref().filter(|(id, _)| *id == source.id())?;
            formats.iter().find(|(f, _)| *f == format).map(|(_, bytes)| bytes.clone())
        });
        // Whoever asks may be slow to read.
        let _ = std::thread::Builder::new().name("winit-clipboard-give".into()).spawn(move || {
            let _ = pipe.write_all(&ours.unwrap_or_default());
        });
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        if let Ok(mut ours) = OURS.lock() {
            if ours.as_ref().is_some_and(|(id, _)| *id == source.id()) {
                *ours = None;
            }
        }
    }

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: sctk::reexports::client::protocol::wl_data_device_manager::DndAction,
    ) {
    }
}

sctk::reexports::client::delegate_dispatch!(
    Giver: [WlDataSource: DataSourceData] => DataDeviceManagerState
);

/// The source in use, kept alive.
pub(crate) type Source = CopyPasteSource;
