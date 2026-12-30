//! SFTP and FTP servers opened by Ferret itself, for the systems that do not make folders
//! of them (Windows, macOS, and a Linux without GVFS).
//!
//! What is on a server has an address (`sftp://ana@nas/srv/a.txt`) and not a path of the
//! system, so only what is here can be done with it: list, download, upload, make a
//! folder, rename and delete. Nothing here replaces a file that exists, on either side.
//!
//! Every call waits for the network: call from a worker.
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::ToSocketAddrs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use russh::client::{self, AuthResult, KeyboardInteractiveAuthResponse};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKey, known_hosts};
use russh_sftp::client::SftpSession;
use suppaftp::{FtpError, RustlsConnector, RustlsFtpStream};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::i18n::tr;
use crate::remote::{Profile, Protocol};
use crate::trf;
use crate::worker::Cancel;

/// What this client speaks.
pub const PROTOCOLS: [Protocol; 3] = [Protocol::Sftp, Protocol::Ftp, Protocol::Ftps];

/// Folders inside folders that are followed; more is a server that makes them up.
const DEPTH: usize = 64;
/// Bytes moved between two looks at the cancel button.
const CHUNK: usize = 128 * 1024;
/// After this long without use, a connection is tried before it is trusted.
const IDLE: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum NetError {
    /// The first time with this server: its fingerprint, to be accepted by the user.
    #[error("{}", tr("Ferret does not know this server yet."))]
    UnknownServer(String),
    #[error(
        "{}",
        tr(
            "The identity of this server has changed. Someone may be pretending to be it: ask whoever runs it before connecting. If the change is right, remove its line from the known_hosts file of SSH."
        )
    )]
    ServerChanged,
    #[error("{}", tr("The server refused the user name or password."))]
    Refused,
    /// There is no connection: it has to be made again, with its password.
    #[error("{}", tr("The connection to the server was lost"))]
    NotConnected,
    #[error("{}", tr("cancelled"))]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, NetError>;

fn other(e: impl std::fmt::Display) -> NetError {
    NetError::Other(e.to_string())
}

/// How to enter a server.
#[derive(Clone)]
pub struct Login {
    pub profile: Profile,
    pub password: String,
    /// The fingerprint the user has accepted for a server that was unknown.
    pub trust: Option<String>,
    pub known_hosts: PathBuf,
    /// Private keys to try.
    pub keys: Vec<PathBuf>,
    /// Ask the SSH agent of the session for keys.
    pub agent: bool,
    pub timeout: Duration,
    /// Certificates (DER) trusted for FTPS, besides those of the public authorities.
    pub authorities: Vec<Vec<u8>>,
}

impl Login {
    pub fn new(profile: Profile, password: &str, timeout: Duration) -> Self {
        let ssh = dirs::home_dir().unwrap_or_default().join(".ssh");
        Self {
            profile,
            password: password.to_owned(),
            trust: None,
            known_hosts: ssh.join("known_hosts"),
            keys: ["id_ed25519", "id_ecdsa", "id_rsa"]
                .iter()
                .map(|k| ssh.join(k))
                .collect(),
            agent: true,
            timeout,
            authorities: Vec::new(),
        }
    }

    fn user(&self) -> String {
        let typed = self.profile.user.trim();
        if !typed.is_empty() {
            return typed.to_owned();
        }
        if self.profile.protocol != Protocol::Sftp {
            return "anonymous".to_owned();
        }
        ["USER", "USERNAME"]
            .iter()
            .find_map(|v| std::env::var(v).ok())
            .unwrap_or_default()
    }

    fn port(&self) -> u16 {
        match self.profile.port {
            0 => self.profile.protocol.default_port(),
            p => p,
        }
    }

    /// The host without the brackets of an IPv6 address.
    fn host(&self) -> &str {
        self.profile.host.trim().trim_start_matches('[').trim_end_matches(']')
    }
}

/// The address of a server without folders: `sftp://ana@nas:2222`.
pub fn base_of(profile: &Profile) -> String {
    let top = Profile {
        path: String::new(),
        ..profile.clone()
    };
    top.uri().trim_end_matches('/').to_owned()
}

/// `sftp://ana@nas/srv/a` → `sftp://ana@nas` and `srv/a`. `None` for real paths.
pub fn split(path: &Path) -> Option<(String, String)> {
    let text = path.to_str()?;
    let scheme = PROTOCOLS
        .iter()
        .map(|p| p.scheme())
        .chain([PLACE_SCHEME])
        .find(|s| text.strip_prefix(s).is_some_and(|r| r.starts_with(":/")))?;
    let text = if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.to_owned()
    };
    let rest = text.get(scheme.len() + 1..)?.trim_start_matches('/');
    let (host, inner) = rest.split_once('/').unwrap_or((rest, ""));
    (!host.is_empty()).then(|| (format!("{scheme}://{host}"), inner.trim_matches('/').to_owned()))
}

/// The address of something on a server, as the path that the rest of Ferret carries.
pub fn address(base: &str, inner: &str) -> PathBuf {
    if inner.is_empty() {
        PathBuf::from(base)
    } else {
        PathBuf::from(format!("{base}/{inner}"))
    }
}

fn absolute(inner: &str) -> String {
    format!("/{}", inner.trim_matches('/'))
}

fn child(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// Whether a name can be one file: a server could answer `../../x`, and a line break
/// would be a second command in FTP.
fn good_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\0'])
        && !name.chars().any(char::is_control)
}

/// Whether that name can also be a file of this system.
fn good_here(name: &str) -> bool {
    good_name(name)
        && (!cfg!(windows)
            || (!name.contains(['\\', ':', '<', '>', '"', '|', '?', '*']) && !name.ends_with(['.', ' '])))
}

fn check_name(name: &str) -> Result<()> {
    if good_name(name) {
        Ok(())
    } else {
        Err(NetError::Other(tr("That name cannot be used.").to_owned()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// The addresses of the places that something else gives (a plugin): `plugin://id.place`.
pub const PLACE_SCHEME: &str = "plugin";

/// A place that is browsed as a server is. Folders are `a/b`, and `""` the first one.
pub trait Place: Send + Sync {
    fn title(&self) -> String;
    /// Whether anything can be changed in it.
    fn writes(&self) -> bool;
    fn list(&self, folder: &str) -> Result<Vec<Item>>;
    /// Gives a file to `sink`, which stops it with an error. With nothing to give yet, it is
    /// called with nothing now and then.
    fn read(&self, file: &str, sink: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()>;
    /// Writes a new file with what `source` gives, until it gives nothing.
    fn write(&self, file: &str, source: &mut dyn FnMut(&mut [u8]) -> Result<usize>) -> Result<()>;
    fn mkdir(&self, folder: &str) -> Result<()>;
    fn rename(&self, from: &str, name: &str) -> Result<()>;
    /// Deletes a file or an empty folder.
    fn remove(&self, path: &str) -> Result<()>;
}

type Places = HashMap<String, Arc<dyn Place>>;
static PLACES: Mutex<Option<Places>> = Mutex::new(None);

/// Changes the places that there are, by their addresses.
pub fn set_places(places: Places) {
    *PLACES.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(places);
}

pub fn place(base: &str) -> Option<Arc<dyn Place>> {
    let places = PLACES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    places.as_ref()?.get(base).cloned()
}

/// The place at that address, to change something in it.
fn writable(place: &Arc<dyn Place>) -> Result<&Arc<dyn Place>> {
    if place.writes() {
        Ok(place)
    } else {
        Err(NetError::Other(
            tr("Nothing can be changed in this place, only copied from it.").to_owned(),
        ))
    }
}

enum Client {
    Place(Arc<dyn Place>),
    Sftp {
        // Closes the connection when it is dropped.
        _ssh: Box<client::Handle<Checker>>,
        sftp: SftpSession,
    },
    Ftp(Box<RustlsFtpStream>),
}

/// The threads that attend SSH connections.
fn runtime() -> Result<&'static tokio::runtime::Runtime> {
    static RUNTIME: OnceLock<std::result::Result<tokio::runtime::Runtime, String>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("ferret-net")
                .enable_all()
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| NetError::Other(e.clone()))
}

/// Checks who the server is against the known_hosts file of SSH.
struct Checker {
    host: String,
    port: u16,
    known_hosts: PathBuf,
    trust: Option<String>,
    problem: Arc<Mutex<Option<NetError>>>,
}

impl Checker {
    fn check(&self, key: &PublicKey) -> std::result::Result<(), NetError> {
        let known = if self.known_hosts.is_file() {
            known_hosts::check_known_hosts_path(&self.host, self.port, key, &self.known_hosts)
        } else {
            Ok(false)
        };
        match known {
            Ok(true) => Ok(()),
            Err(russh::keys::Error::KeyChanged { .. }) => Err(NetError::ServerChanged),
            Err(e) => Err(other(e)),
            Ok(false) => {
                let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
                if self.trust.as_deref() != Some(&fingerprint) {
                    return Err(NetError::UnknownServer(fingerprint));
                }
                known_hosts::learn_known_hosts_path(&self.host, self.port, key, &self.known_hosts).map_err(other)
            }
        }
    }
}

impl client::Handler for Checker {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &russh::keys::PublicKeyOrCertificate,
    ) -> std::result::Result<bool, russh::Error> {
        let result = match key {
            russh::keys::PublicKeyOrCertificate::PublicKey { key, .. } => self.check(key),
            // Never asked for.
            russh::keys::PublicKeyOrCertificate::Certificate(_) => Err(NetError::ServerChanged),
        };
        let good = result.is_ok();
        if let (Err(e), Ok(mut problem)) = (result, self.problem.lock()) {
            *problem = Some(e);
        }
        Ok(good)
    }
}

async fn enter(ssh: &mut client::Handle<Checker>, login: &Login) -> Result<bool> {
    let user = login.user();
    let rsa = ssh.best_supported_rsa_hash().await.ok().flatten().flatten();
    if !login.password.is_empty() {
        let answer = ssh.authenticate_password(&user, &login.password).await.map_err(other)?;
        if answer.success() {
            return Ok(true);
        }
        // Many servers ask for the password as a question.
        let mut answer = ssh
            .authenticate_keyboard_interactive_start(&user, None::<String>)
            .await
            .map_err(other)?;
        for _ in 0..4 {
            match answer {
                KeyboardInteractiveAuthResponse::Success => return Ok(true),
                KeyboardInteractiveAuthResponse::Failure { .. } => break,
                KeyboardInteractiveAuthResponse::InfoRequest { ref prompts, .. } => {
                    let replies = prompts.iter().map(|_| login.password.clone()).collect();
                    answer = ssh
                        .authenticate_keyboard_interactive_respond(replies)
                        .await
                        .map_err(other)?;
                }
            }
        }
    }
    if login.agent && enter_with_agent(ssh, &user, rsa).await {
        return Ok(true);
    }
    let phrase = (!login.password.is_empty()).then_some(login.password.as_str());
    for file in login.keys.iter().filter(|k| k.is_file()) {
        let Ok(key) = russh::keys::load_secret_key(file, None).or_else(|_| russh::keys::load_secret_key(file, phrase))
        else {
            continue;
        };
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), rsa);
        if let Ok(AuthResult::Success) = ssh.authenticate_publickey(&user, key).await {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn enter_with_agent(ssh: &mut client::Handle<Checker>, user: &str, rsa: Option<HashAlg>) -> bool {
    use russh::keys::agent::client::AgentClient;
    #[cfg(windows)]
    let agent = AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await;
    #[cfg(not(windows))]
    let agent = AgentClient::connect_env().await;
    let Ok(mut agent) = agent else { return false };
    let Ok(identities) = agent.request_identities().await else {
        return false;
    };
    // Servers close the door after a few keys.
    for identity in identities.into_iter().take(5) {
        let key = identity.public_key().into_owned();
        let answer = ssh.authenticate_publickey_with(user, key, rsa, &mut agent).await;
        if matches!(answer, Ok(AuthResult::Success)) {
            return true;
        }
    }
    false
}

async fn open_sftp(login: &Login) -> Result<Client> {
    // `client::Config` is `#[non_exhaustive]` since russh 0.67.
    let mut config = client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(30));
    config.nodelay = true;
    // Ask for the kind of key that is already known, so another kind is not taken for a
    // new server.
    if login.known_hosts.is_file()
        && let Ok(known) = known_hosts::known_host_keys_path(login.host(), login.port(), &login.known_hosts)
        && !known.is_empty()
    {
        let mut kinds: Vec<_> = known.iter().map(|(_, k)| k.algorithm()).collect();
        if kinds.iter().any(|k| k.clone().is_rsa()) {
            kinds.extend(config.preferred.key.iter().filter(|k| (*k).clone().is_rsa()).cloned());
        }
        config.preferred.key = kinds.into();
    }
    let problem = Arc::new(Mutex::new(None));
    let checker = Checker {
        host: login.host().to_owned(),
        port: login.port(),
        known_hosts: login.known_hosts.clone(),
        trust: login.trust.clone(),
        problem: problem.clone(),
    };
    let connected = client::connect(Arc::new(config), (login.host(), login.port()), checker).await;
    let mut ssh = connected.map_err(|e| {
        let said = problem.lock().ok().and_then(|mut p| p.take());
        said.unwrap_or_else(|| NetError::Other(crate::remote::friendly_error(&e.to_string())))
    })?;
    if !enter(&mut ssh, login).await? {
        return Err(NetError::Refused);
    }
    let channel = ssh.channel_open_session().await.map_err(other)?;
    channel.request_subsystem(true, "sftp").await.map_err(other)?;
    let sftp = SftpSession::new(channel.into_stream()).await.map_err(other)?;
    sftp.set_timeout(30);
    Ok(Client::Sftp {
        _ssh: Box::new(ssh),
        sftp,
    })
}

fn ftp_error(e: FtpError) -> NetError {
    use suppaftp::Status;
    match e {
        FtpError::UnexpectedResponse(r) if matches!(r.status, Status::NotLoggedIn) => NetError::Refused,
        FtpError::ConnectionError(e) => NetError::Other(crate::remote::friendly_error(&e.to_string())),
        FtpError::SecureError(e) if e.contains("certificate") => NetError::Other(
            tr("The certificate of this server is not signed by a public authority, so it is not known who it is. Ask whoever runs it for a valid one, or use SFTP.").to_owned(),
        ),
        e => other(e),
    }
}

/// Many servers ask that the connection of each file continues the first one, to know it
/// is the same person. That is certain with TLS 1.2; in 1.3 it can be done a couple of
/// times only, so 1.3 is for the servers that have nothing else.
fn open_ftp(login: &Login) -> Result<Client> {
    use suppaftp::rustls::version::{TLS12, TLS13};
    match open_ftp_with(login, &[&TLS12]) {
        Err(NetError::Other(e)) if login.profile.protocol == Protocol::Ftps && e.contains("ProtocolVersion") => {
            open_ftp_with(login, &[&TLS13])
        }
        opened => opened,
    }
}

fn open_ftp_with(login: &Login, versions: &[&'static suppaftp::rustls::SupportedProtocolVersion]) -> Result<Client> {
    let wait = login.timeout;
    let addresses = (login.host(), login.port())
        .to_socket_addrs()
        .map_err(|_| NetError::Other(tr("That server name was not found. Check the address.").to_owned()))?;
    let mut last = NetError::Other(tr("The connection failed").to_owned());
    let mut connected = None;
    for address in addresses {
        match RustlsFtpStream::connect_timeout(address, wait) {
            Ok(ftp) => {
                connected = Some(ftp);
                break;
            }
            Err(e) => last = ftp_error(e),
        }
    }
    let Some(ftp) = connected else { return Err(last) };
    let limits = move |s: &std::net::TcpStream| {
        s.set_read_timeout(Some(Duration::from_secs(30)))
            .and_then(|()| s.set_write_timeout(Some(Duration::from_secs(30))))
    };
    limits(&ftp.get_ref()).map_err(other)?;
    let mut ftp = ftp.passive_stream_builder(move |address| {
        let stream = std::net::TcpStream::connect_timeout(&address, wait).map_err(FtpError::ConnectionError)?;
        limits(&stream).map_err(FtpError::ConnectionError)?;
        Ok(stream)
    });
    if login.profile.protocol == Protocol::Ftps {
        use suppaftp::rustls::{ClientConfig, RootCertStore};
        let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        for extra in &login.authorities {
            roots.add(extra.clone().into()).map_err(other)?;
        }
        // The same one that the updates use.
        #[allow(deprecated)]
        let ring = Arc::new(suppaftp::rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(ring)
            .with_protocol_versions(versions)
            .map_err(other)?
            .with_root_certificates(roots)
            .with_no_client_auth();
        ftp = ftp
            .into_secure(RustlsConnector::from(Arc::new(config)), login.host())
            .map_err(ftp_error)?;
    }
    // Servers behind a router often tell their inner address.
    ftp.set_passive_nat_workaround(true);
    let user = login.user();
    let password = if user == "anonymous" && login.password.is_empty() {
        "anonymous"
    } else {
        &login.password
    };
    if [user.as_str(), password]
        .iter()
        .any(|t| t.chars().any(char::is_control))
    {
        return Err(NetError::Refused);
    }
    ftp.login(user.as_str(), password).map_err(ftp_error)?;
    ftp.transfer_type(suppaftp::types::FileType::Binary)
        .map_err(ftp_error)?;
    Ok(Client::Ftp(Box::new(ftp)))
}

impl Client {
    fn open(login: &Login) -> Result<Self> {
        if login.profile.protocol != Protocol::Sftp {
            return open_ftp(login);
        }
        let too_long = || {
            NetError::Other(trf!(
                "No answer from the server after {as_secs} s. Check the address and your network.",
                as_secs = login.timeout.as_secs()
            ))
        };
        runtime()?.block_on(async {
            tokio::time::timeout(login.timeout, open_sftp(login))
                .await
                .map_err(|_| too_long())?
        })
    }

    fn alive(&mut self) -> bool {
        match self {
            Self::Place(_) => true,
            Self::Sftp { sftp, .. } => runtime().is_ok_and(|r| r.block_on(sftp.canonicalize("/")).is_ok()),
            Self::Ftp(ftp) => ftp.noop().is_ok(),
        }
    }

    fn home(&mut self) -> String {
        let home = match self {
            Self::Place(_) => None,
            Self::Sftp { sftp, .. } => runtime()
                .ok()
                .and_then(|r| r.block_on(sftp.canonicalize(".")).ok())
                .and_then(|p| String::from_utf8(p.into_bytes()).ok()),
            Self::Ftp(ftp) => ftp.pwd().ok(),
        };
        let home = home.unwrap_or_default();
        home.trim_matches('/').to_owned()
    }

    fn list(&mut self, folder: &str) -> Result<Vec<Item>> {
        let path = absolute(folder);
        let mut items = match self {
            Self::Place(place) => place.list(folder.trim_matches('/'))?,
            Self::Sftp { sftp, .. } => runtime()?.block_on(async {
                let mut items = Vec::new();
                for entry in sftp.read_dir(&path).await.map_err(sftp_error)? {
                    // Names that are not text could not be asked for again.
                    let Ok(name) = String::from_utf8(entry.file_name().into_bytes()) else {
                        continue;
                    };
                    let mut about = entry.metadata();
                    let is_symlink = about.is_symlink();
                    if is_symlink && good_name(&name) {
                        let target = sftp.metadata(format!("{}/{name}", path.trim_end_matches('/'))).await;
                        about = target.unwrap_or(about);
                    }
                    items.push(Item {
                        name,
                        is_dir: about.is_dir(),
                        is_symlink,
                        size: about.len(),
                        modified: about.modified().ok(),
                    });
                }
                Ok::<_, NetError>(items)
            })?,
            Self::Ftp(ftp) => {
                use suppaftp::list::ListParser;
                // The two answers are different languages, and the reader of the first one
                // takes any line of the second for a name.
                // Many servers list a folder that does not exist as an empty one.
                ftp.cwd(&path).map_err(ftp_error)?;
                let (lines, modern) = match ftp.mlsd(None) {
                    Ok(lines) => (lines, true),
                    Err(_) => (ftp.list(None).map_err(ftp_error)?, false),
                };
                let read = |line: &String| -> Option<Item> {
                    let file = if modern {
                        ListParser::parse_mlsd(line).ok()?
                    } else {
                        ListParser::parse_posix(line)
                            .or_else(|_| ListParser::parse_dos(line))
                            .ok()?
                    };
                    Some(Item {
                        name: file.name().to_owned(),
                        is_dir: file.is_directory(),
                        is_symlink: file.is_symlink(),
                        size: file.size() as u64,
                        modified: Some(file.modified()).filter(|t| *t > SystemTime::UNIX_EPOCH),
                    })
                };
                lines.iter().filter_map(read).collect()
            }
        };
        // A backslash separates folders in the addresses of Windows.
        items.retain(|i| good_name(&i.name) && !(cfg!(windows) && i.name.contains('\\')));
        Ok(items)
    }

    /// Gives the contents of a file to `sink`, piece by piece.
    fn read(&mut self, file: &str, sink: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
        let path = absolute(file);
        let mut buffer = vec![0; CHUNK];
        match self {
            Self::Place(place) => place.read(file.trim_matches('/'), sink),
            Self::Sftp { sftp, .. } => runtime()?.block_on(async {
                let mut file = sftp.open(&path).await.map_err(sftp_error)?;
                loop {
                    let n = file.read(&mut buffer).await.map_err(other)?;
                    if n == 0 {
                        return Ok(());
                    }
                    sink(buffer.get(..n).unwrap_or_default())?;
                }
            }),
            Self::Ftp(ftp) => {
                let mut stream = ftp.retr_as_stream(&path).map_err(ftp_error)?;
                loop {
                    let n = stream.read(&mut buffer).map_err(other)?;
                    if n == 0 {
                        break;
                    }
                    if let Err(e) = sink(buffer.get(..n).unwrap_or_default()) {
                        let _ = ftp.abort(stream);
                        return Err(e);
                    }
                }
                stream.finish().map_err(ftp_error)
            }
        }
    }

    /// Writes a new file with what `source` gives, until it gives nothing.
    fn write(&mut self, file: &str, source: &mut dyn FnMut(&mut [u8]) -> Result<usize>) -> Result<()> {
        let path = absolute(file);
        let mut buffer = vec![0; CHUNK];
        match self {
            Self::Place(place) => writable(place)?.write(file.trim_matches('/'), source),
            Self::Sftp { sftp, .. } => runtime()?.block_on(async {
                let mut file = sftp.create(&path).await.map_err(sftp_error)?;
                loop {
                    let n = source(&mut buffer)?;
                    if n == 0 {
                        break;
                    }
                    file.write_all(buffer.get(..n).unwrap_or_default())
                        .await
                        .map_err(other)?;
                }
                file.shutdown().await.map_err(other)
            }),
            Self::Ftp(ftp) => {
                let mut stream = ftp.put_with_stream(&path).map_err(ftp_error)?;
                loop {
                    match source(&mut buffer) {
                        Ok(0) => break,
                        Ok(n) => stream.write_all(buffer.get(..n).unwrap_or_default()).map_err(other)?,
                        Err(e) => {
                            let _ = ftp.abort(stream);
                            return Err(e);
                        }
                    }
                }
                stream.finish().map_err(ftp_error)
            }
        }
    }

    fn mkdir(&mut self, folder: &str) -> Result<()> {
        let path = absolute(folder);
        match self {
            Self::Place(place) => writable(place)?.mkdir(folder.trim_matches('/')),
            Self::Sftp { sftp, .. } => runtime()?.block_on(sftp.create_dir(&path)).map_err(sftp_error),
            Self::Ftp(ftp) => ftp.mkdir(&path).map_err(ftp_error),
        }
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<()> {
        let (from, to) = (absolute(from), absolute(to));
        match self {
            Self::Place(place) => {
                let name = to.rsplit('/').next().unwrap_or(&to);
                writable(place)?.rename(from.trim_matches('/'), name)
            }
            Self::Sftp { sftp, .. } => runtime()?.block_on(sftp.rename(&from, &to)).map_err(sftp_error),
            Self::Ftp(ftp) => {
                // Replaced without a word, and hidden files are often not in the listing.
                if ftp.size(&to).is_ok() {
                    let name = to.rsplit('/').next().unwrap_or(&to);
                    return Err(NetError::Other(trf!("{name} already exists", name = name)));
                }
                ftp.rename(&from, &to).map_err(ftp_error)
            }
        }
    }

    fn remove(&mut self, inner: &str, folder: bool) -> Result<()> {
        let path = absolute(inner);
        match self {
            Self::Place(place) => writable(place)?.remove(inner.trim_matches('/')),
            Self::Sftp { sftp, .. } => runtime()?
                .block_on(async {
                    if folder {
                        sftp.remove_dir(&path).await
                    } else {
                        sftp.remove_file(&path).await
                    }
                })
                .map_err(sftp_error),
            Self::Ftp(ftp) if folder => ftp.rmdir(&path).map_err(ftp_error),
            Self::Ftp(ftp) => ftp.rm(&path).map_err(ftp_error),
        }
    }

    /// The item at `inner`, looked for in its folder. `None` when there is none.
    fn find(&mut self, inner: &str) -> Result<Option<Item>> {
        let (folder, name) = inner.rsplit_once('/').unwrap_or(("", inner));
        Ok(self.list(folder)?.into_iter().find(|i| i.name == name))
    }
}

fn sftp_error(e: russh_sftp::client::error::Error) -> NetError {
    use russh_sftp::client::error::Error;
    use russh_sftp::protocol::StatusCode;
    match e {
        Error::Status(s) if s.status_code == StatusCode::PermissionDenied => {
            NetError::Other(tr("The server does not allow it: permission denied.").to_owned())
        }
        Error::Status(s) if s.status_code == StatusCode::NoSuchFile => {
            NetError::Other(tr("It is not on the server any more.").to_owned())
        }
        e => other(e),
    }
}

/// A server that is connected.
struct Open {
    login: Login,
    /// The folder where the user starts.
    home: String,
    client: Arc<Mutex<(Client, Instant)>>,
}

/// Connected servers by their address. The password stays here, in memory, to open a
/// second connection for each transfer and to connect again.
static SERVERS: Mutex<Option<HashMap<String, Open>>> = Mutex::new(None);

fn servers<T>(act: impl FnOnce(&mut HashMap<String, Open>) -> T) -> Result<T> {
    let mut all = SERVERS.lock().map_err(other)?;
    Ok(act(all.get_or_insert_default()))
}

/// Connects, and gives the address that the other functions take.
pub fn connect(login: Login) -> Result<String> {
    let mut client = Client::open(&login)?;
    let base = base_of(&login.profile);
    let open = Open {
        login,
        home: client.home(),
        client: Arc::new(Mutex::new((client, Instant::now()))),
    };
    servers(|all| all.insert(base.clone(), open))?;
    Ok(base)
}

/// The folder where the user of a connected server starts.
pub fn home(base: &str) -> String {
    let home = servers(|all| all.get(base).map(|o| o.home.clone()));
    home.ok().flatten().unwrap_or_default()
}

pub fn disconnect(base: &str) {
    let _ = servers(|all| all.remove(base));
}

/// The addresses of the connected servers.
pub fn connected() -> Vec<String> {
    let mut all = servers(|all| all.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();
    all.sort();
    let places = PLACES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    all.extend(places.iter().flat_map(|p| p.keys().cloned()));
    all
}

/// Does `act` with the connection of short questions.
fn with<T>(base: &str, act: impl FnOnce(&mut Client) -> Result<T>) -> Result<T> {
    if let Some(place) = place(base) {
        return act(&mut Client::Place(place));
    }
    let found = servers(|all| all.get(base).map(|o| (o.login.clone(), o.client.clone())))?;
    let (login, client) = found.ok_or(NetError::NotConnected)?;
    let mut slot = client.lock().map_err(other)?;
    if slot.1.elapsed() > IDLE && !slot.0.alive() {
        slot.0 = Client::open(&login)?;
    }
    let result = act(&mut slot.0);
    slot.1 = Instant::now();
    // What is wrong with the question is not wrong with the connection; the next one
    // finds out which it was.
    if result.is_err() && !slot.0.alive() {
        slot.0 = Client::open(&login)?;
    }
    result
}

/// Another connection, for a transfer: the folders can be looked at meanwhile.
fn another(base: &str) -> Result<Client> {
    if let Some(place) = place(base) {
        return Ok(Client::Place(place));
    }
    let login = servers(|all| all.get(base).map(|o| o.login.clone()))?;
    Client::open(&login.ok_or(NetError::NotConnected)?)
}

pub fn list(base: &str, folder: &str) -> Result<Vec<Item>> {
    with(base, |c| c.list(folder))
}

fn free_name(taken: &[Item], name: &str) -> String {
    let used = |n: &str| taken.iter().any(|i| i.name.eq_ignore_ascii_case(n));
    if !used(name) {
        return name.to_owned();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|n| !used(n))
        .unwrap_or_else(|| name.to_owned())
}

/// Makes a folder in `folder` and gives its name, which is another if that was taken.
pub fn make_folder(base: &str, folder: &str, name: &str) -> Result<String> {
    check_name(name)?;
    with(base, |c| {
        let name = free_name(&c.list(folder)?, name);
        c.mkdir(&child(folder, &name))?;
        Ok(name)
    })
}

/// Makes an empty file.
pub fn make_file(base: &str, folder: &str, name: &str) -> Result<String> {
    check_name(name)?;
    with(base, |c| {
        let name = free_name(&c.list(folder)?, name);
        c.write(&child(folder, &name), &mut |_| Ok(0))?;
        Ok(name)
    })
}

/// Gives another name to `inner`, in the same folder.
pub fn rename(base: &str, inner: &str, name: &str) -> Result<()> {
    check_name(name)?;
    with(base, |c| {
        let folder = inner.rsplit_once('/').map_or("", |(f, _)| f);
        // FTP servers replace what is there without a word.
        if c.list(folder)?.iter().any(|i| i.name == name) {
            return Err(NetError::Other(trf!("{name} already exists", name = name)));
        }
        c.rename(inner, &child(folder, name))
    })
}

/// Deletes for ever: servers have no trash. A link is deleted, not what it points to.
pub fn delete(base: &str, inner: &[String], cancel: &Cancel, progress: &mut dyn FnMut(u64, u64)) -> Result<u64> {
    let mut client = another(base)?;
    let mut done = 0;
    for path in inner.iter().filter(|p| !p.trim_matches('/').is_empty()) {
        let Some(item) = client.find(path)? else { continue };
        delete_one(&mut client, path, &item, 0, cancel, &mut |n| progress(n, 0), &mut done)?;
    }
    Ok(done)
}

fn delete_one(
    client: &mut Client,
    path: &str,
    item: &Item,
    depth: usize,
    cancel: &Cancel,
    tell: &mut dyn FnMut(u64),
    done: &mut u64,
) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(NetError::Cancelled);
    }
    let folder = item.is_dir && !item.is_symlink;
    if folder {
        too_deep(depth)?;
        for inside in client.list(path)? {
            delete_one(
                client,
                &child(path, &inside.name),
                &inside,
                depth + 1,
                cancel,
                tell,
                done,
            )?;
        }
    }
    client.remove(path, folder)?;
    *done += 1;
    tell(*done);
    Ok(())
}

fn too_deep(depth: usize) -> Result<()> {
    if depth >= DEPTH {
        return Err(NetError::Other(
            tr("There are too many folders inside folders.").to_owned(),
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    pub files: u64,
    pub bytes: u64,
    /// Not taken: names this system cannot have, links to folders and what is no file.
    pub skipped: Vec<String>,
}

/// One thing to transfer: where it is, where it goes below the destination, and its size.
struct Step<P> {
    from: P,
    to: String,
    is_dir: bool,
    size: u64,
}

/// Copies files and folders of the server into the folder `dest`.
pub fn download(
    base: &str,
    inner: &[String],
    dest: &Path,
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Moved> {
    download_with(&mut another(base)?, inner, dest, cancel, progress)
}

fn download_with(
    client: &mut Client,
    inner: &[String],
    dest: &Path,
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Moved> {
    let mut moved = Moved::default();
    let mut steps = Vec::new();
    for path in inner {
        let Some(item) = client.find(path)? else {
            moved.skipped.push(path.clone());
            continue;
        };
        if !good_here(&item.name) {
            moved.skipped.push(item.name);
            continue;
        }
        let top = crate::ops::unique_path(dest, &item.name);
        let top = top
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(item.name.clone());
        plan_download(client, path, &item, top, 0, cancel, &mut steps, &mut moved.skipped)?;
    }
    let total: u64 = steps.iter().map(|s| s.size).sum();
    progress(0, total);
    std::fs::create_dir_all(dest).map_err(other)?;
    for step in steps {
        if cancel.is_cancelled() {
            return Err(NetError::Cancelled);
        }
        let target = dest.join(&step.to);
        if step.is_dir {
            std::fs::create_dir(&target).map_err(other)?;
            continue;
        }
        let folder = target.parent().unwrap_or(dest);
        // Under another name until it is whole; gone if anything fails.
        let mut part = tempfile::Builder::new()
            .prefix(".")
            .suffix(".ferret-part")
            .tempfile_in(folder)
            .map_err(other)?;
        client.read(&step.from, &mut |bytes| {
            if cancel.is_cancelled() {
                return Err(NetError::Cancelled);
            }
            part.write_all(bytes).map_err(other)?;
            moved.bytes += bytes.len() as u64;
            progress(moved.bytes.min(total), total);
            Ok(())
        })?;
        part.persist_noclobber(&target).map_err(|e| other(e.error))?;
        #[cfg(unix)]
        {
            // The temporary file is only for its owner; a download is like any file.
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644));
        }
        moved.files += 1;
    }
    Ok(moved)
}

#[allow(clippy::too_many_arguments)]
fn plan_download(
    client: &mut Client,
    path: &str,
    item: &Item,
    to: String,
    depth: usize,
    cancel: &Cancel,
    steps: &mut Vec<Step<String>>,
    skipped: &mut Vec<String>,
) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(NetError::Cancelled);
    }
    if item.is_dir && item.is_symlink && depth > 0 {
        // It may point to a folder above.
        skipped.push(to);
        return Ok(());
    }
    steps.push(Step {
        from: path.to_owned(),
        to: to.clone(),
        is_dir: item.is_dir,
        size: if item.is_dir { 0 } else { item.size },
    });
    if item.is_dir {
        too_deep(depth)?;
        let mut names: Vec<String> = Vec::new();
        for inside in client.list(path)? {
            // Two names of the server can be the same one here.
            let same = names.iter().any(|n| n.to_lowercase() == inside.name.to_lowercase());
            if !good_here(&inside.name) || (same && !cfg!(target_os = "linux")) {
                skipped.push(child(&to, &inside.name));
                continue;
            }
            names.push(inside.name.clone());
            let (from, to) = (child(path, &inside.name), child(&to, &inside.name));
            plan_download(client, &from, &inside, to, depth + 1, cancel, steps, skipped)?;
        }
    }
    Ok(())
}

/// Copies files and folders of this computer into `folder` of the server.
pub fn upload(
    base: &str,
    folder: &str,
    sources: &[PathBuf],
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Moved> {
    let mut client = another(base)?;
    let mut moved = Moved::default();
    let mut steps = Vec::new();
    let mut taken = client.list(folder)?;
    for source in sources {
        let Some(name) = source.file_name().and_then(|n| n.to_str()).filter(|n| good_name(n)) else {
            moved.skipped.push(source.display().to_string());
            continue;
        };
        let name = free_name(&taken, name);
        taken.push(Item {
            name: name.clone(),
            is_dir: false,
            is_symlink: false,
            size: 0,
            modified: None,
        });
        plan_upload(source, name, 0, &mut steps, &mut moved.skipped)?;
    }
    let total: u64 = steps.iter().map(|s| s.size).sum();
    progress(0, total);
    for step in steps {
        if cancel.is_cancelled() {
            return Err(NetError::Cancelled);
        }
        let target = child(folder, &step.to);
        if step.is_dir {
            client.mkdir(&target)?;
            continue;
        }
        let mut file = std::fs::File::open(&step.from).map_err(|e| other(format!("{}: {e}", step.from.display())))?;
        let (above, name) = target.rsplit_once('/').unwrap_or(("", &target));
        // A place takes whole files: there is no half of one to hide.
        let whole = matches!(client, Client::Place(_));
        let part = if whole {
            target.clone()
        } else {
            child(above, &format!(".{name}.ferret-part"))
        };
        let sent = client.write(&part, &mut |buffer| {
            if cancel.is_cancelled() {
                return Err(NetError::Cancelled);
            }
            let n = file.read(buffer).map_err(other)?;
            moved.bytes += n as u64;
            progress(moved.bytes.min(total), total);
            Ok(n)
        });
        let done = sent.and_then(|()| if whole { Ok(()) } else { client.rename(&part, &target) });
        if let Err(e) = done {
            if whole {
                return Err(e);
            }
            // The connection may be the problem, or be in the middle of the file.
            if client.remove(&part, false).is_err()
                && let Ok(mut fresh) = another(base)
            {
                let _ = fresh.remove(&part, false);
            }
            return Err(e);
        }
        moved.files += 1;
    }
    Ok(moved)
}

fn plan_upload(
    source: &Path,
    to: String,
    depth: usize,
    steps: &mut Vec<Step<PathBuf>>,
    skipped: &mut Vec<String>,
) -> Result<()> {
    let about = std::fs::symlink_metadata(source).map_err(|e| other(format!("{}: {e}", source.display())))?;
    // What a chosen link points to is sent; links inside folders are not followed.
    let about = if about.is_symlink() && depth == 0 {
        std::fs::metadata(source).map_err(other)?
    } else {
        about
    };
    if !about.is_dir() && !about.is_file() {
        skipped.push(to);
        return Ok(());
    }
    steps.push(Step {
        from: source.to_owned(),
        to: to.clone(),
        is_dir: about.is_dir(),
        size: if about.is_dir() { 0 } else { about.len() },
    });
    if about.is_dir() {
        too_deep(depth)?;
        for inside in std::fs::read_dir(source).map_err(other)?.flatten() {
            match inside.file_name().to_str().filter(|n| good_name(n)) {
                Some(name) => plan_upload(&inside.path(), child(&to, name), depth + 1, steps, skipped)?,
                None => skipped.push(child(&to, &inside.file_name().to_string_lossy())),
            }
        }
    }
    Ok(())
}

/// A copy of one file in a temporary folder, which goes when the first value is dropped.
pub fn copy_to_open(
    base: &str,
    inner: &str,
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(tempfile::TempDir, PathBuf)> {
    copy_with(&mut another(base)?, inner, cancel, progress)
}

/// The same for a small file, on the connection that is already open.
pub fn copy_to_preview(base: &str, inner: &str, cancel: &Cancel) -> Result<(tempfile::TempDir, PathBuf)> {
    with(base, |c| copy_with(c, inner, cancel, &mut |_, _| {}))
}

fn copy_with(
    client: &mut Client,
    inner: &str,
    cancel: &Cancel,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(tempfile::TempDir, PathBuf)> {
    let folder = tempfile::Builder::new()
        .prefix("ferret-server-")
        .tempdir()
        .map_err(other)?;
    let moved = download_with(client, &[inner.to_owned()], folder.path(), cancel, progress)?;
    let file = std::fs::read_dir(folder.path())
        .map_err(other)?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_file());
    match file {
        Some(file) if moved.files == 1 => Ok((folder, file)),
        _ => Err(NetError::Other(tr("It is not on the server any more.").to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_go_and_come_back() {
        let p = Profile::parse("sftp://ana@nas:2222/srv/a").unwrap();
        let base = base_of(&p);
        assert_eq!(base, "sftp://ana@nas:2222");
        let path = address(&base, "srv/a b/ñ.txt");
        assert_eq!(split(&path), Some((base.clone(), "srv/a b/ñ.txt".into())));
        assert_eq!(split(&path.join("x")).unwrap().1, "srv/a b/ñ.txt/x");
        assert_eq!(split(&address(&base, "")), Some((base, String::new())));
        for real in [
            "/home/ana",
            "C:\\x",
            "sftp",
            "sftp:x",
            "relative/sftp://x",
            "smb://nas/x",
        ] {
            assert_eq!(split(Path::new(real)), None, "{real}");
        }
    }

    #[test]
    fn names_of_a_server_are_not_trusted() {
        for bad in ["", ".", "..", "../x", "a/b", "a\r\nDELE x", "a\0"] {
            assert!(!good_name(bad), "{bad:?}");
        }
        assert!(good_name("ñ (2).txt") && good_name("...") && good_name("-rf"));
        let item = |name: &str| Item {
            name: name.into(),
            is_dir: false,
            is_symlink: false,
            size: 0,
            modified: None,
        };
        let taken = [item("a.txt"), item("A (2).txt"), item("b")];
        assert_eq!(free_name(&taken, "a.txt"), "a (3).txt");
        assert_eq!(free_name(&taken, "b"), "b (2)");
        assert_eq!(free_name(&taken, "c"), "c");
    }

    #[test]
    fn a_server_that_is_not_connected_says_so() {
        assert_eq!(list("sftp://nobody@nowhere", ""), Err(NetError::NotConnected));
        let login = Login::new(
            Profile::parse("sftp://a@127.0.0.1:1/").unwrap(),
            "x",
            Duration::from_secs(5),
        );
        assert!(matches!(connect(login), Err(NetError::Other(_))));
        let login = Login::new(
            Profile::parse("ftp://a@127.0.0.1:1/").unwrap(),
            "x",
            Duration::from_secs(5),
        );
        assert!(matches!(connect(login), Err(NetError::Other(_))));
    }
}
