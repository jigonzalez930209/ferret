//! "Show in folder" of other programs, on a Linux desktop: they ask it to whoever has the name
//! `org.freedesktop.FileManager1` on the bus of the user. The bus itself starts this process
//! when somebody asks, and it ends soon after.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const NAME: &str = "org.freedesktop.FileManager1";
const PATH: &str = "/org/freedesktop/FileManager1";
/// The argument with which the bus starts it.
pub const ARGUMENT: &str = "--show-items-service";
/// More windows than these at once are a mistake of who asks.
const MOST: usize = 8;
const IDLE: Duration = Duration::from_secs(20);

struct Service {
    program: PathBuf,
    began: Instant,
    /// Milliseconds after `began` of the last call.
    last: Arc<AtomicU64>,
}

impl Service {
    fn open(&self, what: Vec<PathBuf>, token: &str) {
        let now = self.began.elapsed().as_millis();
        self.last
            .store(u64::try_from(now).unwrap_or(u64::MAX), Ordering::Relaxed);
        for path in what.into_iter().take(MOST) {
            let mut command = Command::new(&self.program);
            command.arg(path);
            if !token.is_empty() {
                // With it the desktop lets the window come to the front.
                command
                    .env("XDG_ACTIVATION_TOKEN", token)
                    .env("DESKTOP_STARTUP_ID", token);
            }
            match command.spawn() {
                Ok(mut child) => {
                    let _ = std::thread::Builder::new().spawn(move || child.wait());
                }
                Err(e) => log::error!("cannot open a window: {e}"),
            }
        }
    }
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl Service {
    fn show_items(&self, uris: Vec<String>, startup_id: &str) {
        self.open(one_of_each(&uris), startup_id);
    }

    fn show_folders(&self, uris: Vec<String>, startup_id: &str) {
        self.open(uris.iter().filter_map(|u| path_of(u)).collect(), startup_id);
    }

    fn show_item_properties(&self, uris: Vec<String>, startup_id: &str) {
        self.open(one_of_each(&uris), startup_id);
    }
}

/// The path of a `file://` address, or of what is a path already.
pub fn path_of(uri: &str) -> Option<PathBuf> {
    let Some(rest) = uri.strip_prefix("file://") else {
        return uri.starts_with('/').then(|| PathBuf::from(uri));
    };
    // The computer may be before the path: `file://localhost/tmp`.
    let from = rest.find('/')?;
    let host = rest.get(..from)?;
    (host.is_empty() || host == "localhost" || !host.contains('.'))
        .then(|| PathBuf::from(crate::places::percent_decode(&rest[from..])))
}

/// The first item of each folder: a window shows one.
fn one_of_each(uris: &[String]) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut items = Vec::new();
    for path in uris.iter().filter_map(|u| path_of(u)) {
        let folder = path.parent().unwrap_or(&path).to_path_buf();
        if !folders.contains(&folder) {
            folders.push(folder);
            items.push(path);
        }
    }
    items
}

/// Answers until nobody has asked for a while.
pub fn serve(program: &Path) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let last = Arc::new(AtomicU64::new(0));
    let service = Service {
        program: program.to_path_buf(),
        began: Instant::now(),
        last: last.clone(),
    };
    let began = service.began;
    runtime.block_on(async {
        let text = |e: zbus::Error| e.to_string();
        let _line = zbus::connection::Builder::session()
            .serve_at(PATH, service)
            .name(NAME)
            .build()
            .await
            .map_err(text)?;
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let last = Duration::from_millis(last.load(Ordering::Relaxed));
            if began.elapsed() > last + IDLE {
                return Ok(());
            }
        }
    })
}

/// The first line of the file that Ferret writes, to know it again.
const OURS: &str = "# Written by Ferret";

fn file(data: &Path) -> PathBuf {
    data.join("dbus-1").join("services").join(format!("{NAME}.service"))
}

/// Has the bus start `program` for it. The one of another program stays.
pub fn install(data: &Path, program: &Path) -> std::io::Result<()> {
    let file = file(data);
    if std::fs::read_to_string(&file).is_ok_and(|t| !t.starts_with(OURS)) {
        return Ok(());
    }
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let program = program.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    let text = format!("{OURS}\n[D-BUS Service]\nName={NAME}\nExec=\"{program}\" {ARGUMENT}\n");
    std::fs::write(file, text)
}

/// Whether its file names a program that is not there.
pub fn is_broken(data: &Path) -> bool {
    names_nothing(&file(data))
}

/// A service file of Ferret whose program does not exist.
pub(crate) fn names_nothing(file: &Path) -> bool {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let exec = text.lines().find_map(|l| l.strip_prefix("Exec=\""));
    let program = exec.and_then(|l| l.rsplit_once('"')).map(|(p, _)| p);
    text.starts_with(OURS)
        && program.is_some_and(|p| !Path::new(&p.replace("\\\"", "\"").replace("\\\\", "\\")).is_file())
}

pub fn remove(data: &Path) -> std::io::Result<()> {
    let file = file(data);
    match std::fs::read_to_string(&file) {
        Ok(text) if text.starts_with(OURS) => std::fs::remove_file(file),
        _ => Ok(()),
    }
}

/// Some buses only look at those files when they are told.
pub fn tell_bus() {
    use crate::dbus::{At, Bus, Line};
    let at = At {
        service: "org.freedesktop.DBus",
        path: "/org/freedesktop/DBus",
        interface: "org.freedesktop.DBus",
    };
    if let Ok(line) = Line::open(Bus::Session) {
        let _: Result<(), _> = line.call(at, "ReloadConfig", &(), Duration::from_secs(3));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_and_each_folder_opens_once() {
        assert_eq!(path_of("file:///a%20b/%C3%B1.txt"), Some("/a b/ñ.txt".into()));
        assert_eq!(path_of("file://localhost/tmp"), Some("/tmp".into()));
        assert_eq!(path_of("/plain"), Some("/plain".into()));
        for bad in ["http://a.com/x", "file://a.com/x", "file://", "-rf", ""] {
            assert_eq!(path_of(bad), None, "{bad}");
        }
        let uris = ["file:///a/1", "file:///a/2", "file:///b/1"].map(String::from);
        assert_eq!(one_of_each(&uris), [PathBuf::from("/a/1"), "/b/1".into()]);
    }

    #[test]
    fn only_its_own_file_is_changed() {
        let tmp = tempfile::tempdir().unwrap();
        let written = || std::fs::read_to_string(file(tmp.path())).ok();
        install(tmp.path(), Path::new("/usr/bin/ferret-rs")).unwrap();
        let text = written().unwrap();
        assert!(
            text.contains("Exec=\"/usr/bin/ferret-rs\" --show-items-service\n"),
            "{text}"
        );
        // A program that is not there is noticed, one that is there is left.
        install(tmp.path(), Path::new("/nowhere/ferret-rs (deleted)")).unwrap();
        assert!(is_broken(tmp.path()));
        let real = tmp.path().join("ferret \"rs\"");
        std::fs::write(&real, "").unwrap();
        install(tmp.path(), &real).unwrap();
        assert!(!is_broken(tmp.path()));
        remove(tmp.path()).unwrap();
        assert_eq!(written(), None);
        assert!(!is_broken(tmp.path()));
        std::fs::write(file(tmp.path()), "[D-BUS Service]\nExec=other\n").unwrap();
        install(tmp.path(), Path::new("/usr/bin/ferret-rs")).unwrap();
        remove(tmp.path()).unwrap();
        assert_eq!(written().as_deref(), Some("[D-BUS Service]\nExec=other\n"));
    }
}
