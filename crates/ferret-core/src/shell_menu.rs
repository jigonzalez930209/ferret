//! The entries that other programs add to the menu of the files on Windows. They are asked
//! to a second Ferret, so that one of them that hangs or breaks takes only that one with it.

use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub use ferret_confine::menu_wire::{ARGUMENT, Item, Question};
use ferret_confine::menu_wire::{Answer, Order};

/// Whether this system has such a menu.
pub const CAN: bool = cfg!(windows);
/// A program that takes longer to say its entries is left out.
const PATIENCE: Duration = Duration::from_secs(6);
/// What Ferret already has, by the names of Windows.
const OURS: [&str; 19] = [
    "open",
    "explore",
    "opennewwindow",
    "opennewprocess",
    "opennewtab",
    "cut",
    "copy",
    "paste",
    "pastelink",
    "undo",
    "redo",
    "refresh",
    "delete",
    "rename",
    "properties",
    "link",
    "copyaspath",
    // The favorites of the Explorer, that would be taken for those of Ferret.
    "pintohome",
    "pintohomefile",
];

/// The process that answers, from when it is asked until it is let go.
pub struct Session {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    answer: Receiver<Result<Vec<Item>, String>>,
    since: Instant,
    entries: Option<Vec<Item>>,
}

impl Session {
    /// Starts `program`, that is Ferret, and asks it for the menu of `question`. `wake` is
    /// called when the answer is here.
    pub fn open(program: &Path, question: &Question, wake: impl FnOnce() + Send + 'static) -> io::Result<Self> {
        let mut command = Command::new(program);
        command
            .arg(ARGUMENT)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        let mut stdin = child.stdin.take();
        let output = child.stdout.take();
        let (told, answer) = mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let read = output.map(|out| BufReader::new(out).read_line(&mut line));
            let said = match (read, serde_json::from_str::<Answer>(&line)) {
                (Some(Ok(_)), Ok(Answer::Items(items))) => Ok(others(items)),
                (_, Ok(Answer::Failed(why))) => Err(why),
                _ => Err("the menu of Windows did not answer".to_owned()),
            };
            let _ = told.send(said);
            wake();
        });
        let sent = stdin
            .as_mut()
            .map_or_else(|| Err(io::Error::other("no input")), |to| say(to, question));
        let session = Self {
            child: Some(child),
            stdin,
            answer,
            since: Instant::now(),
            entries: None,
        };
        // Dropped with its process if it could not be asked.
        sent.map(|()| session)
    }

    /// The entries, when they are here. Empty if there are none or it went wrong.
    pub fn entries(&mut self) -> Option<&[Item]> {
        if self.entries.is_none() {
            match self.answer.try_recv() {
                Ok(Ok(items)) => self.entries = Some(items),
                Ok(Err(why)) => {
                    log::warn!("menu of Windows: {why}");
                    self.entries = Some(Vec::new());
                }
                Err(TryRecvError::Empty) if self.since.elapsed() < PATIENCE => {}
                Err(_) => {
                    log::warn!("menu of Windows: a program takes too long, it is left out");
                    self.stop();
                    self.entries = Some(Vec::new());
                }
            }
        }
        self.entries.as_deref()
    }

    /// Runs one entry. The process goes on by itself while what it opened is in sight.
    pub fn run(mut self, id: u32) -> io::Result<()> {
        let (Some(mut child), Some(mut stdin)) = (self.child.take(), self.stdin.take()) else {
            return Err(io::Error::other("the menu is gone"));
        };
        #[cfg(windows)]
        ferret_confine::shell_menu::allow_foreground(child.id());
        let sent = say(&mut stdin, &Order { run: id });
        std::thread::spawn(move || {
            // Its input stays open: closed, it would take it that Ferret is gone.
            let _ = child.wait();
            drop(stdin);
        });
        sent
    }

    fn stop(&mut self) {
        self.stdin = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

fn say(to: &mut ChildStdin, what: &impl serde::Serialize) -> io::Result<()> {
    let line = serde_json::to_string(what)?;
    writeln!(to, "{line}")?;
    to.flush()
}

/// The answer of the second Ferret, on its own input and output.
#[cfg(windows)]
pub fn serve() -> io::Result<()> {
    ferret_confine::shell_menu::serve(BufReader::new(io::stdin()), io::stdout().lock())
}

/// Without what Ferret has already, without the marks of Windows in the names, and without
/// lines or menus at the side that are left with nothing.
pub fn others(items: Vec<Item>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for mut item in items {
        if item.line {
            if out.last().is_some_and(|last| !last.line) {
                out.push(item);
            }
            continue;
        }
        if OURS.iter().any(|ours| item.verb.eq_ignore_ascii_case(ours)) {
            continue;
        }
        let had_children = !item.children.is_empty();
        item.children = others(std::mem::take(&mut item.children));
        item.label = plain(&item.label);
        if item.label.is_empty() || (had_children && item.children.is_empty()) {
            continue;
        }
        out.push(item);
    }
    if out.last().is_some_and(|last| last.line) {
        out.pop();
    }
    out
}

/// `Se&nd to\tCtrl+N` is `Send to`, and `A && B` is `A & B`.
fn plain(label: &str) -> String {
    let label = label.split('\t').next().unwrap_or_default();
    let mut out = String::with_capacity(label.len());
    let mut letters = label.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '&' => out.extend(letters.next()),
            other => out.push(other),
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::path::PathBuf;

    fn entry(id: u32, label: &str, verb: &str) -> Item {
        Item {
            id,
            label: label.to_owned(),
            verb: verb.to_owned(),
            enabled: true,
            ..Item::default()
        }
    }

    fn line() -> Item {
        Item {
            line: true,
            ..Item::default()
        }
    }

    #[test]
    fn only_what_others_add_is_left() {
        let folded = Item {
            children: vec![line(), entry(3, "Add to &archive…\tCtrl+A", "")],
            ..entry(2, "7-&Zip", "")
        };
        let emptied = Item {
            children: vec![entry(6, "&Copy", "Copy")],
            ..entry(5, "Edit", "")
        };
        let left = others(vec![
            entry(1, "&Open", "open"),
            line(),
            entry(8, "Add to &Favorites", "pintohomefile"),
            folded,
            line(),
            entry(4, "P&roperties", "Properties"),
            emptied,
            line(),
            entry(7, "Scan && clean", ""),
            line(),
        ]);
        let names: Vec<&str> = left.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(names, ["7-Zip", "", "Scan & clean"]);
        assert_eq!(left[0].children, vec![entry(3, "Add to archive…", "")]);
    }

    #[cfg(unix)]
    fn about(path: PathBuf) -> Question {
        Question {
            paths: vec![path],
            background: false,
        }
    }

    /// A program that answers like the second Ferret, and leaves what it is told in `heard`.
    #[cfg(unix)]
    fn program(dir: &Path, answer: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("menu.sh");
        let heard = dir.join("heard").display().to_string();
        let script = format!("#!/bin/sh\nread -r q\n{answer}\nread -r order && echo \"$order\" > '{heard}'\n");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    fn answered(session: &mut Session) -> Vec<Item> {
        let since = Instant::now();
        while session.entries().is_none() {
            assert!(since.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
        session.entries().unwrap().to_vec()
    }

    #[cfg(unix)]
    #[test]
    fn it_is_asked_and_told_what_to_run() {
        let dir = tempfile::tempdir().unwrap();
        let answer = r#"echo '{"items":[{"id":9,"label":"&Edit with Code","enabled":true}]}'"#;
        let program = program(dir.path(), answer);
        let mut session = Session::open(&program, &about(dir.path().join("a.txt")), || {}).unwrap();
        assert_eq!(answered(&mut session), vec![entry(9, "Edit with Code", "")]);
        session.run(9).unwrap();
        let heard = dir.path().join("heard");
        let since = Instant::now();
        while std::fs::read_to_string(&heard).unwrap_or_default().trim() != r#"{"run":9}"# {
            assert!(since.elapsed() < Duration::from_secs(20), "it was not told");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[cfg(unix)]
    #[test]
    fn one_that_breaks_gives_no_entries() {
        let dir = tempfile::tempdir().unwrap();
        let program = program(dir.path(), "exit 3");
        let mut session = Session::open(&program, &about(dir.path().to_path_buf()), || {}).unwrap();
        assert!(answered(&mut session).is_empty());
    }
}
