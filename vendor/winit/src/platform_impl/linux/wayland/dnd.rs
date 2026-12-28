//! Wayland `wl_data_device` / `wl_data_source` drag-and-drop (outbound & inbound).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use sctk::data_device_manager::data_device::{DataDeviceData, DataDeviceHandler};
use sctk::data_device_manager::data_offer::{DataOfferHandler, DragOffer};
use sctk::data_device_manager::data_source::{DataSourceHandler, DragSource};
use sctk::data_device_manager::{DataDeviceManagerState, WritePipe};
use sctk::reexports::calloop::ping::Ping;
use sctk::reexports::client::protocol::wl_data_device::WlDataDevice;
use sctk::reexports::client::protocol::wl_data_device_manager::DndAction;
use sctk::reexports::client::protocol::wl_data_source::WlDataSource;
use sctk::reexports::client::protocol::wl_shm;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{Connection, Proxy, QueueHandle};
use sctk::seat::pointer::CursorIcon;
use sctk::shell::WaylandSurface;
use sctk::shm::slot::{Buffer, SlotPool};

macro_rules! dnd_debug {
    ($($arg:tt)*) => {
        if std::env::var_os("FERRET_DND_DEBUG").is_some() {
            eprintln!("[ferret-wayland-dnd] {}", format_args!($($arg)*));
        }
    };
}

use crate::dpi::LogicalPosition;
use crate::event::{DeviceId, WindowEvent};
use crate::platform_impl::wayland::seat::WinitPointerDataExt;
use crate::platform_impl::wayland::state::WinitState;
use crate::platform_impl::wayland::{WindowId, make_wid};

/// Pre-rendered ARGB8888 (premultiplied BGRA) drag icon surface attached to `wl_data_device.start_drag`.
#[derive(Debug, Clone)]
pub struct DragIcon {
    pub width: u32,
    pub height: u32,
    pub scale: i32,
    pub argb8888: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct OutboundDragRequest {
    pub paths: Vec<PathBuf>,
    pub copy: bool,
    pub icon: Option<DragIcon>,
}

struct DndBridge {
    ping: Ping,
    pending_outbound: Mutex<Option<OutboundDragRequest>>,
    pending_inbound: Mutex<Vec<(WindowId, Vec<PathBuf>)>>,
}

static BRIDGE: OnceLock<Arc<DndBridge>> = OnceLock::new();

pub(crate) fn init_bridge(ping: Ping) {
    let _ = BRIDGE.set(Arc::new(DndBridge {
        ping,
        pending_outbound: Mutex::new(None),
        pending_inbound: Mutex::new(Vec::new()),
    }));
}

/// Wakes the thread of the windows.
pub(crate) fn ping() -> bool {
    BRIDGE.get().map(|b| b.ping.ping()).is_some()
}

pub(crate) fn request_file_drag(paths: Vec<PathBuf>, copy: bool, icon: Option<DragIcon>) -> bool {
    if paths.is_empty() {
        return false;
    }
    let Some(bridge) = BRIDGE.get() else {
        return false;
    };
    if let Ok(mut slot) = bridge.pending_outbound.lock() {
        *slot = Some(OutboundDragRequest { paths, copy, icon });
    } else {
        return false;
    }
    bridge.ping.ping();
    true
}

pub struct ActiveDragSource {
    pub source: DragSource,
    pub paths: Vec<PathBuf>,
    pub copy: bool,
    pub accepted_mime: Option<bool>,
    pub current_action: DndAction,
    pub icon_surface: Option<WlSurface>,
    pub _icon_buffer: Option<Buffer>,
    pub _icon_pool: Option<SlotPool>,
}

impl Drop for ActiveDragSource {
    fn drop(&mut self) {
        if let Some(surface) = self.icon_surface.take() {
            surface.destroy();
        }
    }
}

pub struct WaylandDndState {
    pub manager: DataDeviceManagerState,
    pub active_source: Option<ActiveDragSource>,
    pub hovered_window: Option<(WindowId, f64)>,
    pub active_offer: Option<DragOffer>,
    /// What this program has on the clipboard, besides text.
    pub(crate) clipboard: Option<super::clipboard::Source>,
}

impl WaylandDndState {
    pub fn new(manager: DataDeviceManagerState) -> Self {
        Self {
            manager,
            active_source: None,
            hovered_window: None,
            active_offer: None,
            clipboard: None,
        }
    }
}

fn percent_encode_uri(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(raw.len() + 8);
    out.push_str("file://");
    for byte in raw.as_bytes() {
        let keep = byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~');
        if keep {
            out.push(*byte as char);
        } else {
            out.push('%');
            let hi = (byte >> 4) & 0xf;
            let lo = byte & 0xf;
            out.push(char::from_digit(u32::from(hi), 16).unwrap_or('0').to_ascii_uppercase());
            out.push(char::from_digit(u32::from(lo), 16).unwrap_or('0').to_ascii_uppercase());
        }
    }
    out
}

fn format_uri_list(paths: &[PathBuf]) -> String {
    let mut out = String::new();
    for p in paths {
        out.push_str(&percent_encode_uri(p));
        out.push_str("\r\n");
    }
    out
}

fn format_gnome_copied_files(paths: &[PathBuf], copy: bool) -> String {
    let mut out = String::from(if copy { "copy" } else { "cut" });
    for p in paths {
        out.push('\n');
        out.push_str(&percent_encode_uri(p));
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_uri_list(raw: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let rest = if let Some(r) = trimmed.strip_prefix("file://localhost") {
            r
        } else if let Some(r) = trimmed.strip_prefix("file://") {
            r
        } else {
            continue;
        };
        let decoded = percent_decode(rest);
        let path = PathBuf::from(decoded);
        if path.is_absolute() {
            out.push(path);
        }
    }
    out
}

impl WinitState {
    pub(crate) fn handle_dnd_ping(&mut self, conn: &Connection, qh: &QueueHandle<Self>) {
        self.give_clipboard();
        let Some(bridge) = BRIDGE.get() else {
            return;
        };

        if let Ok(mut drops) = bridge.pending_inbound.lock() {
            for (window_id, paths) in drops.drain(..) {
                for path in paths {
                    self.events_sink
                        .push_window_event(WindowEvent::DroppedFile(path), window_id);
                }
                self.dispatched_events = true;
            }
        }

        let req = bridge
            .pending_outbound
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        let Some(req) = req else {
            return;
        };
        let Some(dnd) = self.dnd.as_mut() else {
            return;
        };

        let seat_info = self.seats.values().find_map(|s| {
            let device = s.data_device.as_ref()?;
            let ptr = s.pointer.as_ref()?;
            let data = ptr.pointer().winit_data();
            let serial = data.latest_button_serial();
            if serial == 0 {
                return None;
            }
            Some((device, serial, data.focused_window()))
        });
        let Some((device, serial, focused_wid)) = seat_info else {
            return;
        };

        let windows = self.windows.borrow();
        let origin_surface = focused_wid
            .and_then(|wid| windows.get(&wid))
            .or_else(|| windows.values().next())
            .map(|w| w.lock().unwrap().window.wl_surface().clone());
        drop(windows);

        let Some(origin_surface) = origin_surface else {
            return;
        };

        let (icon_surface, icon_buffer, icon_pool, icon_dims) = match req.icon {
            Some(icon)
                if icon.width > 0
                    && icon.height > 0
                    && icon.argb8888.len() == (icon.width as usize) * (icon.height as usize) * 4 =>
            {
                let mut pool_opt = SlotPool::new(icon.argb8888.len(), &self.shm).ok();
                let mut buf_opt = None;
                let mut surf_opt = None;
                let mut dims_opt = None;
                if let Some(pool) = pool_opt.as_mut() {
                    if let Ok((buffer, canvas)) = pool.create_buffer(
                        icon.width as i32,
                        icon.height as i32,
                        (icon.width * 4) as i32,
                        wl_shm::Format::Argb8888,
                    ) {
                        let surface = self.compositor_state.create_surface(qh);
                        let n = icon.argb8888.len().min(canvas.len());
                        canvas[..n].copy_from_slice(&icon.argb8888[..n]);
                        surf_opt = Some(surface);
                        buf_opt = Some(buffer);
                        dims_opt = Some((icon.width as i32, icon.height as i32, icon.scale.max(1)));
                    }
                }
                (surf_opt, buf_opt, pool_opt, dims_opt)
            }
            _ => (None, None, None, None),
        };

        let source = dnd.manager.create_drag_and_drop_source(
            qh,
            ["text/uri-list", "x-special/gnome-copied-files", "text/plain;charset=utf-8"],
            DndAction::Copy | DndAction::Move | DndAction::Ask,
        );
        dnd_debug!(
            "start_drag serial={} paths={} copy={} has_icon={}",
            serial,
            req.paths.len(),
            req.copy,
            icon_surface.is_some()
        );
        source.start_drag(device, &origin_surface, icon_surface.as_ref(), serial);
        if let (Some(surface), Some(buffer), Some((w, h, scale))) =
            (icon_surface.as_ref(), icon_buffer.as_ref(), icon_dims)
        {
            surface.set_buffer_scale(scale);
            let _ = buffer.attach_to(surface);
            surface.damage_buffer(0, 0, w, h);
            surface.commit();
        }
        dnd.active_source = Some(ActiveDragSource {
            source,
            paths: req.paths,
            copy: req.copy,
            accepted_mime: None,
            current_action: DndAction::None,
            icon_surface,
            _icon_buffer: icon_buffer,
            _icon_pool: icon_pool,
        });
        self.update_drag_cursor(conn);
        let _ = conn.flush();
    }

    fn update_drag_cursor(&self, conn: &Connection) {
        let Some(active) = self.dnd.as_ref().and_then(|d| d.active_source.as_ref()) else {
            return;
        };
        let icon = match active.accepted_mime {
            Some(true) => match active.current_action {
                DndAction::Copy => CursorIcon::Copy,
                DndAction::Move => CursorIcon::Move,
                DndAction::Ask => CursorIcon::ContextMenu,
                _ => {
                    if active.copy {
                        CursorIcon::Copy
                    } else {
                        CursorIcon::Move
                    }
                }
            },
            None | Some(false) => CursorIcon::Grabbing,
        };
        for seat in self.seats.values() {
            if let Some(ptr) = seat.pointer.as_ref() {
                let _ = ptr.set_cursor(conn, icon);
            }
        }
        let _ = conn.flush();
    }
}

impl DataSourceHandler for WinitState {
    fn accept_mime(
        &mut self,
        conn: &Connection,
        _qh: &QueueHandle<Self>,
        _source: &WlDataSource,
        mime: Option<String>,
    ) {
        dnd_debug!("source accept_mime={:?}", mime);
        if let Some(active) = self.dnd.as_mut().and_then(|d| d.active_source.as_mut()) {
            active.accepted_mime = Some(mime.is_some());
        }
        self.update_drag_cursor(conn);
    }

    fn send_request(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _source: &WlDataSource,
        mime: String,
        mut fd: WritePipe,
    ) {
        dnd_debug!("source send_request mime={}", mime);
        let Some(active) = self.dnd.as_ref().and_then(|d| d.active_source.as_ref()) else {
            return;
        };
        let payload = if mime == "x-special/gnome-copied-files" {
            format_gnome_copied_files(&active.paths, active.copy).into_bytes()
        } else {
            format_uri_list(&active.paths).into_bytes()
        };
        let _ = std::thread::Builder::new()
            .name("winit-dnd-send".into())
            .spawn(move || {
                let _ = fd.write_all(&payload);
            });
    }

    fn cancelled(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _source: &WlDataSource) {
        dnd_debug!("source cancelled");
        if let Some(dnd) = self.dnd.as_mut() {
            dnd.active_source = None;
        }
    }

    fn dnd_dropped(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _source: &WlDataSource) {
        dnd_debug!("source dnd_dropped");
    }

    fn dnd_finished(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _source: &WlDataSource) {
        dnd_debug!("source dnd_finished");
        if let Some(dnd) = self.dnd.as_mut() {
            dnd.active_source = None;
        }
    }

    fn action(
        &mut self,
        conn: &Connection,
        _qh: &QueueHandle<Self>,
        _source: &WlDataSource,
        action: DndAction,
    ) {
        dnd_debug!("source action={:?}", action);
        if let Some(active) = self.dnd.as_mut().and_then(|d| d.active_source.as_mut()) {
            active.current_action = action;
        }
        self.update_drag_cursor(conn);
    }
}

impl DataDeviceHandler for WinitState {
    fn enter(
        &mut self,
        conn: &Connection,
        _qh: &QueueHandle<Self>,
        data_device: &WlDataDevice,
        x: f64,
        y: f64,
        wl_surface: &WlSurface,
    ) {
        let Some(dnd) = self.dnd.as_mut() else {
            return;
        };
        let wid = make_wid(wl_surface);
        let scale = self
            .windows
            .borrow()
            .get(&wid)
            .map(|w| w.lock().unwrap().scale_factor())
            .unwrap_or(1.0);

        let Some(offer) = data_device.data::<DataDeviceData>().and_then(|d| d.drag_offer()) else {
            return;
        };
        offer.accept_mime_type(offer.serial, Some("text/uri-list".to_owned()));
        offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move);
        let _ = conn.flush();

        dnd.hovered_window = Some((wid, scale));
        dnd.active_offer = Some(offer);

        let position = LogicalPosition::new(x, y).to_physical(scale);
        self.events_sink.push_window_event(
            WindowEvent::CursorMoved {
                device_id: DeviceId::dummy(),
                position,
            },
            wid,
        );
        self.events_sink
            .push_window_event(WindowEvent::HoveredFile(PathBuf::new()), wid);
        self.dispatched_events = true;
    }

    fn leave(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _data_device: &WlDataDevice) {
        let Some(dnd) = self.dnd.as_mut() else {
            return;
        };
        if let Some((wid, _)) = dnd.hovered_window.take() {
            self.events_sink
                .push_window_event(WindowEvent::HoveredFileCancelled, wid);
            self.dispatched_events = true;
        }
        dnd.active_offer = None;
    }

    fn motion(
        &mut self,
        conn: &Connection,
        _qh: &QueueHandle<Self>,
        _data_device: &WlDataDevice,
        x: f64,
        y: f64,
    ) {
        let Some(dnd) = self.dnd.as_ref() else {
            return;
        };
        if let Some(offer) = &dnd.active_offer {
            offer.accept_mime_type(offer.serial, Some("text/uri-list".to_owned()));
            offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move);
            let _ = conn.flush();
        }
        let Some((wid, scale)) = dnd.hovered_window else {
            return;
        };
        let position = LogicalPosition::new(x, y).to_physical(scale);
        self.events_sink.push_window_event(
            WindowEvent::CursorMoved {
                device_id: DeviceId::dummy(),
                position,
            },
            wid,
        );
        self.events_sink
            .push_window_event(WindowEvent::HoveredFile(PathBuf::new()), wid);
        self.dispatched_events = true;
    }

    fn selection(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, data_device: &WlDataDevice) {
        let offer = data_device.data::<DataDeviceData>().and_then(|d| d.selection_offer());
        self.clipboard_changed(offer);
    }

    fn drop_performed(&mut self, conn: &Connection, _qh: &QueueHandle<Self>, _data_device: &WlDataDevice) {
        let Some(dnd) = self.dnd.as_mut() else {
            return;
        };
        let Some((wid, _)) = dnd.hovered_window.take() else {
            return;
        };
        let Some(offer) = dnd.active_offer.take() else {
            return;
        };
        let Ok(mut pipe) = offer.receive("text/uri-list".to_owned()) else {
            offer.finish();
            offer.destroy();
            let _ = conn.flush();
            return;
        };
        let _ = conn.flush();
        let conn_clone = conn.clone();

        let _ = std::thread::Builder::new()
            .name("winit-dnd-recv".into())
            .spawn(move || {
                let mut raw = String::new();
                if pipe.read_to_string(&mut raw).is_ok() {
                    let paths = parse_uri_list(&raw);
                    if !paths.is_empty() {
                        if let Some(bridge) = BRIDGE.get() {
                            if let Ok(mut drops) = bridge.pending_inbound.lock() {
                                drops.push((wid, paths));
                            }
                            bridge.ping.ping();
                        }
                    }
                }
                offer.finish();
                offer.destroy();
                let _ = conn_clone.flush();
            });
    }
}

impl DataOfferHandler for WinitState {
    fn source_actions(
        &mut self,
        conn: &Connection,
        _qh: &QueueHandle<Self>,
        offer: &mut DragOffer,
        _actions: DndAction,
    ) {
        offer.accept_mime_type(offer.serial, Some("text/uri-list".to_owned()));
        offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move);
        let _ = conn.flush();
    }

    fn selected_action(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _offer: &mut DragOffer,
        _actions: DndAction,
    ) {
    }
}

sctk::delegate_data_device!(WinitState);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_list_round_trip_handles_spaces_and_utf8() {
        let paths = vec![
            PathBuf::from("/tmp/hello world.txt"),
            PathBuf::from("/home/user/carpeta ñandú/archivo.pdf"),
        ];
        let encoded = format_uri_list(&paths);
        let decoded = parse_uri_list(&encoded);
        assert_eq!(decoded, paths);
    }
}
