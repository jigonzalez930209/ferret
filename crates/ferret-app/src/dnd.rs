//! Drag and drop: internal rows/cells, sidebar reordering, external OS file drops,
//! native outbound OS drags (Windows/macOS), and moving between Ferret windows
//! (including across Alt+Tab) through a shared folder in the configuration directory.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crisol::eframe;
use crisol::egui::{self, Color32, Context, CornerRadius, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use crisol::theme;
use crossbeam_channel::Receiver;
use ferret_core::usage_chart::{ArcSector, arc_polygon_points, hit_test_arc};
use ferret_core::worker::Waker;
use serde::{Deserialize, Serialize};

static NEXT_SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

const HEARTBEAT_INTERVAL: Duration = Duration::from_millis(200);
const STALE_ACTIVE_MS: u128 = 3_000;
const STALE_RELEASED_MS: u128 = 1_800;
const STALE_HANDOFF_MS: u128 = 20_000;
const SPRING_LOAD_SECS: f64 = 0.55;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragKind {
    Files,
    ReorderPinned,
    ReorderFavorite,
}

/// Payload carried by egui while a drag is in progress.
#[derive(Clone, Debug)]
pub struct DragItems {
    pub kind: DragKind,
    pub paths: Vec<PathBuf>,
}

/// What a drop target does with the dragged paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropAction {
    /// Move (or copy with a modifier held) the paths into this folder.
    MoveInto(PathBuf),
    /// Add the dragged items to Starred.
    Favorite,
    /// Add the dragged folders to the sidebar's pinned places.
    PinPlace,
    /// Move the dragged items to the trash.
    Trash,
    /// Gather the dragged items in the drawer.
    Gather,
    /// Add copies to this archive, in this folder of it.
    AddToArchive(PathBuf, String),
    /// Reorder a pinned sidebar folder before or after `target`.
    ReorderPinned { target: PathBuf, after: bool },
    /// Reorder a starred sidebar folder before or after `target`.
    ReorderFavorite { target: PathBuf, after: bool },
}

/// The hit region of a drop target.
#[derive(Clone, Copy, Debug)]
pub enum DropShape {
    /// Rectangular widget area (the target's `rect`).
    Rect,
    Circle {
        center: Pos2,
        radius: f32,
    },
    Arc {
        center: Pos2,
        sector: ArcSector,
    },
    /// Horizontal insertion bar for sidebar reordering.
    Line {
        y: f32,
    },
}

impl DropShape {
    fn contains(self, rect: Rect, point: Pos2) -> bool {
        match self {
            Self::Rect | Self::Line { .. } => rect.contains(point),
            Self::Circle { center, radius } => (point - center).length() <= radius,
            Self::Arc { center, sector } => hit_test_arc(point.x, point.y, center.x, center.y, &sector),
        }
    }
}

/// One place that accepts a drop this frame.
#[derive(Clone, Debug)]
pub struct DropTarget {
    pub rect: Rect,
    pub shape: DropShape,
    pub action: DropAction,
    pub priority: u8,
    pub radius: CornerRadius,
    pub label: String,
}

impl DropTarget {
    pub fn rect(rect: Rect, action: DropAction, priority: u8, radius: CornerRadius, label: impl Into<String>) -> Self {
        Self {
            rect,
            shape: DropShape::Rect,
            action,
            priority,
            radius,
            label: label.into(),
        }
    }

    pub fn circle(
        center: Pos2,
        circle_radius: f32,
        action: DropAction,
        priority: u8,
        label: impl Into<String>,
    ) -> Self {
        Self {
            rect: Rect::from_center_size(center, vec2(circle_radius * 2.0, circle_radius * 2.0)),
            shape: DropShape::Circle {
                center,
                radius: circle_radius,
            },
            action,
            priority,
            radius: CornerRadius::ZERO,
            label: label.into(),
        }
    }

    pub fn arc(center: Pos2, sector: ArcSector, action: DropAction, priority: u8, label: impl Into<String>) -> Self {
        let r = sector.outer_r;
        Self {
            rect: Rect::from_center_size(center, vec2(r * 2.0, r * 2.0)),
            shape: DropShape::Arc { center, sector },
            action,
            priority,
            radius: CornerRadius::ZERO,
            label: label.into(),
        }
    }

    pub fn insertion_line(hit_rect: Rect, y: f32, action: DropAction, priority: u8, label: impl Into<String>) -> Self {
        Self {
            rect: hit_rect,
            shape: DropShape::Line { y },
            action,
            priority,
            radius: CornerRadius::ZERO,
            label: label.into(),
        }
    }

    pub fn contains(&self, point: Pos2) -> bool {
        self.shape.contains(self.rect, point)
    }
}

pub const PRIORITY_BACKGROUND: u8 = 0;
pub const PRIORITY_HEADER: u8 = 8;
pub const PRIORITY_ITEM: u8 = 10;
pub const PRIORITY_CELL: u8 = 20;
pub const PRIORITY_INNER: u8 = 30;
/// The folders that open while dragging: over all the rest.
pub const PRIORITY_CASCADE: u8 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragOrigin {
    Local,
    Remote,
    ExternalHover,
}

#[derive(Clone, Debug)]
pub struct ActiveDrag {
    pub kind: DragKind,
    pub paths: Vec<PathBuf>,
    pub pointer: Option<Pos2>,
    pub origin: DragOrigin,
    pub remote_id: Option<String>,
    pub copy: bool,
}

#[derive(Clone, Debug)]
pub struct PendingExternal {
    pub paths: Vec<PathBuf>,
    pub copy: bool,
    pub pointer: Option<Pos2>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletedDrop {
    pub action: DropAction,
    pub paths: Vec<PathBuf>,
    pub copy: bool,
}

/// Result of checking which dragged paths can go into a folder.
#[derive(Clone, Debug, Default)]
pub struct MovePlan {
    pub accepted: Vec<PathBuf>,
    pub same_place: bool,
    pub into_self: bool,
    pub missing_dest: bool,
    pub missing_source: bool,
}

fn normalize(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn is_real_dir(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

/// Validates and filters `paths` for putting them into `dest`: no duplicates, no
/// existing children of a selected folder, no folder into itself or a descendant, and
/// nothing already directly in `dest`.
pub fn plan_move(paths: &[PathBuf], dest: &Path) -> MovePlan {
    // It is asked in each picture while something is dragged.
    let nothing = || MovePlan {
        missing_dest: true,
        ..Default::default()
    };
    if !ferret_core::reach::is_dir(dest) {
        return nothing();
    }
    let (paths, dest) = (paths.to_vec(), dest.to_path_buf());
    ferret_core::worker::soon(move || plan_on_disk(&paths, &dest)).unwrap_or_else(nothing)
}

fn plan_on_disk(paths: &[PathBuf], dest: &Path) -> MovePlan {
    let mut plan = MovePlan::default();
    if !dest.is_dir() {
        plan.missing_dest = true;
        return plan;
    }
    let dest_norm = normalize(dest);
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut accepted_norm: Vec<PathBuf> = Vec::new();
    for path in paths {
        if path.as_os_str().is_empty() {
            continue;
        }
        if fs::symlink_metadata(path).is_err() {
            plan.missing_source = true;
            continue;
        }
        let norm = normalize(path);
        if !seen.insert(norm.clone()) {
            continue;
        }
        if is_real_dir(path) && (dest_norm == norm || dest_norm.starts_with(&norm)) {
            plan.into_self = true;
            continue;
        }
        if norm == dest_norm || norm.parent() == Some(dest_norm.as_path()) {
            plan.same_place = true;
            continue;
        }
        if accepted_norm.iter().any(|a| norm.starts_with(a)) {
            continue;
        }
        let mut i = 0;
        while i < accepted_norm.len() {
            if accepted_norm[i].starts_with(&norm) {
                accepted_norm.remove(i);
                plan.accepted.remove(i);
            } else {
                i += 1;
            }
        }
        plan.accepted.push(path.clone());
        accepted_norm.push(norm);
    }
    plan
}

/// Whether `action` accepts `paths` for `DragKind::Files`.
pub fn action_accepts(action: &DropAction, paths: &[PathBuf]) -> bool {
    action_accepts_kind(DragKind::Files, action, paths)
}

/// Whether `action` accepts `paths` for the given `DragKind`.
pub fn action_accepts_kind(kind: DragKind, action: &DropAction, paths: &[PathBuf]) -> bool {
    match kind {
        DragKind::ReorderPinned => match action {
            DropAction::ReorderPinned { target, .. } => paths.first().is_some_and(|p| p != target),
            _ => false,
        },
        DragKind::ReorderFavorite => match action {
            DropAction::ReorderFavorite { target, .. } => paths.first().is_some_and(|p| p != target),
            _ => false,
        },
        DragKind::Files => {
            if matches!(
                action,
                DropAction::ReorderPinned { .. } | DropAction::ReorderFavorite { .. }
            ) {
                return false;
            }
            if paths.is_empty() {
                // OS external hover may not expose file paths until the drop happens.
                return true;
            }
            match action {
                DropAction::MoveInto(dest) => {
                    use ferret_core::net_client::split;
                    let from_server = paths.first().is_some_and(|p| split(p).is_some());
                    if split(dest).is_some() {
                        return !from_server && paths.iter().any(|p| ferret_core::reach::exists(p));
                    }
                    if from_server {
                        return ferret_core::reach::is_dir(dest);
                    }
                    !plan_move(paths, dest).accepted.is_empty()
                        || ferret_core::reach::is_dir(dest)
                            && paths.first().is_some_and(|p| crate::tab::split_archive(p).is_some())
                }
                DropAction::AddToArchive(archive, _) => {
                    paths.iter().any(|p| p != archive && ferret_core::reach::exists(p))
                }
                DropAction::Favorite | DropAction::Trash | DropAction::Gather => {
                    paths.iter().any(|p| ferret_core::reach::exists(p))
                }
                DropAction::PinPlace => paths.iter().any(|p| ferret_core::reach::is_dir(p)),
                DropAction::ReorderPinned { .. } | DropAction::ReorderFavorite { .. } => false,
            }
        }
    }
}

/// Cross-window drag session stored as JSON in `<config_dir>/dnd/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusSession {
    pub id: String,
    pub pid: u32,
    pub paths: Vec<PathBuf>,
    pub copy: bool,
    pub updated_ms: u128,
    pub released: bool,
    #[serde(default)]
    pub handoff: bool,
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn session_file_path(bus_dir: &Path, id: &str) -> PathBuf {
    bus_dir.join(format!("drag-{id}.json"))
}

fn write_bus_session(bus_dir: &Path, session: &BusSession) {
    if fs::create_dir_all(bus_dir).is_err() {
        return;
    }
    let Ok(json) = serde_json::to_vec(session) else {
        return;
    };
    let final_path = session_file_path(bus_dir, &session.id);
    let tmp_path = bus_dir.join(format!(".tmp-{}-{}", std::process::id(), session.id));
    if fs::write(&tmp_path, &json).is_ok() {
        if fs::rename(&tmp_path, &final_path).is_err() {
            let _ = fs::remove_file(&tmp_path);
            let _ = fs::write(&final_path, &json);
        }
    } else {
        let _ = fs::write(&final_path, &json);
    }
}

fn remove_bus_session(bus_dir: &Path, id: &str) -> bool {
    fs::remove_file(session_file_path(bus_dir, id)).is_ok()
}

fn read_remote_session(bus_dir: &Path, own_pid: u32) -> Option<BusSession> {
    let entries = fs::read_dir(bus_dir).ok()?;
    let now = now_ms();
    let mut best: Option<BusSession> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with("drag-") || !name.ends_with(".json") {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(session) = serde_json::from_slice::<BusSession>(&bytes) else {
            let _ = fs::remove_file(&path);
            continue;
        };
        let age = now.saturating_sub(session.updated_ms);
        let stale = if session.handoff {
            age > STALE_HANDOFF_MS
        } else if session.released {
            age > STALE_RELEASED_MS
        } else {
            age > STALE_ACTIVE_MS
        };
        if stale {
            let _ = fs::remove_file(&path);
            continue;
        }
        if session.pid == own_pid {
            continue;
        }
        if best.as_ref().is_none_or(|b| session.updated_ms > b.updated_ms) {
            best = Some(session);
        }
    }
    best
}

fn watch_bus(bus_dir: Option<PathBuf>, enabled: bool, waker: Waker) -> Receiver<Option<BusSession>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    if !enabled {
        return rx;
    }
    let Some(dir) = bus_dir else {
        return rx;
    };
    let own_pid = std::process::id();
    let spawned = std::thread::Builder::new()
        .name("ferret-dnd-bus".into())
        .spawn(move || {
            let mut last: Option<BusSession> = None;
            loop {
                std::thread::sleep(Duration::from_millis(120));
                let current = read_remote_session(&dir, own_pid);
                if current != last {
                    last = current.clone();
                    match tx.try_send(current) {
                        Ok(()) => waker(),
                        Err(crossbeam_channel::TrySendError::Full(_)) => {}
                        Err(crossbeam_channel::TrySendError::Disconnected(_)) => break,
                    }
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("dnd bus watcher not started: {e}");
    }
    rx
}

pub struct DndState {
    /// This drag is of the right button.
    pub(crate) asks: bool,
    targets: Vec<DropTarget>,
    pub active: Option<ActiveDrag>,
    local_session_id: Option<String>,
    local_paths: Vec<PathBuf>,
    local_copy: bool,
    last_heartbeat: Option<Instant>,
    handoff_session: Option<BusSession>,
    native_drag_paths: Option<Vec<PathBuf>>,
    /// Files were taken to another program, and the button was let go there.
    let_go: bool,
    /// The window is a real one.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    native: bool,
    pub pending_external: Option<PendingExternal>,
    pub remote_session: Option<BusSession>,
    remote_rx: Receiver<Option<BusSession>>,
    bus_dir: Option<PathBuf>,
    tab_hover: Option<(usize, f64)>,
    pub(crate) cascade: crate::cascade::Cascade,
}

impl DndState {
    pub fn new(bus_dir: Option<PathBuf>, watch_enabled: bool, waker: Waker) -> Self {
        let remote_rx = watch_bus(bus_dir.clone(), watch_enabled, waker);
        Self {
            asks: false,
            targets: Vec::new(),
            active: None,
            local_session_id: None,
            local_paths: Vec::new(),
            local_copy: false,
            last_heartbeat: None,
            handoff_session: None,
            native_drag_paths: None,
            let_go: false,
            native: watch_enabled,
            pending_external: None,
            remote_session: None,
            remote_rx,
            bus_dir,
            tab_hover: None,
            cascade: Default::default(),
        }
    }

    /// Windows and Wayland do not tell the window that the button was let go over another program.
    /// Without this egui goes on as if it was held, and the next drag does not begin.
    pub fn tell_let_go(&mut self, input: &mut egui::RawInput) {
        if !std::mem::take(&mut self.let_go) {
            return;
        }
        let released = egui::Event::PointerButton {
            // Over nothing of the window.
            pos: pos2(-1.0, -1.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        };
        // Before what has come after it.
        input.events.splice(0..0, [released, egui::Event::PointerGone]);
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn drag_kind(&self) -> Option<DragKind> {
        self.active.as_ref().map(|a| a.kind)
    }

    pub fn is_dragging_folder(&self) -> bool {
        let Some(active) = &self.active else {
            return false;
        };
        if active.kind != DragKind::Files {
            return false;
        }
        if active.origin == DragOrigin::ExternalHover && active.paths.is_empty() {
            return true;
        }
        active.paths.iter().any(|p| is_real_dir(p))
    }

    pub fn poll_remote(&mut self) {
        while let Ok(session) = self.remote_rx.try_recv() {
            self.remote_session = session;
        }
    }

    /// Synchronous bus poll for headless tests or single-threaded environments.
    pub fn poll_bus_sync(&mut self, own_pid: u32) {
        if let Some(dir) = &self.bus_dir {
            self.remote_session = read_remote_session(dir, own_pid);
        }
    }

    /// A drag with the right button, which asks at its end. It stays in this window: the system
    /// and the other windows only know those of the left one.
    pub fn start_asking(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.asks = true;
        let kind = DragKind::Files;
        egui::DragAndDrop::set_payload(ctx, DragItems { kind, paths });
    }

    pub fn start_local(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.asks = false;
        let copy = copy_modifier_held(ctx);
        // Not in tests, that do not have the pointer.
        #[cfg(target_os = "linux")]
        if self.native {
            let canonical: Vec<PathBuf> = ferret_core::reach::real(&paths);
            if !canonical.is_empty() {
                crate::file_clipboard::prepare_x11(&canonical);
            }
        }
        egui::DragAndDrop::set_payload(
            ctx,
            DragItems {
                kind: DragKind::Files,
                paths: paths.clone(),
            },
        );
        let seq = NEXT_SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
        let id = format!("{}-{seq}", std::process::id());
        self.local_session_id = Some(id.clone());
        self.local_paths = paths.clone();
        self.local_copy = copy;
        self.last_heartbeat = Some(Instant::now());
        self.handoff_session = None;
        if let Some(dir) = &self.bus_dir {
            write_bus_session(
                dir,
                &BusSession {
                    id,
                    pid: std::process::id(),
                    paths,
                    copy,
                    updated_ms: now_ms(),
                    released: false,
                    handoff: false,
                },
            );
        }
    }

    pub fn start_reorder_pinned(&mut self, ctx: &Context, path: PathBuf) {
        egui::DragAndDrop::set_payload(
            ctx,
            DragItems {
                kind: DragKind::ReorderPinned,
                paths: vec![path],
            },
        );
    }

    pub fn start_reorder_favorite(&mut self, ctx: &Context, path: PathBuf) {
        egui::DragAndDrop::set_payload(
            ctx,
            DragItems {
                kind: DragKind::ReorderFavorite,
                paths: vec![path],
            },
        );
    }

    pub fn register_rect(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        action: DropAction,
        priority: u8,
        radius: CornerRadius,
        label: impl Into<String>,
    ) {
        let clipped = rect.intersect(ui.clip_rect());
        if clipped.width() > 0.5 && clipped.height() > 0.5 {
            self.targets
                .push(DropTarget::rect(clipped, action, priority, radius, label));
        }
    }

    pub fn register_target(&mut self, target: DropTarget) {
        self.targets.push(target);
    }

    pub fn begin_frame(&mut self, ctx: &Context) {
        self.targets.clear();
        self.asks &= egui::DragAndDrop::has_payload_of_type::<DragItems>(ctx);
        if log::log_enabled!(log::Level::Debug) {
            let dragged = egui::DragAndDrop::has_payload_of_type::<DragItems>(ctx);
            // Which part of the window egui thinks is held: of a drag that does not begin.
            let held = ctx.dragged_id();
            let handed = self.handoff_session.is_some();
            ctx.input(|i| {
                let told = |e: &&egui::Event| {
                    matches!(
                        e,
                        egui::Event::PointerButton { .. } | egui::Event::PointerGone | egui::Event::WindowFocused(_)
                    )
                };
                let events: Vec<_> = i.events.iter().filter(told).collect();
                if !events.is_empty() || i.pointer.any_down() {
                    let (at, from) = (i.pointer.latest_pos(), i.pointer.press_origin());
                    log::debug!("{:.2}: {events:?}, at {at:?} from {from:?}, dragged {dragged}, held {held:?}, focused {}, handed {handed}", i.time, i.raw.focused);
                }
            });
        }
        let (hovered_files, dropped_files, pointer, copy, focused) = ctx.input(|i| {
            let pointer = i.pointer.hover_pos().or_else(|| i.pointer.latest_pos());
            let copy = if cfg!(target_os = "macos") {
                i.modifiers.alt
            } else {
                i.modifiers.ctrl
            };
            let focus_lost_event = i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false)));
            let focused = !focus_lost_event && i.raw.focused && i.viewport().focused.unwrap_or(true);
            (
                i.raw.hovered_files.clone(),
                i.raw.dropped_files.clone(),
                pointer,
                copy,
                focused,
            )
        });

        let has_drop = !dropped_files.is_empty();
        if has_drop {
            self.native_drag_paths = None;
            let paths: Vec<PathBuf> = dropped_files.into_iter().map(|f| f.path().to_path_buf()).collect();
            if !paths.is_empty() {
                self.pending_external = Some(PendingExternal { paths, copy, pointer });
            }
        }
        if hovered_files.is_empty() && !has_drop && ctx.input(|i| i.pointer.primary_pressed()) {
            self.native_drag_paths = None;
        }

        // If we already handed off a drag on Alt+Tab, watch for the implicit pointer-grab
        // release on this source window and forward it as `released = true` to the bus.
        if let Some(mut session) = self.handoff_session.take() {
            let still_exists = self
                .bus_dir
                .as_deref()
                .is_some_and(|dir| session_file_path(dir, &session.id).is_file());
            if still_exists && now_ms().saturating_sub(session.updated_ms) <= STALE_HANDOFF_MS {
                if ctx.input(|i| i.pointer.any_released()) {
                    session.released = true;
                    session.updated_ms = now_ms();
                    if let Some(dir) = &self.bus_dir {
                        write_bus_session(dir, &session);
                    }
                } else {
                    self.handoff_session = Some(session);
                }
            }
        }

        if let Some(payload) = egui::DragAndDrop::payload::<DragItems>(ctx) {
            if payload.kind == DragKind::Files && !focused && self.asks {
                egui::DragAndDrop::clear_payload(ctx);
                self.active = None;
                return;
            }
            if payload.kind == DragKind::Files && !focused {
                // Window lost focus (e.g. Alt+Tab): hand off to the cross-window bus.
                self.handoff_local_to_bus(ctx, payload.paths.clone(), copy);
                self.active = None;
                return;
            }
            self.active = Some(ActiveDrag {
                kind: payload.kind,
                paths: payload.paths.clone(),
                pointer,
                origin: DragOrigin::Local,
                remote_id: None,
                copy,
            });
            if payload.kind == DragKind::Files {
                self.local_paths = payload.paths.clone();
                self.local_copy = copy;
                if let (Some(dir), Some(id)) = (&self.bus_dir, &self.local_session_id)
                    && self.last_heartbeat.is_none_or(|t| t.elapsed() >= HEARTBEAT_INTERVAL)
                {
                    self.last_heartbeat = Some(Instant::now());
                    write_bus_session(
                        dir,
                        &BusSession {
                            id: id.clone(),
                            pid: std::process::id(),
                            paths: payload.paths.clone(),
                            copy,
                            updated_ms: now_ms(),
                            released: false,
                            handoff: false,
                        },
                    );
                }
            }
            ctx.request_repaint_after(Duration::from_millis(120));
        } else if let Some(id) = self.local_session_id.take() {
            // Payload disappeared without finish_frame taking it (e.g. focus loss cleared it).
            if !focused && !self.local_paths.is_empty() {
                if let Some(dir) = &self.bus_dir {
                    let session = BusSession {
                        id,
                        pid: std::process::id(),
                        paths: std::mem::take(&mut self.local_paths),
                        copy: self.local_copy,
                        updated_ms: now_ms(),
                        released: false,
                        handoff: true,
                    };
                    write_bus_session(dir, &session);
                    self.handoff_session = Some(session);
                }
            } else if let Some(dir) = &self.bus_dir {
                remove_bus_session(dir, &id);
            }
            self.local_paths.clear();
            self.last_heartbeat = None;
            self.active = None;
        } else if !hovered_files.is_empty() {
            let mut paths: Vec<PathBuf> = hovered_files
                .into_iter()
                .filter_map(|f| f.path.filter(|p| !p.as_os_str().is_empty()))
                .collect();
            if paths.is_empty()
                && let Some(local) = &self.native_drag_paths
            {
                paths = local.clone();
            }
            self.active = Some(ActiveDrag {
                kind: DragKind::Files,
                paths,
                pointer,
                origin: DragOrigin::ExternalHover,
                remote_id: None,
                copy,
            });
        } else if let Some(remote) = &self.remote_session {
            let inside = pointer.is_some_and(|p| ctx.content_rect().contains(p));
            if inside || remote.released || remote.handoff {
                self.active = Some(ActiveDrag {
                    kind: DragKind::Files,
                    paths: remote.paths.clone(),
                    pointer,
                    origin: DragOrigin::Remote,
                    remote_id: Some(remote.id.clone()),
                    copy: remote.copy || copy,
                });
            } else {
                self.active = None;
            }
        } else {
            self.active = None;
            self.tab_hover = None;
        }
    }

    fn handoff_local_to_bus(&mut self, ctx: &Context, paths: Vec<PathBuf>, copy: bool) {
        if let (Some(dir), Some(id)) = (&self.bus_dir, self.local_session_id.take()) {
            let session = BusSession {
                id,
                pid: std::process::id(),
                paths,
                copy,
                updated_ms: now_ms(),
                released: false,
                handoff: true,
            };
            write_bus_session(dir, &session);
            self.handoff_session = Some(session);
        }
        self.local_paths.clear();
        self.last_heartbeat = None;
        let _ = egui::DragAndDrop::take_payload::<DragItems>(ctx);
    }

    pub fn check_tab_spring_load(&mut self, tab_index: usize, rect: Rect, now: f64) -> bool {
        if self.active.as_ref().is_none_or(|a| a.kind != DragKind::Files) {
            return false;
        }
        let Some(pointer) = self.active.as_ref().and_then(|a| a.pointer) else {
            return false;
        };
        if !rect.contains(pointer) {
            if self.tab_hover.is_some_and(|(idx, _)| idx == tab_index) {
                self.tab_hover = None;
            }
            return false;
        }
        match self.tab_hover {
            Some((idx, started)) if idx == tab_index => {
                if now - started >= SPRING_LOAD_SECS {
                    self.tab_hover = None;
                    return true;
                }
            }
            _ => {
                self.tab_hover = Some((tab_index, now));
            }
        }
        false
    }

    /// The folders opened by holding files over them.
    pub fn open_folders(&self) -> Vec<&Path> {
        self.cascade.open()
    }

    /// Where the open lists show a folder.
    pub fn place_of(&self, folder: &Path) -> Option<Pos2> {
        self.cascade.place_of(folder)
    }

    /// Opens the folders below the pointer while files are dragged. Before `finish_frame`.
    pub(crate) fn cascade(
        &mut self,
        ctx: &Context,
        icons: &mut crisol::Icons,
        light: bool,
        wait_ms: u16,
        waker: &Waker,
    ) {
        // Let go: it still says where, and then it closes.
        let dropped = self.pending_external.as_ref().map(|e| (e.pointer, e.paths.clone()));
        let drag = dropped.clone().or_else(|| {
            let active = self.active.as_ref().filter(|a| a.kind == DragKind::Files)?;
            Some((active.pointer, active.paths.clone()))
        });
        let Some((Some(pointer), paths)) = drag.filter(|_| wait_ms > 0) else {
            self.cascade.close();
            return;
        };
        let below = self
            .pick_target(DragKind::Files, pointer, &paths)
            .filter(|t| t.priority >= PRIORITY_HEADER && matches!(t.shape, DropShape::Rect))
            .and_then(|t| match &t.action {
                DropAction::MoveInto(dir) if ferret_core::net_client::split(dir).is_none() => {
                    Some((dir.clone(), t.rect))
                }
                _ => None,
            });
        let wait = f64::from(wait_ms) / 1000.0;
        self.cascade.follow(ctx, pointer, below, &paths, wait, waker);
        self.targets
            .extend(self.cascade.show(ctx, icons, light, pointer, &paths));
        if dropped.is_some() {
            self.cascade.close();
        }
    }

    fn pick_target(&self, kind: DragKind, pointer: Pos2, paths: &[PathBuf]) -> Option<&DropTarget> {
        let mut best: Option<&DropTarget> = None;
        for target in &self.targets {
            if target.contains(pointer)
                && action_accepts_kind(kind, &target.action, paths)
                && best.is_none_or(|b| target.priority >= b.priority)
            {
                best = Some(target);
            }
        }
        best
    }

    pub fn finish_frame(
        &mut self,
        ctx: &Context,
        frame: Option<&eframe::Frame>,
        current_dir: Option<PathBuf>,
    ) -> Option<CompletedDrop> {
        if let Some(ext) = self.pending_external.take() {
            let target_action = ext
                .pointer
                .and_then(|p| self.pick_target(DragKind::Files, p, &ext.paths))
                .map(|t| t.action.clone())
                .or_else(|| current_dir.clone().map(DropAction::MoveInto));
            self.active = None;
            if let Some(action) = target_action {
                return Some(CompletedDrop {
                    action,
                    paths: ext.paths,
                    copy: ext.copy,
                });
            }
        }

        // Hand off to native OS drag when the pointer leaves the window
        // or the OS window-switch modifier is pressed during a file drag.
        #[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
        if let Some(payload) = egui::DragAndDrop::payload::<DragItems>(ctx)
            && payload.kind == DragKind::Files
            && !self.asks
        {
            let inner_rect = ctx.content_rect().shrink(2.0);
            let (outside, switch_mod) = ctx.input(|i| {
                let p = i.pointer.hover_pos().or_else(|| i.pointer.latest_pos());
                let outside = p.is_some_and(|pos| !inner_rect.contains(pos));
                let switch_mod = if cfg!(target_os = "macos") {
                    i.modifiers.command
                } else {
                    i.modifiers.alt
                };
                (outside, switch_mod)
            });
            if outside || switch_mod {
                let copy = copy_modifier_held(ctx);
                let started = {
                    #[cfg(target_os = "linux")]
                    {
                        let _ = frame;
                        let canonical: Vec<PathBuf> = ferret_core::reach::real(&payload.paths);
                        let icon = render_drag_badge(ctx, &payload.paths);
                        let start = || {
                            if canonical.is_empty() {
                                return false;
                            }
                            if winit::platform::wayland::has_clipboard() {
                                winit::platform::wayland::start_file_drag(canonical, copy, icon)
                            } else {
                                self.native && crate::file_clipboard::drag_x11(icon.as_ref())
                            }
                        };
                        if start() {
                            self.native_drag_paths = Some(payload.paths.clone());
                            true
                        } else {
                            false
                        }
                    }
                    #[cfg(any(target_os = "windows", target_os = "macos"))]
                    {
                        let _ = copy;
                        frame.is_some_and(|f| start_native_outbound_drag(f, &payload.paths))
                    }
                };
                if started {
                    // From here the system has the mouse. X11 does tell it.
                    #[cfg(target_os = "windows")]
                    let untold = true;
                    #[cfg(target_os = "macos")]
                    let untold = false;
                    #[cfg(target_os = "linux")]
                    let untold = winit::platform::wayland::has_clipboard();
                    self.let_go = untold;
                    ctx.request_repaint();
                    let _ = egui::DragAndDrop::take_payload::<DragItems>(ctx);
                    if let (Some(dir), Some(id)) = (&self.bus_dir, self.local_session_id.take()) {
                        remove_bus_session(dir, &id);
                    }
                    self.local_paths.clear();
                    self.last_heartbeat = None;
                    self.active = None;
                    return None;
                }
            }
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        let _ = frame;

        let released = ctx.input(|i| i.pointer.any_released());
        #[cfg(target_os = "linux")]
        if self.native && (released || !egui::DragAndDrop::has_any_payload(ctx)) {
            crate::file_clipboard::forget_x11();
        }
        if egui::DragAndDrop::has_any_payload(ctx) && released {
            if let Some(payload) = egui::DragAndDrop::take_payload::<DragItems>(ctx) {
                let copy = copy_modifier_held(ctx);
                let pointer = ctx.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()));
                let target = pointer
                    .filter(|p| ctx.content_rect().contains(*p))
                    .and_then(|p| self.pick_target(payload.kind, p, &payload.paths))
                    .map(|t| t.action.clone());

                let session_id = self.local_session_id.take();
                self.local_paths.clear();
                self.last_heartbeat = None;
                self.active = None;

                if let Some(action) = target {
                    if let (Some(dir), Some(id)) = (&self.bus_dir, &session_id) {
                        remove_bus_session(dir, id);
                    }
                    return Some(CompletedDrop {
                        action,
                        paths: payload.paths.clone(),
                        copy,
                    });
                } else if payload.kind == DragKind::Files
                    && let (Some(dir), Some(id)) = (&self.bus_dir, &session_id)
                {
                    write_bus_session(
                        dir,
                        &BusSession {
                            id: id.clone(),
                            pid: std::process::id(),
                            paths: payload.paths.clone(),
                            copy,
                            updated_ms: now_ms(),
                            released: true,
                            handoff: false,
                        },
                    );
                }
            }
            return None;
        }

        if let Some(remote) = self.remote_session.clone() {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                if let Some(dir) = &self.bus_dir {
                    remove_bus_session(dir, &remote.id);
                }
                self.remote_session = None;
                self.active = None;
                return None;
            }
            let (pointer, clicked_or_released, focused) = ctx.input(|i| {
                let focus_lost = i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false)));
                (
                    i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()),
                    i.pointer.primary_released() || i.pointer.primary_clicked(),
                    !focus_lost && i.raw.focused && i.viewport().focused.unwrap_or(true),
                )
            });
            let inside = pointer.is_some_and(|p| ctx.content_rect().contains(p));
            let eligible = inside || (focused && remote.released);
            let ready = remote.released || (remote.handoff && clicked_or_released);
            if eligible && ready {
                let target = if inside {
                    pointer
                        .and_then(|p| self.pick_target(DragKind::Files, p, &remote.paths))
                        .map(|t| t.action.clone())
                        .or_else(|| current_dir.map(DropAction::MoveInto))
                } else {
                    current_dir.map(DropAction::MoveInto)
                };
                if let Some(action) = target {
                    let claimed = self
                        .bus_dir
                        .as_deref()
                        .is_none_or(|dir| remove_bus_session(dir, &remote.id));
                    self.remote_session = None;
                    self.active = None;
                    if claimed {
                        return Some(CompletedDrop {
                            action,
                            paths: remote.paths,
                            copy: remote.copy || copy_modifier_held(ctx),
                        });
                    }
                }
            }
        }

        if let Some(drag) = &self.active {
            if let Some(pointer) = drag.pointer {
                let hovered = self.pick_target(drag.kind, pointer, &drag.paths).cloned();
                if let Some(target) = hovered.as_ref().filter(|t| t.priority < PRIORITY_CASCADE) {
                    paint_target_highlight(ctx, target);
                }
                paint_drag_badge(ctx, pointer, drag, hovered.as_ref());
            }
            if drag.origin != DragOrigin::ExternalHover {
                ctx.set_cursor_icon(if drag.copy {
                    egui::CursorIcon::Copy
                } else {
                    egui::CursorIcon::Grabbing
                });
            }
        }

        None
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn start_native_outbound_drag(frame: &eframe::Frame, paths: &[PathBuf]) -> bool {
    let canonical: Vec<PathBuf> = ferret_core::reach::real(paths);
    if canonical.is_empty() {
        return false;
    }
    let icon_bytes = include_bytes!("../../../assets/icon-256.png").to_vec();
    let res = drag::start_drag(
        frame,
        drag::DragItem::Files(canonical),
        drag::Image::Raw(icon_bytes),
        |_, _| {},
        drag::Options::default(),
    );
    log::debug!("native outbound drag: {res:?}");
    res.is_ok()
}

fn copy_modifier_held(ctx: &Context) -> bool {
    ctx.input(|i| {
        if cfg!(target_os = "macos") {
            i.modifiers.alt
        } else {
            i.modifiers.ctrl
        }
    })
}

fn paint_target_highlight(ctx: &Context, target: &DropTarget) {
    let t = theme::current(ctx);
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, egui::Id::unique("ferret-dnd-target")));
    let fill = t.accent.gamma_multiply(0.16);
    let stroke = Stroke::new(2.0, t.accent);
    match target.shape {
        DropShape::Rect => {
            painter.rect(target.rect, target.radius, fill, stroke, StrokeKind::Inside);
        }
        DropShape::Circle { center, radius } => {
            painter.circle(center, radius, fill, stroke);
        }
        DropShape::Arc { center, sector } => {
            let pts: Vec<Pos2> = arc_polygon_points(center.x, center.y, &sector, 0.08)
                .into_iter()
                .map(|[x, y]| pos2(x, y))
                .collect();
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        DropShape::Line { y } => {
            let left = target.rect.left() + 8.0;
            let right = target.rect.right() - 8.0;
            painter.line_segment([pos2(left, y), pos2(right, y)], Stroke::new(2.5, t.accent));
            painter.circle_filled(pos2(left, y), 3.0, t.accent);
            painter.circle_filled(pos2(right, y), 3.0, t.accent);
        }
    }
}

fn paint_drag_badge(ctx: &Context, pointer: Pos2, drag: &ActiveDrag, target: Option<&DropTarget>) {
    let t = theme::current(ctx);
    let item_text = match drag.paths.as_slice() {
        [] => tr("External items").to_owned(),
        [one] => one
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| one.display().to_string()),
        many => trf!("{n} items", n = many.len()),
    };
    let action_text = target.map(|tgt| match &tgt.action {
        DropAction::MoveInto(dest) => {
            // To and from a server it is always a copy.
            let server = |p: &Path| ferret_core::net_client::split(p).is_some();
            if drag.copy || server(dest) || drag.paths.first().is_some_and(|p| server(p)) {
                trf!("Copy to {what}", what = tgt.label)
            } else {
                trf!("Move to {what}", what = tgt.label)
            }
        }
        DropAction::Favorite => tr("Add to Starred").to_owned(),
        DropAction::AddToArchive(..) => tr("Add to the archive").to_owned(),
        DropAction::PinPlace => tr("Pin to Sidebar").to_owned(),
        DropAction::Trash => tr("Move to Trash").to_owned(),
        DropAction::Gather => tr("Gather in the drawer").to_owned(),
        DropAction::ReorderPinned { after, .. } | DropAction::ReorderFavorite { after, .. } => {
            if *after {
                trf!("Place after {what}", what = tgt.label)
            } else {
                trf!("Place before {what}", what = tgt.label)
            }
        }
    });
    let label = match action_text {
        Some(act) => format!("{item_text}  ·  {act}"),
        None if drag.origin == DragOrigin::Remote => {
            trf!(
                "{item_text}  ·  Click or release to drop (Esc to cancel)",
                item_text = item_text
            )
        }
        None => item_text,
    };

    let font = crate::fonts::proportional(ctx, 12.0);
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, egui::Id::unique("ferret-dnd-badge")));
    let galley = painter.layout_no_wrap(label, font, t.text);
    let pad = vec2(10.0, 6.0);
    let pos = pointer + vec2(14.0, 16.0);
    let rect = Rect::from_min_size(pos, galley.size() + pad * 2.0);
    painter.rect(
        rect,
        CornerRadius::same(6),
        t.surface_raised,
        Stroke::new(1.0, if target.is_some() { t.accent } else { t.border }),
        StrokeKind::Outside,
    );
    painter.galley(rect.min + pad, galley, Color32::WHITE);
}

#[cfg(target_os = "linux")]
fn render_drag_badge(ctx: &Context, paths: &[PathBuf]) -> Option<winit::platform::wayland::DragIcon> {
    if paths.is_empty() {
        return None;
    }
    let raw_label = match paths {
        [one] => one
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| one.display().to_string()),
        many => trf!("{n} items", n = many.len()),
    };
    let label = if raw_label.chars().count() > 40 {
        let mut s: String = raw_label.chars().take(37).collect();
        s.push_str("...");
        s
    } else {
        raw_label
    };

    let t = theme::current(ctx);
    let font = crate::fonts::proportional(ctx, 12.0);
    let ppp = ctx.pixels_per_point().max(1.0);
    let scale = ppp.round().clamp(1.0, 4.0) as i32;

    let (galley, atlas) = ctx.fonts_mut(|fonts| {
        let galley = fonts.layout_no_wrap(label, font, t.text);
        let atlas = fonts.image();
        (galley, atlas)
    });

    let offset_x_pt = 12.0_f32;
    let offset_y_pt = 14.0_f32;
    let pad_x_pt = 10.0_f32;
    let pad_y_pt = 6.0_f32;
    let pill_w_pt = galley.size().x + pad_x_pt * 2.0;
    let pill_h_pt = galley.size().y + pad_y_pt * 2.0;
    let total_w_pt = offset_x_pt + pill_w_pt + 2.0;
    let total_h_pt = offset_y_pt + pill_h_pt + 2.0;

    let su = u32::try_from(scale).unwrap_or(1).max(1);
    let raw_w = (total_w_pt * ppp).ceil().max(1.0) as u32;
    let raw_h = (total_h_pt * ppp).ceil().max(1.0) as u32;
    let width = raw_w.div_ceil(su) * su;
    let height = raw_h.div_ceil(su) * su;

    let mut buf = vec![0u8; (width as usize) * (height as usize) * 4];

    // Draw rounded pill background + border in premultiplied BGRA (wl_shm::Format::Argb8888).
    let x0 = offset_x_pt * ppp;
    let y0 = offset_y_pt * ppp;
    let x1 = (offset_x_pt + pill_w_pt) * ppp;
    let y1 = (offset_y_pt + pill_h_pt) * ppp;
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let hw = (x1 - x0) * 0.5;
    let hh = (y1 - y0) * 0.5;
    let radius = (6.0 * ppp).min(hw).min(hh);
    let border = (1.0 * ppp).max(1.0);

    let min_px = (x0.floor() as i32 - 1).max(0) as u32;
    let max_px = (x1.ceil() as i32 + 1).min(width as i32).max(0) as u32;
    let min_py = (y0.floor() as i32 - 1).max(0) as u32;
    let max_py = (y1.ceil() as i32 + 1).min(height as i32).max(0) as u32;

    let fill_a = 242.0 / 255.0;
    let fill_r = f32::from(t.surface.r()) / 255.0;
    let fill_g = f32::from(t.surface.g()) / 255.0;
    let fill_b = f32::from(t.surface.b()) / 255.0;
    let brd_r = f32::from(t.accent.r()) / 255.0;
    let brd_g = f32::from(t.accent.g()) / 255.0;
    let brd_b = f32::from(t.accent.b()) / 255.0;

    for py in min_py..max_py {
        for px in min_px..max_px {
            let dx = ((px as f32 + 0.5) - cx).abs() - (hw - radius);
            let dy = ((py as f32 + 0.5) - cy).abs() - (hh - radius);
            let qx = dx.max(0.0);
            let qy = dy.max(0.0);
            let dist = (qx * qx + qy * qy).sqrt() + dx.max(dy).min(0.0) - radius;
            let outer_cov = (0.5 - dist).clamp(0.0, 1.0);
            if outer_cov <= 0.0 {
                continue;
            }
            let inner_t = (-dist / border).clamp(0.0, 1.0);
            let (r, g, b, a) = if dist > -border {
                // Blend border (accent) over fill (surface) near the inner edge.
                let brd_w = 1.0 - inner_t;
                let a = (brd_w + inner_t * fill_a) * outer_cov;
                let r = brd_r * brd_w + fill_r * inner_t * fill_a;
                let g = brd_g * brd_w + fill_g * inner_t * fill_a;
                let b = brd_b * brd_w + fill_b * inner_t * fill_a;
                (r * outer_cov, g * outer_cov, b * outer_cov, a)
            } else {
                let a = fill_a * outer_cov;
                (fill_r * a, fill_g * a, fill_b * a, a)
            };
            let idx = ((py as usize) * (width as usize) + (px as usize)) * 4;
            if let Some(dst) = buf.get_mut(idx..idx + 4) {
                dst[0] = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[1] = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[2] = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[3] = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }

    // Alpha-blend text glyphs from the egui font atlas onto the pill.
    let atlas_w = atlas.width();
    let txt_r = f32::from(t.text.r()) / 255.0;
    let txt_g = f32::from(t.text.g()) / 255.0;
    let txt_b = f32::from(t.text.b()) / 255.0;
    let txt_a = f32::from(t.text.a()) / 255.0;

    for row in &galley.rows {
        for glyph in &row.glyphs {
            if glyph.uv_rect.is_nothing() {
                continue;
            }
            let u0 = glyph.uv_rect.min[0] as usize;
            let v0 = glyph.uv_rect.min[1] as usize;
            let u1 = glyph.uv_rect.max[0] as usize;
            let v1 = glyph.uv_rect.max[1] as usize;
            let gw = u1.saturating_sub(u0);
            let gh = v1.saturating_sub(v0);
            let dst_x0 =
                ((offset_x_pt + pad_x_pt + row.pos.x + glyph.pos.x + glyph.uv_rect.offset.x) * ppp).round() as i32;
            let dst_y0 =
                ((offset_y_pt + pad_y_pt + row.pos.y + glyph.pos.y + glyph.uv_rect.offset.y) * ppp).round() as i32;

            for gy in 0..gh {
                let py = dst_y0 + gy as i32;
                if py < 0 || py >= height as i32 {
                    continue;
                }
                for gx in 0..gw {
                    let px = dst_x0 + gx as i32;
                    if px < 0 || px >= width as i32 {
                        continue;
                    }
                    let Some(src) = atlas.pixels().get((v0 + gy) * atlas_w + (u0 + gx)) else {
                        continue;
                    };
                    let sa = f32::from(src.a()) / 255.0;
                    if sa <= 0.0 {
                        continue;
                    }
                    let (sr, sg, sb, sa) = if glyph.is_color {
                        (
                            f32::from(src.r()) / 255.0,
                            f32::from(src.g()) / 255.0,
                            f32::from(src.b()) / 255.0,
                            sa,
                        )
                    } else {
                        let a = sa * txt_a;
                        (txt_r * a, txt_g * a, txt_b * a, a)
                    };
                    let idx = ((py as usize) * (width as usize) + (px as usize)) * 4;
                    if let Some(dst) = buf.get_mut(idx..idx + 4) {
                        let inv = 1.0 - sa;
                        let out_b = sb + (f32::from(dst[0]) / 255.0) * inv;
                        let out_g = sg + (f32::from(dst[1]) / 255.0) * inv;
                        let out_r = sr + (f32::from(dst[2]) / 255.0) * inv;
                        let out_a = sa + (f32::from(dst[3]) / 255.0) * inv;
                        dst[0] = (out_b.clamp(0.0, 1.0) * 255.0).round() as u8;
                        dst[1] = (out_g.clamp(0.0, 1.0) * 255.0).round() as u8;
                        dst[2] = (out_r.clamp(0.0, 1.0) * 255.0).round() as u8;
                        dst[3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                }
            }
        }
    }

    Some(winit::platform::wayland::DragIcon {
        width,
        height,
        scale,
        argb8888: buf,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_second_drag_begins_after_one_that_ended_in_another_program() {
        let mut dnd = DndState::new(None, false, Arc::new(|| {}));
        let ctx = Context::default();
        let button = |pressed| egui::Event::PointerButton {
            pos: pos2(20.0, 20.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let moved = |x| egui::Event::PointerMoved(pos2(x, 20.0));
        // How many times the row begins to be dragged.
        let drag = |dnd: &mut DndState| {
            let mut began = 0;
            for events in [
                vec![moved(20.0)],
                vec![button(true)],
                vec![moved(60.0)],
                vec![moved(90.0)],
            ] {
                let mut input = egui::RawInput {
                    events,
                    ..Default::default()
                };
                dnd.tell_let_go(&mut input);
                let mut output = ctx.run_ui(input, |ui| {
                    let row = Rect::from_min_size(Pos2::ZERO, egui::vec2(100.0, 40.0));
                    let row = ui.interact(row, egui::Id::unique("row"), egui::Sense::click_and_drag());
                    began += usize::from(row.drag_started());
                });
                output.textures_delta.clear();
            }
            began
        };
        assert_eq!(drag(&mut dnd), 1);
        dnd.let_go = true;
        assert_eq!(drag(&mut dnd), 1, "the second one");
        assert!(!dnd.let_go);
        assert_eq!(drag(&mut dnd), 0, "egui needs to be told");
    }

    /// The disk has a short time to answer, so that the window never waits. While something is
    /// dragged it is asked again in each picture: the tests ask again too.
    fn answered(paths: &[PathBuf], dest: &Path) -> MovePlan {
        for _ in 0..100 {
            let plan = plan_move(paths, dest);
            if !plan.missing_dest {
                return plan;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        plan_move(paths, dest)
    }

    #[test]
    fn plan_move_validates_and_deduplicates() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let src_dir = root.join("src");
        let sub_dir = src_dir.join("sub");
        let dest_dir = root.join("dest");
        let file_a = root.join("a.txt");
        let file_in_src = src_dir.join("inner.txt");
        let file_in_dest = dest_dir.join("already.txt");
        fs::create_dir_all(&sub_dir).unwrap();
        fs::create_dir_all(&dest_dir).unwrap();
        fs::write(&file_a, b"a").unwrap();
        fs::write(&file_in_src, b"inner").unwrap();
        fs::write(&file_in_dest, b"already").unwrap();

        let self_plan = answered(std::slice::from_ref(&src_dir), &src_dir);
        assert!(self_plan.into_self);
        assert!(self_plan.accepted.is_empty());

        let desc_plan = answered(std::slice::from_ref(&src_dir), &sub_dir);
        assert!(desc_plan.into_self);
        assert!(desc_plan.accepted.is_empty());

        let same_plan = answered(std::slice::from_ref(&file_in_dest), &dest_dir);
        assert!(same_plan.same_place);
        assert!(same_plan.accepted.is_empty());

        let plan = answered(
            &[
                file_in_src.clone(),
                src_dir.clone(),
                src_dir.clone(),
                file_a.clone(),
                root.join("missing.txt"),
            ],
            &dest_dir,
        );
        assert!(plan.missing_source);
        assert_eq!(plan.accepted, vec![src_dir, file_a]);
    }

    #[test]
    fn action_accepts_filters_pin_place_to_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("folder");
        let file = tmp.path().join("note.txt");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&file, b"hi").unwrap();

        assert!(!action_accepts(&DropAction::PinPlace, std::slice::from_ref(&file)));
        // Asked again, as while dragging: a busy computer may take longer than the window waits.
        assert!((0..100).any(|_| {
            action_accepts(&DropAction::PinPlace, std::slice::from_ref(&dir)) || {
                std::thread::sleep(std::time::Duration::from_millis(50));
                false
            }
        }));
        assert!(action_accepts(&DropAction::Favorite, std::slice::from_ref(&file)));
        assert!(action_accepts(&DropAction::Trash, std::slice::from_ref(&file)));
    }

    #[test]
    fn reorder_kind_is_isolated_from_file_drops() {
        let a = PathBuf::from("/tmp/a");
        let b = PathBuf::from("/tmp/b");
        let reorder_b = DropAction::ReorderPinned {
            target: b.clone(),
            after: false,
        };
        let reorder_a = DropAction::ReorderPinned {
            target: a.clone(),
            after: true,
        };
        assert!(action_accepts_kind(
            DragKind::ReorderPinned,
            &reorder_b,
            std::slice::from_ref(&a)
        ));
        assert!(!action_accepts_kind(
            DragKind::ReorderPinned,
            &reorder_a,
            std::slice::from_ref(&a)
        ));
        assert!(!action_accepts_kind(
            DragKind::ReorderPinned,
            &DropAction::MoveInto(b),
            std::slice::from_ref(&a)
        ));
        assert!(!action_accepts_kind(
            DragKind::Files,
            &reorder_b,
            std::slice::from_ref(&a)
        ));
    }

    #[test]
    fn cross_window_bus_write_poll_and_single_claim() {
        let tmp = tempfile::tempdir().unwrap();
        let bus_dir = tmp.path().join("dnd");
        let file = tmp.path().join("item.txt");
        fs::write(&file, b"data").unwrap();

        let session = BusSession {
            id: "100-1".into(),
            pid: 100,
            paths: vec![file],
            copy: false,
            updated_ms: now_ms(),
            released: false,
            handoff: true,
        };
        write_bus_session(&bus_dir, &session);

        let waker: Waker = Arc::new(|| {});
        let mut win_b = DndState::new(Some(bus_dir.clone()), false, waker);
        win_b.poll_bus_sync(200);
        let remote = win_b.remote_session.as_ref().expect("handoff session visible");
        assert_eq!(remote.id, "100-1");
        assert!(remote.handoff);

        assert!(remove_bus_session(&bus_dir, &remote.id));
        assert!(!remove_bus_session(&bus_dir, &remote.id));
    }
}
