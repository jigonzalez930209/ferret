//! One operation as administrator, with the window in which the system asks for it. Ferret
//! itself never runs as administrator: the tools of the system do that operation, and end.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::i18n::tr;

/// Whether this system has a way to ask.
pub const CAN: bool = cfg!(any(target_os = "linux", windows));

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    Folder(PathBuf),
    File(PathBuf),
    Delete(Vec<PathBuf>),
    /// Each to its whole new path.
    Copy(Vec<(PathBuf, PathBuf)>),
    Move(Vec<(PathBuf, PathBuf)>),
}

/// Whether an operation failed for want of permission, by what it said.
pub fn denied(error: &str) -> bool {
    let said = [
        tr("Access denied"),
        "Permission denied",
        "Access is denied",
        "Operation not permitted",
    ];
    said.iter().any(|s| error.contains(s)) || error.contains("(os error 13)") || error.contains("(os error 5)")
}

/// There was something with that name: nothing is written over.
const TAKEN: i32 = 17;
/// The user may take some time to write a password.
const WAIT: Duration = Duration::from_secs(600);

impl Task {
    fn paths(&self) -> Vec<&Path> {
        match self {
            Self::Folder(p) | Self::File(p) => vec![p],
            Self::Delete(all) => all.iter().map(PathBuf::as_path).collect(),
            Self::Copy(pairs) | Self::Move(pairs) => {
                pairs.iter().flat_map(|(a, b)| [a.as_path(), b.as_path()]).collect()
            }
        }
    }

    /// Asks the system, and waits for it.
    pub fn run(&self) -> Result<(), String> {
        let paths = self.paths();
        // From another folder a relative path is another file.
        let odd = |p: &&&Path| !p.is_absolute() || p.parent().is_none();
        if paths.is_empty() || paths.iter().any(|p| odd(&p)) {
            return Err(tr("That cannot be done as administrator.").into());
        }
        let code = if cfg!(windows) {
            let mut command = Command::new("powershell");
            command.args(["-NoProfile", "-NonInteractive", "-Command", "-"]);
            let inside = windows_script(self);
            // Windows takes no longer order than this, once it is written its way.
            if inside.len() > 11_000 {
                return Err(tr("They are too many at once: choose their folder instead.").into());
            }
            let out = crate::remote::run_tool(command, &windows_asks(&inside), WAIT)?;
            if out.ok {
                Some(0)
            } else {
                out.text.trim().parse().ok().or(Some(1223))
            }
        } else {
            let mut command = Command::new("pkexec");
            command
                .args(["/bin/sh", "-c", unix_script(self), "ferret"])
                .args(&paths);
            let out = command.output().map_err(|e| e.to_string())?;
            let code = out.status.code();
            if !matches!(code, Some(0 | TAKEN | 126 | 127)) {
                let said = String::from_utf8_lossy(&out.stderr);
                return Err(said.trim().chars().take(400).collect());
            }
            code
        };
        match code {
            Some(0) => Ok(()),
            Some(TAKEN) => Err(tr("An item with that name already exists").into()),
            Some(126 | 127 | 1223) => Err(tr("The administrator's permission was not given.").into()),
            _ => Err(tr("The system could not do it, not even as administrator.").into()),
        }
    }
}

/// The paths come apart from the code, as arguments.
fn unix_script(task: &Task) -> &'static str {
    match task {
        Task::Folder(_) => "umask 022; [ -e \"$1\" ] || [ -L \"$1\" ] && exit 17; exec mkdir -- \"$1\"",
        // `-C`: it does not write over what is there.
        Task::File(_) => "umask 022; [ -e \"$1\" ] || [ -L \"$1\" ] && exit 17; set -C; : > \"$1\"",
        Task::Delete(_) => "exec rm -rf --one-file-system -- \"$@\"",
        // What is copied is of the administrator, as if they had done it.
        Task::Copy(_) => {
            "umask 022; while [ $# -gt 1 ]; do [ -e \"$2\" ] || [ -L \"$2\" ] && exit 17; \
             mkdir -p -- \"$(dirname -- \"$2\")\" && \
             cp -RPnT --preserve=mode,timestamps -- \"$1\" \"$2\" || exit 1; shift 2; done"
        }
        Task::Move(_) => {
            "umask 022; while [ $# -gt 1 ]; do [ -e \"$2\" ] || [ -L \"$2\" ] && exit 17; \
             mkdir -p -- \"$(dirname -- \"$2\")\" && mv -nT -- \"$1\" \"$2\" || exit 1; shift 2; done"
        }
    }
}

/// Between simple quotes nothing is code but the quote, and PowerShell takes several as one.
fn quoted(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let mut out = String::from("'");
    for c in text.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

fn windows_script(task: &Task) -> String {
    let mut out = String::from("$ErrorActionPreference='Stop';try{");
    let free = |p: &Path| format!("if(Test-Path -LiteralPath {}){{exit {TAKEN}}};", quoted(p));
    let made = |p: &Path, kind: &str| format!("{}[void](New-Item -Path {} -ItemType {kind});", free(p), quoted(p));
    let pairs = |pairs: &[(PathBuf, PathBuf)], tool: &str| -> String {
        let one = |(from, to): &(PathBuf, PathBuf)| {
            let folder = to.parent().map(quoted).unwrap_or_default();
            format!(
                "{}[void][IO.Directory]::CreateDirectory({folder});{tool} -LiteralPath {} -Destination {};",
                free(to),
                quoted(from),
                quoted(to)
            )
        };
        pairs.iter().map(one).collect()
    };
    let steps = match task {
        // `New-Item` reads marks in a path; these two do not.
        Task::Folder(p) => format!("{}[void][IO.Directory]::CreateDirectory({});", free(p), quoted(p)),
        Task::File(p) if p.to_string_lossy().contains(['[', '*', '?', '`']) => {
            format!("{}[IO.File]::Open({},'CreateNew').Close();", free(p), quoted(p))
        }
        Task::File(p) => made(p, "File"),
        Task::Delete(all) => all
            .iter()
            .map(|p| format!("Remove-Item -LiteralPath {} -Recurse -Force;", quoted(p)))
            .collect(),
        Task::Copy(all) => pairs(all, "Copy-Item -Recurse"),
        Task::Move(all) => pairs(all, "Move-Item"),
    };
    out.push_str(&steps);
    out.push_str("exit 0}catch{exit 1}");
    out
}

/// What asks for the permission and says how it ended. Windows says 1223 when it is refused.
fn windows_asks(inside: &str) -> String {
    let inside = crate::os_servers::powershell_text(inside);
    format!(
        "$ErrorActionPreference='Stop'\n\
         $code=[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes({inside}))\n\
         try{{$p=Start-Process powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden \
         -ArgumentList '-NoProfile','-NonInteractive','-EncodedCommand',$code;$end=$p.ExitCode}}catch{{$end=1223}}\n\
         Write-Output $end\nexit $end\n"
    )
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::fs;

    /// The same script, without being administrator.
    fn run(task: &Task) -> Option<i32> {
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", unix_script(task), "ferret"]).args(task.paths());
        shell.output().ok()?.status.code()
    }

    #[test]
    fn the_scripts_do_it_and_write_over_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        // A name that would be an order, if it was read as code.
        let at = |n: &str| tmp.path().join(n);
        let odd = at("-rf $(touch x) 'a' \"b\"");
        assert_eq!(run(&Task::Folder(odd.clone())), Some(0));
        assert!(odd.is_dir());
        assert_eq!(run(&Task::File(at("new"))), Some(0));
        fs::write(at("new"), "mine").unwrap();
        for again in [Task::File(at("new")), Task::Folder(at("new"))] {
            assert_eq!(run(&again), Some(TAKEN));
        }
        let pair = |a: &str, b: &str| vec![(at(a), at(b))];
        assert_eq!(run(&Task::Copy(pair("new", "deep/er/copy"))), Some(0));
        assert_eq!(fs::read_to_string(at("deep/er/copy")).unwrap(), "mine");
        fs::write(at("other"), "other").unwrap();
        assert_eq!(run(&Task::Copy(pair("other", "new"))), Some(TAKEN));
        assert_eq!(run(&Task::Move(pair("other", "new"))), Some(TAKEN));
        assert_eq!(fs::read_to_string(at("new")).unwrap(), "mine");
        assert_eq!(run(&Task::Move(pair("deep", "moved"))), Some(0));
        assert!(at("moved/er/copy").exists() && !at("deep").exists());
        assert_eq!(run(&Task::Delete(vec![odd.clone(), at("moved")])), Some(0));
        assert!(!odd.exists() && !at("moved").exists() && at("new").exists());
    }

    #[test]
    fn what_is_not_a_whole_path_is_refused() {
        for bad in ["a/b", "", "/"] {
            assert!(Task::Delete(vec![bad.into()]).run().is_err(), "{bad}");
        }
        assert!(Task::Delete(Vec::new()).run().is_err());
    }

    #[test]
    fn a_name_is_never_code_in_windows() {
        let task = Task::Delete(vec![r"C:\it's ’;calc".into()]);
        let script = windows_script(&task);
        assert!(script.contains(r"-LiteralPath 'C:\it''s ’’;calc' -Recurse"), "{script}");
        assert!(denied("/etc/x: Permission denied (os error 13)") && !denied("The disk is full"));
    }
}
