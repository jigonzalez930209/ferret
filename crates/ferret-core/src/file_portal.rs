//! The Open and Save window of the Linux programs that ask the desktop for it
//! (`org.freedesktop.impl.portal.FileChooser`). The desktop starts this process, which opens a
//! window of Ferret for each question and gives back what it answers.
//!
//! The user chooses it: one line in their own file of the portals. Taking it away leaves the one
//! that there was.
use std::collections::HashMap;
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use zbus::{OwnedObjectPath, OwnedVariant, Type, Variant};

use crate::chooser::{self, Answer, Choice, Filter, Request, Rule, What};

pub const NAME: &str = "org.freedesktop.impl.portal.desktop.ferret";
const PATH: &str = "/org/freedesktop/portal/desktop";
const CHOOSER: &str = "org.freedesktop.impl.portal.FileChooser";
/// The argument with which the bus starts it.
pub const ARGUMENT: &str = "--file-portal-service";
const IDLE: Duration = Duration::from_secs(30);
/// More than what any window can answer.
const MOST: u64 = 16 << 20;

type Options = HashMap<String, OwnedVariant>;
/// Zero when it went well, one when the user did not want, and two for any other end.
type Reply = (u32, HashMap<String, OwnedVariant>);
type RawFilter = (String, Vec<(u32, String)>);
type RawChoice = (String, String, Vec<(String, String)>, String);

fn option<T: TryFrom<OwnedVariant>>(options: &mut Options, key: &str) -> Option<T> {
    options.remove(key).and_then(|v| T::try_from(v).ok())
}

/// A path as the portal gives it: bytes that end in zero.
fn path_of(mut bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    let path = PathBuf::from(std::ffi::OsString::from_vec(bytes));
    // It goes on as text.
    (path.is_absolute() && path.to_str().is_some()).then_some(path)
}

fn filter_of((name, rules): RawFilter) -> Filter {
    let rule = |(kind, text): (u32, String)| match kind {
        0 => Rule::Name(text),
        _ => Rule::Kind(text),
    };
    Filter {
        name,
        rules: rules.into_iter().map(rule).collect(),
    }
}

fn raw_filter(filter: &Filter) -> RawFilter {
    let raw = |rule: &Rule| match rule {
        Rule::Name(text) => (0, text.clone()),
        Rule::Kind(text) => (1, text.clone()),
    };
    (filter.name.clone(), filter.rules.iter().map(raw).collect())
}

/// What the program asks, in the words of Ferret.
fn request_of(what: What, title: &str, mut options: Options) -> Request {
    let o = &mut options;
    let mut folder = option::<Vec<u8>>(o, "current_folder").and_then(path_of);
    let mut name = option::<String>(o, "current_name").unwrap_or_default();
    if let Some(file) = option::<Vec<u8>>(o, "current_file").and_then(path_of) {
        folder = file.parent().map(Path::to_path_buf);
        name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(name);
    }
    let mut filters: Vec<Filter> = option::<Vec<RawFilter>>(o, "filters")
        .unwrap_or_default()
        .into_iter()
        .map(filter_of)
        .collect();
    let mut filter = 0;
    if let Some(now) = option::<RawFilter>(o, "current_filter").map(filter_of) {
        filter = filters.iter().position(|f| *f == now).unwrap_or_else(|| {
            filters.push(now);
            filters.len() - 1
        });
    }
    let files = option::<Vec<Vec<u8>>>(o, "files").unwrap_or_default().into_iter();
    let files = files.map(|mut bytes| {
        bytes.retain(|b| *b != 0);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let choices = option::<Vec<RawChoice>>(o, "choices").unwrap_or_default().into_iter();
    Request {
        what,
        title: title.to_owned(),
        // The letter of the keyboard is written with a low line before it.
        accept: option::<String>(o, "accept_label").map(|a| a.replace('_', "")),
        multiple: option(o, "multiple").unwrap_or_default(),
        folders: what == What::SaveMany || option(o, "directory").unwrap_or_default(),
        folder,
        name,
        files: files.collect(),
        filters,
        filter,
        choices: choices
            .map(|(id, label, options, value)| Choice {
                id,
                label,
                options,
                value,
            })
            .collect(),
    }
}

fn owned<'a, T: Into<Variant<'a>> + Type>(value: T) -> Option<OwnedVariant> {
    OwnedVariant::try_from(value.into()).ok()
}

fn reply_of(request: &Request, answer: Answer) -> Reply {
    if answer.uris.is_empty() {
        return (1, HashMap::new());
    }
    let choices: Vec<(String, String)> = answer.choices.into_iter().collect();
    let filter = answer.filter.and_then(|i| request.filters.get(i)).map(raw_filter);
    let all = [
        ("uris", owned(answer.uris)),
        ("choices", owned(choices)),
        ("current_filter", filter.and_then(owned)),
        ("writable", (request.what == What::Open).then(|| owned(true)).flatten()),
    ];
    let known = all.into_iter().filter_map(|(k, v)| Some((k.to_owned(), v?)));
    (0, known.collect())
}

/// While a question is open the program can take it back.
struct Question {
    closed: Arc<tokio::sync::Notify>,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl Question {
    fn close(&self) {
        self.closed.notify_one();
    }
}

struct Service {
    program: PathBuf,
    began: Instant,
    /// Milliseconds after `began` of the last thing done.
    last: Arc<AtomicU64>,
    open: Arc<AtomicU64>,
}

impl Service {
    fn now(&self) {
        let now = self.began.elapsed().as_millis();
        self.last
            .store(u64::try_from(now).unwrap_or(u64::MAX), Ordering::Relaxed);
    }

    async fn ask(&self, server: &zbus::ObjectServer, handle: OwnedObjectPath, request: Request) -> Reply {
        self.open.fetch_add(1, Ordering::Relaxed);
        let closed = Arc::new(tokio::sync::Notify::new());
        let question = Question { closed: closed.clone() };
        let _ = server.at(&handle, question).await;
        let answer = tokio::select! {
            answer = window(&self.program, &request) => answer,
            () = closed.notified() => Err("the program took it back".into()),
        };
        let _ = server.remove::<Question, _>(&handle).await;
        self.now();
        self.open.fetch_sub(1, Ordering::Relaxed);
        match answer {
            Ok(answer) => reply_of(&request, answer),
            Err(e) => {
                log::warn!("no file was chosen: {e}");
                (2, HashMap::new())
            }
        }
    }
}

/// The window of a question. It goes if nobody waits for it.
struct Window(Option<Child>);

impl Drop for Window {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Opens a window for the question and waits for what it says. The bus has its own threads, so
/// another one does the reading.
async fn window(program: &Path, request: &Request) -> Result<Answer, String> {
    let text = |e: std::io::Error| e.to_string();
    let mut child = Command::new(program)
        .arg(chooser::ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(text)?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let mut window = Window(Some(child));
    let asked = serde_json::to_string(request).map_err(|e| e.to_string())?;
    let (tell, told) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .spawn(move || {
            let talk = || {
                stdin.ok_or(ErrorKind::BrokenPipe)?.write_all(asked.as_bytes())?;
                let mut answer = String::new();
                let stdout = stdout.ok_or(ErrorKind::BrokenPipe)?;
                stdout.take(MOST).read_to_string(&mut answer)?;
                Ok(answer)
            };
            let _ = tell.send(talk());
        })
        .map_err(text)?;
    let answer = told.await.map_err(|e| e.to_string())?.map_err(text)?;
    // It has said it: it ends alone.
    if let Some(mut child) = window.0.take() {
        let _ = std::thread::Builder::new().spawn(move || child.wait());
    }
    serde_json::from_str(answer.trim()).map_err(|e| e.to_string())
}

#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl Service {
    async fn open_file(
        &self,
        handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        options: Options,
        #[zbus(object_server)] server: &zbus::ObjectServer,
    ) -> Reply {
        self.ask(server, handle, request_of(What::Open, &title, options)).await
    }

    async fn save_file(
        &self,
        handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        options: Options,
        #[zbus(object_server)] server: &zbus::ObjectServer,
    ) -> Reply {
        self.ask(server, handle, request_of(What::Save, &title, options)).await
    }

    async fn save_files(
        &self,
        handle: OwnedObjectPath,
        _app_id: String,
        _parent_window: String,
        title: String,
        options: Options,
        #[zbus(object_server)] server: &zbus::ObjectServer,
    ) -> Reply {
        self.ask(server, handle, request_of(What::SaveMany, &title, options))
            .await
    }
}

/// Answers until nobody has asked for a while.
pub fn serve(program: &Path) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let (last, open) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let began = Instant::now();
    let service = Service {
        program: program.to_path_buf(),
        began,
        last: last.clone(),
        open: open.clone(),
    };
    runtime.block_on(async {
        let _line = async {
            zbus::connection::Builder::session()
                .serve_at(PATH, service)
                .name(NAME)
                .build()
                .await
        }
        .await
        .map_err(|e: zbus::Error| e.to_string())?;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let last = Duration::from_millis(last.load(Ordering::Relaxed));
            if open.load(Ordering::Relaxed) == 0 && began.elapsed() > last + IDLE {
                return Ok(());
            }
        }
    })
}

/// The first line of the files that Ferret writes, to know them again.
const OURS: &str = "# Written by Ferret";

/// Where things are. The tests have others.
struct Places {
    /// `~/.local/share` and `~/.config`.
    data: PathBuf,
    config: PathBuf,
    /// The folders of the system that may have a file of the portals, in their order.
    system: Vec<PathBuf>,
    /// `gnome`, `kde`…, as the desktop says them.
    desktops: Vec<String>,
    /// Where Ferret writes down the file that there was.
    kept: PathBuf,
}

impl Places {
    fn here() -> Option<Self> {
        let list = |name: &str, usual: &str| {
            let set = std::env::var(name).ok().filter(|s| !s.is_empty());
            let set = set.unwrap_or_else(|| usual.to_owned());
            set.split(':').map(PathBuf::from).collect::<Vec<_>>()
        };
        let config = list("XDG_CONFIG_DIRS", "/etc/xdg");
        let data = list("XDG_DATA_DIRS", "/usr/local/share:/usr/share");
        let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let etc = std::iter::once(PathBuf::from("/etc"));
        Some(Self {
            data: dirs::data_dir()?,
            config: dirs::config_dir()?,
            system: config.into_iter().chain(etc).chain(data).collect(),
            desktops: desktops
                .split(':')
                .filter(|d| !d.is_empty())
                .map(str::to_lowercase)
                .collect(),
            kept: crate::settings::config_dir()?.join("portals-before"),
        })
    }

    /// The names that the desktop looks for in each folder, in their order.
    fn names(&self) -> Vec<String> {
        let own = self.desktops.iter().map(|d| format!("{d}-portals.conf"));
        own.chain(["portals.conf".to_owned()]).collect()
    }

    /// The file of the portals in use: the first one is the only one that is read.
    fn in_use(&self) -> Option<PathBuf> {
        let folders = std::iter::once(&self.config).chain(&self.system);
        let files = folders.flat_map(|f| self.names().into_iter().map(|n| f.join("xdg-desktop-portal").join(n)));
        files.into_iter().find(|f| f.is_file())
    }

    fn portal(&self) -> PathBuf {
        self.data.join("xdg-desktop-portal/portals/ferret.portal")
    }

    fn service(&self) -> PathBuf {
        self.data.join("dbus-1/services").join(format!("{NAME}.service"))
    }

    fn is_ours(&self) -> bool {
        let text = self.in_use().and_then(|f| std::fs::read_to_string(f).ok());
        text.is_some_and(|t| {
            chosen(&t).is_some_and(|c| c.split(';').next().is_some_and(|first| first.trim() == "ferret"))
        })
    }

    fn take(&self, program: &Path) -> std::io::Result<()> {
        let program = program.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
        write(
            &self.service(),
            &format!("{OURS}\n[D-BUS Service]\nName={NAME}\nExec=\"{program}\" {ARGUMENT}\n"),
        )?;
        write(
            &self.portal(),
            &format!("{OURS}\n[portal]\nDBusName={NAME}\nInterfaces={CHOOSER};\nUseIn=ferret\n"),
        )?;
        // Already chosen: what names the program is written again, and that is all.
        if self.is_ours() {
            return Ok(());
        }
        let now = self.in_use();
        let text = match &now {
            Some(file) => std::fs::read_to_string(file)?,
            None => "[preferred]\ndefault=*\n".to_owned(),
        };
        // The one of the system stays: another with its name, in the folder of the user, is
        // read before it.
        let own = now.as_deref().filter(|f| f.starts_with(&self.config));
        let name = now
            .as_deref()
            .and_then(Path::file_name)
            .unwrap_or("portals.conf".as_ref());
        let target = self.config.join("xdg-desktop-portal").join(name);
        if own.is_some() {
            write(&self.kept, &text)?;
        } else {
            let _ = std::fs::remove_file(&self.kept);
        }
        // Last: until here nothing has changed.
        write(&target, &with_ferret(&text))
    }

    fn give_back(&self) -> std::io::Result<()> {
        if self.is_ours()
            && let Some(file) = self.in_use().filter(|f| f.starts_with(&self.config))
        {
            match std::fs::read_to_string(&self.kept) {
                Ok(before) => write(&file, &before)?,
                Err(_) => std::fs::remove_file(&file)?,
            }
            let _ = std::fs::remove_file(&self.kept);
        }
        for file in [self.portal(), self.service()] {
            if std::fs::read_to_string(&file).is_ok_and(|t| t.starts_with(OURS)) {
                std::fs::remove_file(&file)?;
            }
        }
        Ok(())
    }
}

fn write(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = file.with_extension("ferret-part");
    std::fs::write(&part, text)?;
    std::fs::rename(&part, file)
}

fn value_of<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let (k, v) = line.split_once('=')?;
    (k.trim() == key).then(|| v.trim())
}

/// Who opens the files now, or who does everything when it is not said.
fn chosen(text: &str) -> Option<&str> {
    let of = |key| text.lines().find_map(|l| value_of(l, key));
    of(CHOOSER).or_else(|| of("default"))
}

/// The same file, with Ferret first to open files. Whoever did it goes after: the desktop uses
/// it if Ferret is not there any more.
fn with_ferret(text: &str) -> String {
    let before = chosen(text).unwrap_or("*");
    let line = format!("{CHOOSER}=ferret;{before}");
    let mut out = String::new();
    let mut done = false;
    for l in text.lines().filter(|l| value_of(l, CHOOSER).is_none()) {
        out.push_str(l);
        out.push('\n');
        if l.trim() == "[preferred]" {
            out.push_str(&line);
            out.push('\n');
            done = true;
        }
    }
    if !done {
        out.push_str(&format!("[preferred]\n{line}\n"));
    }
    out
}

/// The portal reads its files when it starts: the desktop starts it again when it is asked.
fn restart() {
    let quiet = |command: &mut Command| {
        let done = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        done.status().is_ok_and(|s| s.success())
    };
    crate::show_items::tell_bus();
    let unit = "xdg-desktop-portal.service";
    if quiet(Command::new("systemctl").args(["--user", "try-restart", unit])) {
        return;
    }
    // Without systemd it is the bus that starts it, the next time that somebody asks.
    use crate::dbus::{At, Bus, Line};
    let at = At {
        service: "org.freedesktop.DBus",
        path: "/org/freedesktop/DBus",
        interface: "org.freedesktop.DBus",
    };
    let who = &("org.freedesktop.portal.Desktop",);
    let running = Line::open(Bus::Session).and_then(|line| {
        let wait = Duration::from_secs(3);
        line.call::<_, u32>(at, "GetConnectionUnixProcessID", who, wait)
    });
    if let Ok(pid) = running {
        quiet(Command::new("kill").arg(pid.to_string()));
    }
}

pub fn is_ours() -> bool {
    Places::here().is_some_and(|p| p.is_ours())
}

/// Whether it is chosen and the program that would answer is not there.
pub fn is_broken() -> bool {
    Places::here().is_some_and(|p| p.is_ours() && crate::show_items::names_nothing(&p.service()))
}

pub fn take() -> Result<(), String> {
    let program = crate::platform::this_program().map_err(|e| e.to_string())?;
    let places = Places::here().ok_or("no home")?;
    places.take(&program).map_err(|e| {
        let _ = places.give_back();
        e.to_string()
    })?;
    restart();
    Ok(())
}

pub fn give_back() -> Result<(), String> {
    let places = Places::here().ok_or("no home")?;
    places.give_back().map_err(|e| e.to_string())?;
    restart();
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn it_is_taken_and_given_back() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |p: &str| tmp.path().join(p);
        let places = Places {
            data: at("data"),
            config: at("config"),
            system: vec![at("usr")],
            desktops: vec!["ubuntu".into(), "gnome".into()],
            kept: at("kept"),
        };
        let shared = at("usr/xdg-desktop-portal/gnome-portals.conf");
        write(&shared, "[preferred]\ndefault=gnome;gtk;\nother=x;\n").unwrap();
        assert!(!places.is_ours());
        places.take(Path::new("/usr/bin/ferret-rs")).unwrap();
        assert!(places.is_ours());
        let mine = at("config/xdg-desktop-portal/gnome-portals.conf");
        let text = std::fs::read_to_string(&mine).unwrap();
        assert!(text.contains(&format!("{CHOOSER}=ferret;gnome;gtk;\n")), "{text}");
        assert!(
            text.contains("default=gnome;gtk;\nother=x;\n"),
            "the rest is as it was: {text}"
        );
        places.take(Path::new("/usr/bin/ferret-rs")).unwrap();
        assert_eq!(std::fs::read_to_string(&mine).unwrap(), text, "twice is once");
        places.take(Path::new("/elsewhere/ferret-rs")).unwrap();
        let service = std::fs::read_to_string(places.service()).unwrap();
        assert!(
            service.contains("/elsewhere/ferret-rs"),
            "taken again it follows the program"
        );
        places.give_back().unwrap();
        assert!(!mine.exists() && !places.portal().exists() && !places.service().exists());
        assert!(shared.exists());

        // The file of the user comes back as it was.
        let own = format!("[preferred]\ndefault=kde\n{CHOOSER}=gtk\n");
        write(&at("config/xdg-desktop-portal/portals.conf"), &own).unwrap();
        places.take(Path::new("/opt/ferret")).unwrap();
        let read = || std::fs::read_to_string(at("config/xdg-desktop-portal/portals.conf")).unwrap();
        assert_eq!(read().matches(CHOOSER).count(), 1);
        assert!(read().contains("=ferret;gtk\n"));
        places.give_back().unwrap();
        assert_eq!(read(), own);
    }

    #[test]
    fn the_words_of_the_portal() {
        let value = |v: Variant<'_>| OwnedVariant::try_from(v).unwrap();
        let png: RawFilter = ("Pictures".into(), vec![(0, "*.png".into()), (1, "image/jpeg".into())]);
        let all: RawFilter = ("All".into(), vec![(0, "*".into())]);
        let options = Options::from([
            ("current_file".to_owned(), value(b"/tmp/a b.png\0".to_vec().into())),
            ("filters".to_owned(), value(vec![all, png.clone()].into())),
            ("current_filter".to_owned(), value(png.clone().into())),
            ("accept_label".to_owned(), value("_Keep".into())),
            ("unknown".to_owned(), value(7u32.into())),
        ]);
        let request = request_of(What::Save, "Save it", options);
        assert_eq!(request.folder.as_deref(), Some(Path::new("/tmp")));
        assert_eq!((request.name.as_str(), request.filter), ("a b.png", 1));
        assert_eq!(request.accept.as_deref(), Some("Keep"));
        assert_eq!(reply_of(&request, Answer::default()).0, 1);
        let answer = Answer {
            uris: vec!["file:///tmp/x".into()],
            filter: Some(1),
            ..Default::default()
        };
        let (code, mut results) = reply_of(&request, answer);
        assert_eq!(code, 0);
        assert_eq!(option::<Vec<String>>(&mut results, "uris").unwrap(), ["file:///tmp/x"]);
        assert_eq!(option::<RawFilter>(&mut results, "current_filter"), Some(png));
    }
}
