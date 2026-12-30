//! The terminals of this computer, and which one opens.
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use crate::i18n::tr;

pub struct Terminal {
    /// Its program, which is what the settings keep.
    pub id: &'static str,
    pub name: &'static str,
    /// What goes before the folder. Without it, the folder is only the one it starts in.
    args: &'static [&'static str],
    /// Windows: a program without a window of its own needs a new one.
    #[cfg(windows)]
    console: bool,
}

const fn window(id: &'static str, name: &'static str, args: &'static [&'static str]) -> Terminal {
    Terminal {
        id,
        name,
        args,
        #[cfg(windows)]
        console: false,
    }
}

#[cfg(windows)]
const KNOWN: &[Terminal] = &[
    window("wt", "Windows Terminal", &["-d"]),
    Terminal {
        id: "pwsh",
        name: "PowerShell 7",
        args: &[],
        console: true,
    },
    Terminal {
        id: "powershell",
        name: "Windows PowerShell",
        args: &[],
        console: true,
    },
    Terminal {
        id: "cmd",
        name: "Command Prompt",
        args: &[],
        console: true,
    },
    window("wezterm-gui", "WezTerm", &["start", "--cwd"]),
    window("alacritty", "Alacritty", &["--working-directory"]),
];

#[cfg(target_os = "macos")]
const KNOWN: &[Terminal] = &[window("open", "Terminal", &["-a", "Terminal"])];

#[cfg(all(unix, not(target_os = "macos")))]
const KNOWN: &[Terminal] = &[
    window("ptyxis", "Ptyxis", &["--tab", "--working-directory"]),
    window("kgx", "GNOME Console", &["--tab", "--working-directory"]),
    window("gnome-terminal", "GNOME Terminal", &["--working-directory"]),
    window("konsole", "Konsole", &["--new-tab", "--workdir"]),
    window("xfce4-terminal", "Xfce Terminal", &["--tab", "--working-directory"]),
    window("ghostty", "Ghostty", &[]),
    window("kitty", "Kitty", &["--directory"]),
    window("alacritty", "Alacritty", &["--working-directory"]),
    window("wezterm", "WezTerm", &["start", "--cwd"]),
    window("foot", "Foot", &[]),
    window("tilix", "Tilix", &["--working-directory"]),
    window("terminator", "Terminator", &["--working-directory"]),
    window("mate-terminal", "MATE Terminal", &["--working-directory"]),
    window("xterm", "XTerm", &[]),
];

/// The program with this name, in the folders where the system looks for programs.
fn find(id: &str) -> Option<PathBuf> {
    let file = format!("{id}{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH")?;
    // `symlink_metadata`: `wt` is a kind of link that Windows does not let follow.
    std::env::split_paths(&path)
        .map(|dir| dir.join(&file))
        .find(|p| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir()))
}

/// Those that are here. It looks at the disk the first time.
pub fn installed() -> &'static [&'static Terminal] {
    static HERE: OnceLock<Vec<&'static Terminal>> = OnceLock::new();
    HERE.get_or_init(|| KNOWN.iter().filter(|t| find(t.id).is_some()).collect())
}

fn command(terminal: &Terminal, dir: &Path) -> Command {
    let mut command = Command::new(terminal.id);
    command.current_dir(dir);
    if !terminal.args.is_empty() {
        command.args(terminal.args).arg(dir);
    }
    #[cfg(windows)]
    if terminal.console {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x10;
        command.creation_flags(CREATE_NEW_CONSOLE);
    }
    command
}

/// Opens a terminal in `dir`: the `chosen` one, or the first that opens when it is empty or it
/// is not here any more.
pub fn open(dir: &Path, chosen: &str) -> io::Result<()> {
    if !dir.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, tr("not a folder")));
    }
    let start = |mut command: Command| {
        let child = command.spawn();
        child.map(|mut child| {
            // Somebody has to wait for it, or it stays in the list of programs when it ends.
            let _ = std::thread::Builder::new()
                .name("ferret-terminal".into())
                .spawn(move || child.wait());
        })
    };
    let picked = KNOWN.iter().find(|t| t.id == chosen);
    if let Some(terminal) = picked
        && start(command(terminal, dir)).is_ok()
    {
        return Ok(());
    }
    if cfg!(all(unix, not(target_os = "macos")))
        && let Some(own) = std::env::var_os("TERMINAL").filter(|v| !v.is_empty())
    {
        let mut command = Command::new(own);
        command.current_dir(dir);
        if start(command).is_ok() {
            return Ok(());
        }
    }
    if KNOWN.iter().any(|t| start(command(t, dir)).is_ok()) {
        return Ok(());
    }
    let mut last = Command::new("x-terminal-emulator");
    last.current_dir(dir);
    start(last).map_err(|_| io::Error::new(io::ErrorKind::NotFound, tr("No terminal emulator found")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_is_not_there_opens_nothing() {
        let missing = std::env::temp_dir().join("ferret-nonexistent-terminal-dir-12345");
        assert!(open(&missing, "").is_err());
    }

    #[test]
    fn the_folder_goes_after_the_arguments() {
        for terminal in KNOWN {
            let command = command(terminal, Path::new("/a b"));
            let args: Vec<_> = command.get_args().collect();
            assert_eq!(args.is_empty(), terminal.args.is_empty(), "{}", terminal.id);
            assert!(args.last().is_none_or(|a| *a == "/a b"));
            assert_eq!(command.get_current_dir(), Some(Path::new("/a b")));
        }
        let mut ids: Vec<_> = KNOWN.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), KNOWN.len());
    }
}
