//! Servers: the "Connect to Server" dialog and the Network Locations of My PC.
use ferret_core::i18n::tr;
use ferret_core::trf;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::button::Button;
use crisol::components::prelude::*;
use crisol::egui::{self, RichText};
use crisol::theme;
use ferret_core::devices::{self, GvfsDevice};
use ferret_core::net_client::{self as net, Login, NetError};
use ferret_core::remote::{self, Discovered, Mounted, Profile, Protocol};
use ferret_core::secrets;
use ferret_core::worker::{self, Job};

use crate::app::App;
use crate::commands::Command;
use crate::tab::Location;

pub enum RemoteMsg {
    /// A connection attempt ended: the address and its folder, or why not.
    Mounted(String, Result<PathBuf, String>),
    /// The same for a server that Ferret opens itself.
    Entered(Box<Profile>, String, Result<String, NetError>),
    /// The keyring did not take the password.
    NotKept(String),
    /// Nothing answers at its address.
    Absent(Box<Profile>),
    Unmounted(Result<(), String>),
    Discovered(Vec<Discovered>),
    Listed(Vec<Mounted>, Vec<GvfsDevice>),
}

/// The "Connect to Server" dialog.
#[derive(Default)]
pub struct ConnectDialog {
    pub profile: Profile,
    /// The saved profile being edited, if any.
    pub editing: Option<usize>,
    /// Typed or pasted address: fills the fields when it parses.
    pub address: String,
    pub password: String,
    pub save: bool,
    /// Keep the password in the system's keyring.
    pub keep_password: bool,
    pub error: Option<String>,
    /// The fingerprint of a server never seen before, to be accepted.
    pub unknown: Option<String>,
}

#[derive(Default)]
pub struct RemoteState {
    pub dialog: Option<ConnectDialog>,
    pub job: Option<Job<RemoteMsg>>,
    /// What is connecting, for the spinner.
    pub connecting: Option<String>,
    /// The folder to go back to after connecting again.
    return_to: Option<PathBuf>,
    /// The folder of SSH keys and known servers, when it is not the usual one (tests).
    pub ssh_folder: Option<PathBuf>,
    /// Open SFTP and FTP without the system even where it can.
    pub always_own: bool,
    pub mounted: Vec<Mounted>,
    /// The addresses of the saved servers that did not answer the last time.
    pub absent: std::collections::HashSet<String>,
    pub discovered: Vec<Discovered>,
    /// Phones, cameras and cloud drives.
    pub devices: Vec<GvfsDevice>,
    discover_job: Option<Job<RemoteMsg>>,
    list_job: Option<Job<RemoteMsg>>,
    last_refresh: Option<Instant>,
    last_list: Option<Instant>,
}

/// How long a server that failed has to answer, to know whether it is there.
const PROBE: Duration = Duration::from_secs(2);

impl App {
    /// Opens the dialog: empty, or on a saved profile to edit it.
    pub fn open_connect(&mut self, profile: Option<usize>) {
        let (p, editing) = match profile.and_then(|i| self.settings.remote_profiles.get(i).map(|p| (p.clone(), i))) {
            Some((p, i)) => (p, Some(i)),
            None => {
                let protocol = remote::protocols().first().copied().unwrap_or_default();
                let empty = Profile {
                    protocol,
                    ..Profile::default()
                };
                (empty, None)
            }
        };
        self.remote.dialog = Some(ConnectDialog {
            address: if editing.is_some() { p.uri() } else { String::new() },
            profile: p,
            editing,
            save: true,
            ..ConnectDialog::default()
        });
    }

    /// Mounts `profile` in the background and opens it when it is ready.
    pub fn connect(&mut self, profile: Profile, password: Option<String>) {
        if self.opens_itself(&profile) {
            self.enter(profile, password, None);
        } else {
            self.connect_uri(profile.uri(), profile.title(), password);
        }
    }

    /// Connects to a server that Ferret opens itself. `trust` is the fingerprint the user
    /// has accepted.
    fn enter(&mut self, profile: Profile, password: Option<String>, trust: Option<String>) {
        if self.remote.job.is_some() {
            return;
        }
        self.remote.connecting = Some(profile.title());
        let timeout = Duration::from_secs(u64::from(self.settings.remote_timeout_secs.clamp(5, 120)));
        let keyring = secrets::available() && !self.suppress_window_spawn;
        let keep = keyring && self.remote.dialog.as_ref().is_some_and(|d| d.save && d.keep_password);
        let ssh = self.remote.ssh_folder.clone();
        let alone = self.remote.dialog.is_none();
        self.remote.job = Some(worker::spawn("server-enter", self.waker.clone(), move |out, _| {
            let typed = password.filter(|p| !p.is_empty());
            let kept = || keyring.then(|| secrets::load(&profile.uri())).flatten();
            let password = typed.clone().or_else(kept).unwrap_or_default();
            let mut login = Login::new(profile.clone(), &password, timeout);
            login.trust = trust;
            if let Some(ssh) = ssh {
                login.known_hosts = ssh.join("known_hosts");
                login.keys = vec![ssh.join("id_ed25519")];
                login.agent = false;
            }
            let result = net::connect(login);
            if alone && matches!(result, Err(NetError::Other(_) | NetError::NotConnected)) && !profile.answers(PROBE) {
                out.send(RemoteMsg::Absent(Box::new(profile)));
                return;
            }
            if let (Ok(_), Some(typed), true) = (&result, &typed, keep)
                && let Err(e) = secrets::save(&profile.uri(), typed)
            {
                out.send(RemoteMsg::NotKept(e));
            }
            out.send(RemoteMsg::Entered(Box::new(profile), typed.unwrap_or_default(), result));
        }));
    }

    /// Connects to the server of `folder` and goes back to it.
    pub fn reconnect(&mut self, profile: Profile, folder: PathBuf) {
        if self.remote.job.is_none() {
            self.remote.return_to = Some(folder);
            self.connect(profile, None);
        }
    }

    /// Mounts any GVFS address (a server, a phone `mtp://…`) and opens it.
    pub fn connect_uri(&mut self, uri: String, title: String, password: Option<String>) {
        if self.remote.job.is_some() {
            return;
        }
        self.remote.connecting = Some(title);
        let timeout = Duration::from_secs(u64::from(self.settings.remote_timeout_secs.clamp(5, 120)));
        // Tests never touch the keyring of whoever runs them.
        let keyring = secrets::available() && !self.suppress_window_spawn;
        let keep = keyring && self.remote.dialog.as_ref().is_some_and(|d| d.save && d.keep_password);
        let alone = self.remote.dialog.is_none();
        self.remote.job = Some(worker::spawn("remote-mount", self.waker.clone(), move |out, _| {
            let typed = password.filter(|p| !p.is_empty());
            if let (Some(password), true) = (&typed, keep) {
                // Kept before it is known to be good: a wrong one is typed again, and
                // the new one takes its place.
                if let Err(e) = secrets::save(&uri, password) {
                    out.send(RemoteMsg::NotKept(e));
                }
            }
            let password = typed.or_else(|| keyring.then(|| secrets::load(&uri)).flatten());
            let result = remote::mount(&uri, password.as_deref(), timeout);
            let profile = Profile::parse(&uri).filter(|p| alone && result.is_err() && !p.answers(PROBE));
            if let Some(profile) = profile {
                out.send(RemoteMsg::Absent(Box::new(profile)));
                return;
            }
            out.send(RemoteMsg::Mounted(uri, result));
        }));
    }

    pub fn disconnect(&mut self, uri: String) {
        if net::connected().contains(&uri) {
            self.leave_server(&uri);
            return;
        }
        if self.remote.job.is_some() {
            return;
        }
        // A tab inside the mount would list a folder that is gone: send it home.
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let gone: Vec<PathBuf> = self
            .remote
            .mounted
            .iter()
            .filter(|m| m.uri() == uri)
            .map(|m| m.path.clone())
            .chain(
                self.remote
                    .devices
                    .iter()
                    .filter(|d| d.uri == uri)
                    .filter_map(|d| d.path.clone()),
            )
            .collect();
        for tab in &mut self.tabs {
            if let Location::Dir(dir) = &tab.location
                && gone.iter().any(|g| dir.starts_with(g))
            {
                tab.location = Location::Dir(home.clone());
            }
        }
        self.remote.job = Some(worker::spawn("remote-unmount", self.waker.clone(), move |out, _| {
            out.send(RemoteMsg::Unmounted(remote::unmount(&uri)));
        }));
    }

    /// Where a saved server is open now, if it is connected.
    pub(crate) fn place_of_server(&self, profile: &Profile) -> Option<Location> {
        let base = net::base_of(profile);
        if net::connected().contains(&base) {
            let inner = match profile.path.trim_matches('/') {
                "" => net::home(&base),
                path => path.to_owned(),
            };
            return Some(Location::Server(base, inner));
        }
        let one = std::slice::from_ref(profile);
        let mounted = self.remote.mounted.iter();
        mounted
            .filter(|m| remote::profile_of(&m.path, one).is_some())
            .map(|m| Location::Dir(m.path.clone()))
            .next()
    }

    pub(crate) fn is_in_server(&self, place: &Location) -> bool {
        match (place, &self.tab().location) {
            (Location::Server(base, _), Location::Server(now, _)) => base == now,
            (Location::Dir(mount), Location::Dir(now)) => now.starts_with(mount),
            _ => false,
        }
    }

    /// The address with which it is disconnected.
    pub(crate) fn address_of_server(&self, profile: &Profile) -> String {
        let one = std::slice::from_ref(profile);
        let mut mounted = self.remote.mounted.iter();
        mounted
            .find(|m| remote::profile_of(&m.path, one).is_some())
            .map_or_else(|| net::base_of(profile), Mounted::uri)
    }

    /// Goes to a saved server, connecting to it first if it is not.
    pub fn open_saved_server(&mut self, index: usize) {
        let Some(profile) = self.settings.remote_profiles.get(index).cloned() else {
            return;
        };
        match self.place_of_server(&profile) {
            Some(place @ Location::Server(..)) => self.navigate(place),
            // One of the system says its folder at once when it is mounted.
            _ => self.connect(profile, None),
        }
    }

    /// Lists the servers that are connected, every so often.
    pub(crate) fn refresh_mounts(&mut self, force: bool) {
        let recent = |t: Instant| t.elapsed() < Duration::from_secs(30);
        if self.remote.list_job.is_some() || !force && self.remote.last_list.is_some_and(recent) {
            return;
        }
        self.remote.last_list = Some(Instant::now());
        self.remote.list_job = Some(worker::spawn("remote-list", self.waker.clone(), |out, _| {
            out.send(RemoteMsg::Listed(remote::mounted(), devices::gvfs_devices()));
        }));
    }

    /// Lists mounts (and, when allowed, the network) for My PC every so often.
    pub fn refresh_network(&mut self, force: bool) {
        if !force
            && self
                .remote
                .last_refresh
                .is_some_and(|t| t.elapsed() < Duration::from_secs(30))
        {
            return;
        }
        self.remote.last_refresh = Some(Instant::now());
        self.refresh_mounts(true);
        if self.settings.discover_servers && self.remote.discover_job.is_none() {
            self.remote.discover_job = Some(worker::spawn("remote-discover", self.waker.clone(), |out, _| {
                out.send(RemoteMsg::Discovered(remote::discover(Duration::from_secs(3))));
            }));
        }
    }

    pub fn poll_remote(&mut self) {
        let mut msgs = Vec::new();
        for slot in [
            &mut self.remote.job,
            &mut self.remote.discover_job,
            &mut self.remote.list_job,
        ] {
            if let Some(job) = slot {
                let got = job.drain();
                if !got.is_empty() {
                    *slot = None;
                }
                msgs.extend(got);
            }
        }
        for msg in msgs {
            match msg {
                RemoteMsg::Mounted(uri, result) => {
                    self.remote.connecting = None;
                    match result {
                        Ok(path) => {
                            self.remote.absent.remove(&uri);
                            if let Some(d) = self.remote.dialog.take()
                                && d.save
                            {
                                self.save_profile(d.profile, d.editing);
                            }
                            let back = self.remote.return_to.take().filter(|d| ferret_core::reach::is_dir(d));
                            if let Some(dir) = back.as_ref().filter(|d| self.current_dir().as_ref() == Some(*d)) {
                                log::info!("connected again to {}", dir.display());
                                self.reload_all();
                            } else {
                                self.navigate(Location::Dir(back.unwrap_or(path)));
                            }
                            self.refresh_network(true);
                        }
                        Err(e) if Profile::parse(&uri).is_none() => {
                            // A phone or camera: no dialog to show it in.
                            self.toast_result(Err(trf!("Cannot open it: {e}", e = e)));
                        }
                        Err(e) => {
                            // Shown in the dialog, opened on the address if it was closed.
                            let dialog = self.remote.dialog.get_or_insert_with(|| ConnectDialog {
                                profile: Profile::parse(&uri).unwrap_or_default(),
                                address: uri.clone(),
                                ..ConnectDialog::default()
                            });
                            dialog.error = Some(e);
                        }
                    }
                }
                RemoteMsg::Entered(profile, password, result) => {
                    self.remote.connecting = None;
                    match result {
                        Ok(base) => {
                            self.remote.absent.remove(&profile.uri());
                            if let Some(d) = self.remote.dialog.take()
                                && d.save
                            {
                                self.save_profile(d.profile, d.editing);
                            }
                            let inner = match profile.path.trim_matches('/') {
                                "" => net::home(&base),
                                path => path.to_owned(),
                            };
                            self.navigate(Location::Server(base, inner));
                        }
                        Err(e) => {
                            let dialog = self.remote.dialog.get_or_insert_with(|| ConnectDialog {
                                address: profile.uri(),
                                profile: *profile,
                                ..ConnectDialog::default()
                            });
                            dialog.password = password;
                            match e {
                                NetError::UnknownServer(fingerprint) => dialog.unknown = Some(fingerprint),
                                e => dialog.error = Some(e.to_string()),
                            }
                        }
                    }
                }
                RemoteMsg::Absent(profile) => {
                    self.remote.connecting = None;
                    self.remote.return_to = None;
                    let address = profile.uri();
                    let saved = &self.settings.remote_profiles;
                    let index = saved.iter().position(|p| p.uri() == address);
                    let name = index
                        .and_then(|i| saved.get(i))
                        .map_or_else(|| profile.title(), Profile::title);
                    let mut toast = Toast::new(ToastKind::Error, trf!("{name} does not answer", name = name))
                        .description(tr("It may be off, or in another network."))
                        .duration(10.0);
                    if index.is_some() {
                        toast = toast.action(tr("Try Again"));
                    }
                    let id = self.toasts.add(toast);
                    self.toast_actions
                        .extend(index.map(|i| (id, Command::ConnectProfile(i))));
                    self.remote.absent.insert(address);
                }
                RemoteMsg::NotKept(e) => {
                    self.toasts.warning(trf!("The password was not saved: {e}", e = e));
                }
                RemoteMsg::Unmounted(result) => {
                    if let Err(e) = result {
                        self.toast_result(Err(trf!("Could not disconnect: {e}", e = e)));
                    }
                    self.refresh_network(true);
                }
                RemoteMsg::Discovered(d) => self.remote.discovered = d,
                RemoteMsg::Listed(m, d) => {
                    self.remote.mounted = m;
                    self.remote.devices = d;
                }
            }
        }
    }

    fn save_profile(&mut self, profile: Profile, editing: Option<usize>) {
        let list = &mut self.settings.remote_profiles;
        match editing.and_then(|i| list.get_mut(i)) {
            Some(slot) => *slot = profile,
            None => {
                if !list.iter().any(|p| p.uri() == profile.uri()) {
                    list.push(profile);
                }
            }
        }
        self.save_settings();
    }

    pub fn remove_profile(&mut self, index: usize) {
        if index < self.settings.remote_profiles.len() {
            let gone = self.settings.remote_profiles.remove(index);
            if secrets::available() && !self.suppress_window_spawn {
                self.run_op(move || crate::app::OpDone {
                    result: secrets::forget(&gone.uri()).map(|()| String::new()),
                    select: None,
                    rename: false,
                    undo: None,
                });
            }
            self.save_settings();
        }
    }

    pub fn ui_connect(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.remote.dialog else { return };
        let mut open = true;
        let mut go = false;
        let busy = self.remote.job.is_some();
        let available = remote::available();
        crate::floating::show(
            ctx,
            egui::Id::unique("ferret-connect"),
            tr("Connect to Server"),
            &mut open,
            |w| w.resizable(false).default_width(460.0),
            |ui| {
                let t = theme::current(ui.ctx());
                if !available {
                    ui.label(
                        RichText::new(tr(
                            "Windows (SMB) and WebDAV servers need GVFS (the gio tool), which is part of most Linux desktops.",
                        ))
                        .color(t.text_muted),
                    );
                }
                ui.label(RichText::new(tr("Address")).color(t.text_muted));
                let r = ui.add(
                    crate::fonts::field(&mut dialog.address)
                        .hint_text("sftp://user@server/folder  ·  smb://nas/share  ·  davs://cloud…")
                        .desired_width(f32::INFINITY),
                );
                if r.changed()
                    && let Some(mut p) = Profile::parse(&dialog.address)
                {
                    p.name = std::mem::take(&mut dialog.profile.name);
                    dialog.profile = p;
                }
                ui.add_space(6.0);
                egui::Grid::new("connect-grid")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        let p = &mut dialog.profile;
                        let mut edited = false;
                        ui.label(tr("Type"));
                        let list = egui::ComboBox::from_id_salt("connect-protocol")
                            .width(300.0)
                            .selected_text(p.protocol.label())
                            .show_ui(ui, |ui| {
                                for &proto in remote::protocols() {
                                    edited |= ui.selectable_value(&mut p.protocol, proto, proto.label()).changed();
                                }
                            });
                        crate::states::name(ui, &list.response, tr("Type"));
                        ui.end_row();
                        ui.label(tr("Server"));
                        edited |= ui
                            .add(crate::fonts::field(&mut p.host).hint_text(tr("name or IP address")))
                            .changed();
                        ui.end_row();
                        ui.label(tr("Port"));
                        let mut port = if p.port == 0 { p.protocol.default_port() } else { p.port };
                        let field = ui.add(egui::DragValue::new(&mut port).range(1..=65535));
                        crate::states::name(ui, &field, tr("Port"));
                        if field.changed() {
                            p.port = port;
                            edited = true;
                        }
                        ui.end_row();
                        ui.label(tr("User"));
                        edited |= ui
                            .add(crate::fonts::field(&mut p.user).hint_text(tr("empty for guest")))
                            .changed();
                        ui.end_row();
                        let folder = if p.protocol == Protocol::Smb {
                            tr("Share / folder")
                        } else {
                            tr("Folder")
                        };
                        ui.label(folder);
                        let field = ui.add(crate::fonts::field(&mut p.path));
                        crate::states::name(ui, &field, folder);
                        edited |= field.changed();
                        ui.end_row();
                        ui.label(tr("Password"));
                        let r = ui.add(crate::fonts::field(&mut dialog.password).password(true).hint_text(
                            if p.protocol == Protocol::Sftp {
                                tr("empty to use your SSH key")
                            } else {
                                ""
                            },
                        ));
                        crate::states::name(ui, &r, tr("Password"));
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            go = true;
                        }
                        ui.end_row();
                        ui.label(tr("Name"));
                        let hint = p.title();
                        let field = ui.add(crate::fonts::field(&mut p.name).hint_text(hint));
                        crate::states::name(ui, &field, tr("Name"));
                        ui.end_row();
                        if edited {
                            dialog.address = p.uri();
                        }
                    });
                ui.add_space(4.0);
                Checkbox::new(&mut dialog.save)
                    .label(tr("Keep in Network Locations"))
                    .show(ui);
                if secrets::available() && dialog.save {
                    Checkbox::new(&mut dialog.keep_password)
                        .label(tr("Remember the password in the system's keyring"))
                        .show(ui);
                }
                if dialog.profile.protocol == Protocol::Ftp {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(tr(
                            "FTP sends the password and the files without protection. Use SFTP or FTPS if the server has it.",
                        ))
                        .color(t.warning),
                    );
                }
                if let Some(e) = &dialog.error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(e).color(t.danger));
                }
                if let Some(fingerprint) = &dialog.unknown {
                    ui.add_space(6.0);
                    ui.label(RichText::new(tr("This is the first time Ferret sees this server.")).strong());
                    ui.label(tr(
                        "Whoever runs it can tell you its fingerprint. If it is this one, nobody is pretending to be the server:",
                    ));
                    ui.add(
                        egui::Label::new(RichText::new(fingerprint).font(crate::fonts::monospace(ui.ctx(), 12.0)))
                            .selectable(true),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if busy {
                        ui.spinner();
                        ui.label(RichText::new(tr("Connecting…")).color(t.text_muted));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ready = !dialog.profile.host.trim().is_empty() && !busy;
                        let label = if dialog.unknown.is_some() {
                            tr("Trust It and Connect")
                        } else {
                            tr("Connect")
                        };
                        if Button::new(label)
                            .variant(ButtonVariant::Primary)
                            .enabled(ready)
                            .show(ui)
                            .clicked()
                        {
                            go = true;
                        }
                    });
                });
            },
        );
        if go && let Some(d) = &mut self.remote.dialog {
            d.error = None;
            let (profile, password) = (d.profile.clone(), std::mem::take(&mut d.password));
            match d.unknown.take() {
                Some(trust) if self.opens_itself(&profile) => self.enter(profile, Some(password), Some(trust)),
                _ => self.connect(profile, Some(password)),
            }
        }
        if !open {
            self.remote.dialog = None;
        }
    }

    /// My PC's "Network Locations": servers connected now, saved ones and those on the
    /// local network.
    pub fn ui_network_locations(&mut self, ui: &mut egui::Ui, commands: &mut Vec<Command>) {
        self.refresh_network(false);
        let t = theme::current(ui.ctx());
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            Label::new(tr("NETWORK LOCATIONS"))
                .size(Size::Sm)
                .tone(Tone::Muted)
                .show(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Button::new(tr("Connect to Server…"))
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    commands.push(Command::ConnectServer(None));
                }
            });
        });
        ui.add_space(4.0);
        let connecting = self.remote.connecting.clone();
        let mounted = self.remote.mounted.clone();
        let profiles = self.settings.remote_profiles.clone();
        let mut shown_uris: Vec<String> = Vec::new();
        let discovered = self.remote.discovered.clone();
        let icons = &mut self.icons;
        for base in net::connected() {
            let profile = profiles.iter().find(|p| net::base_of(p) == base);
            let title = profile.map_or_else(|| crate::server_ui::host(&base), Profile::title);
            let icon = Profile::parse(&base).map_or("server", |p| p.protocol.icon());
            let of_plugin = net::place(&base).is_some();
            let state = if of_plugin {
                tr("From a plugin")
            } else {
                tr("Connected")
            };
            let mut open = false;
            ui.horizontal(|ui| {
                open = row(ui, icons, &t, icon, &title, state, true).clicked();
                if !of_plugin
                    && Button::new(tr("Disconnect"))
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                {
                    commands.push(Command::DisconnectServer(base.clone()));
                }
            });
            if open {
                let folder = profile.map(|p| p.path.trim_matches('/').to_owned());
                let folder = folder.filter(|f| !f.is_empty()).unwrap_or_else(|| net::home(&base));
                commands.push(Command::Go(Location::Server(base.clone(), folder)));
            }
            shown_uris.extend(profiles.iter().filter(|p| net::base_of(p) == base).map(Profile::uri));
            shown_uris.push(base);
        }
        for m in &mounted {
            let uri = m.uri();
            shown_uris.push(uri.clone());
            let icon = m.protocol.map_or("server", Protocol::icon);
            let mut r = None;
            ui.horizontal(|ui| {
                r = Some(row(ui, icons, &t, icon, &m.title(), tr("Connected"), true));
                if remote::can_disconnect()
                    && Button::new(tr("Disconnect"))
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                {
                    commands.push(Command::DisconnectServer(uri.clone()));
                }
            });
            if r.is_some_and(|r| r.clicked()) {
                commands.push(Command::Go(Location::Dir(m.path.clone())));
            }
        }
        for (i, p) in profiles.iter().enumerate() {
            let uri = p.uri();
            if shown_uris
                .iter()
                .any(|u| u.trim_end_matches('/') == uri.trim_end_matches('/'))
            {
                continue;
            }
            shown_uris.push(uri.clone());
            let busy = connecting.as_deref() == Some(p.title().as_str());
            ui.horizontal(|ui| {
                let r = row(ui, icons, &t, p.protocol.icon(), &p.title(), &uri, false);
                if busy {
                    ui.spinner();
                } else if r.clicked()
                    || Button::new(tr("Connect"))
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                {
                    commands.push(Command::ConnectProfile(i));
                }
                if Button::new(tr("Edit")).variant(ButtonVariant::Ghost).show(ui).clicked() {
                    commands.push(Command::ConnectServer(Some(i)));
                }
                if Button::new(tr("Remove"))
                    .variant(ButtonVariant::Ghost)
                    .show(ui)
                    .clicked()
                {
                    commands.push(Command::RemoveProfile(i));
                }
            });
        }
        for d in &discovered {
            let p = d.profile();
            if shown_uris.iter().any(|u| u.contains(&d.host)) {
                continue;
            }
            ui.horizontal(|ui| {
                let detail = trf!("{what} on this network", what = d.protocol.label());
                let r = row(ui, icons, &t, d.protocol.icon(), &d.name, &detail, false);
                if r.clicked()
                    || Button::new(tr("Connect…"))
                        .variant(ButtonVariant::Ghost)
                        .show(ui)
                        .clicked()
                {
                    commands.push(Command::ConnectDiscovered(p.uri()));
                }
            });
        }
        let gvfs = self.remote.devices.clone();
        if !gvfs.is_empty() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                Label::new(tr("PHONES, CAMERAS & CLOUD"))
                    .size(Size::Sm)
                    .tone(Tone::Muted)
                    .show(ui);
            });
            ui.add_space(2.0);
            for d in &gvfs {
                ui.horizontal(|ui| {
                    let detail = match (d.kind, d.path.is_some()) {
                        (_, false) => tr("Not opened yet"),
                        (devices::GvfsKind::Phone | devices::GvfsKind::IPhone, true) => tr("Phone"),
                        (devices::GvfsKind::Camera, true) => tr("Camera"),
                        (devices::GvfsKind::Cloud, true) => tr("Cloud drive"),
                    };
                    let r = row(ui, icons, &t, d.kind.icon(), &d.name, detail, d.path.is_some());
                    if r.clicked() || Button::new(tr("Open")).variant(ButtonVariant::Ghost).show(ui).clicked() {
                        commands.push(match &d.path {
                            Some(p) => Command::Go(Location::Dir(p.clone())),
                            None => Command::OpenDevice(d.uri.clone(), d.name.clone()),
                        });
                    }
                    if d.path.is_some()
                        && remote::can_disconnect()
                        && Button::new(tr("Disconnect"))
                            .variant(ButtonVariant::Ghost)
                            .show(ui)
                            .clicked()
                    {
                        commands.push(Command::DisconnectServer(d.uri.clone()));
                    }
                });
            }
            if gvfs.iter().any(|d| d.kind == devices::GvfsKind::Phone) {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(tr(
                            "Phone empty? Unlock it and choose \"File transfer\" in its USB notification.",
                        ))
                        .color(t.text_muted)
                        .size(11.5),
                    );
                });
            }
        }
        if mounted.is_empty() && profiles.is_empty() && discovered.is_empty() && gvfs.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                let text = tr(
                    "No servers yet. Connect to an SFTP, Windows (SMB), WebDAV or FTP server to browse it like a folder.",
                );
                ui.add(egui::Label::new(RichText::new(text).color(t.text_muted)).wrap());
            });
        }
        if let Some(name) = connecting
            && self.remote.dialog.is_none()
        {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.spinner();
                ui.label(RichText::new(trf!("Connecting to {name}…", name = name)).color(t.text_muted));
            });
        }
        ui.add_space(12.0);
    }
}

/// One line of Network Locations: icon, a clickable title and a muted detail.
fn row(
    ui: &mut egui::Ui,
    icons: &mut crisol::Icons,
    t: &theme::Theme,
    icon: &str,
    title: &str,
    detail: &str,
    live: bool,
) -> egui::Response {
    ui.add_space(8.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
    icons.paint(
        ui,
        icon,
        rect.center(),
        16.0,
        if live { t.success } else { t.text_muted },
    );
    let r = ui.add(egui::Label::new(RichText::new(title).strong()).sense(egui::Sense::click()));
    ui.label(RichText::new(detail).color(t.text_muted));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
