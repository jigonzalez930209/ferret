//! Ferret as the program that opens the folders, on Linux and on Windows. It can always be
//! given back.

/// Whether this system can be told.
pub const CAN: bool = cfg!(any(target_os = "linux", windows));

#[cfg(target_os = "linux")]
mod system {
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    use crate::i18n::tr;

    const DESKTOP: &str = "ferret-rs.desktop";
    const FOLDER: &str = "inode/directory";

    fn ask(tool: &Path, args: &[&str]) -> Result<String, String> {
        let out = Command::new(tool)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    /// Where the desktop looks for programs.
    fn data_dirs() -> Vec<PathBuf> {
        let system = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
        let system = if system.is_empty() {
            "/usr/local/share:/usr/share".to_owned()
        } else {
            system
        };
        let shared = system.split(':').filter(|s| !s.is_empty()).map(PathBuf::from);
        dirs::data_dir().into_iter().chain(shared).collect()
    }

    pub fn is_default() -> bool {
        ask(Path::new("xdg-mime"), &["query", "default", FOLDER]).is_ok_and(|now| now == DESKTOP)
    }

    /// Where the program that had the folders before is written down.
    fn kept() -> Option<PathBuf> {
        crate::settings::config_dir().map(|d| d.join("folders-before"))
    }

    pub fn make_default() -> Result<(), String> {
        let before = make_with(Path::new("xdg-mime"), &data_dirs())?;
        // A second time would only keep Ferret itself. Without it, one is looked for.
        if before != DESKTOP
            && let Some(file) = kept()
        {
            let _ = std::fs::write(file, before);
        }
        // The folders are open already without it: it is only said.
        if let (Some(data), Ok(exe)) = (dirs::data_dir(), crate::platform::this_program()) {
            match crate::show_items::install(&data, &exe) {
                Ok(()) => crate::show_items::tell_bus(),
                Err(e) => log::warn!("other programs will not show their files in Ferret: {e}"),
            }
        }
        Ok(())
    }

    pub fn give_back() -> Result<(), String> {
        if let Some(data) = dirs::data_dir() {
            let _ = crate::show_items::remove(&data);
            crate::show_items::tell_bus();
        }
        // Never what another program has now.
        if !is_default() {
            return Ok(());
        }
        let before = kept().and_then(|file| std::fs::read_to_string(file).ok());
        give_with(Path::new("xdg-mime"), &data_dirs(), before.unwrap_or_default().trim())
    }

    fn installed(dirs: &[PathBuf], desktop: &str) -> bool {
        dirs.iter().any(|d| d.join("applications").join(desktop).is_file())
    }

    /// Says which program had the folders before.
    fn make_with(tool: &Path, dirs: &[PathBuf]) -> Result<String, String> {
        // Without its entry the desktop would be left with no program for the folders.
        if !installed(dirs, DESKTOP) {
            let text = tr("Install Ferret first (.deb, .rpm or AUR): this copy is not in the menu of programs.");
            return Err(text.into());
        }
        let before = ask(tool, &["query", "default", FOLDER]).unwrap_or_default();
        ask(tool, &["default", DESKTOP, FOLDER])?;
        if ask(tool, &["query", "default", FOLDER])? != DESKTOP {
            return Err(tr("The desktop kept its own file manager.").into());
        }
        Ok(before)
    }

    fn give_with(tool: &Path, dirs: &[PathBuf], before: &str) -> Result<(), String> {
        let known = [
            "org.gnome.Nautilus",
            "org.kde.dolphin",
            "nemo",
            "thunar",
            "pcmanfm",
            "caja",
        ];
        let known = known.iter().map(|k| format!("{k}.desktop"));
        let next = std::iter::once(before.to_owned())
            .chain(known)
            .find(|d| d != DESKTOP && d.ends_with(".desktop") && installed(dirs, d))
            .ok_or_else(|| tr("There is no other file manager installed.").to_owned())?;
        ask(tool, &["default", &next, FOLDER]).map(|_| ())
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    mod tests {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        #[test]
        fn asks_the_desktop_only_when_ferret_is_installed() {
            let tmp = tempfile::tempdir().unwrap();
            let tool = tmp.path().join("xdg-mime");
            let kept = tmp.path().join("kept");
            std::fs::write(&kept, "nemo.desktop\n").unwrap();
            let script = format!(
                "#!/bin/sh\nif [ \"$1\" = default ]; then echo \"$2\" > '{0}'; else cat '{0}'; fi\n",
                kept.display()
            );
            std::fs::write(&tool, script).unwrap();
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
            let dirs = [tmp.path().join("share")];
            let now = || std::fs::read_to_string(&kept).unwrap().trim().to_owned();
            assert!(make_with(&tool, &dirs).is_err());
            assert_eq!(now(), "nemo.desktop", "nothing was changed");
            let programs = dirs[0].join("applications");
            std::fs::create_dir_all(&programs).unwrap();
            std::fs::write(programs.join(DESKTOP), "").unwrap();
            assert_eq!(make_with(&tool, &dirs).unwrap(), "nemo.desktop");
            assert_eq!(now(), DESKTOP);
            assert!(give_with(&tool, &dirs, "nemo.desktop").is_err(), "it is not there");
            std::fs::write(programs.join("nemo.desktop"), "").unwrap();
            give_with(&tool, &dirs, "nemo.desktop").unwrap();
            assert_eq!(now(), "nemo.desktop");
        }
    }
}

/// Windows has no option for it. What opens a folder is a "verb" of the registry, and Win+E
/// another: both can be the user's own, without being administrator.
#[cfg(windows)]
mod system {
    use std::io;
    use std::path::Path;

    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    const VERB: &str = "ferret";
    const KINDS: [&str; 2] = ["Directory", "Drive"];
    /// What Win+E opens.
    const WIN_E: &str = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow";
    const CLASSES: &str = r"Software\Classes";
    const KEPT: &str = r"Software\Ferret\Before";

    fn user() -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER)
    }

    pub fn is_default() -> bool {
        has(&user())
    }

    pub fn make_default() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        // Halfway it would be worse than before.
        make(&user(), &exe).map_err(|e| {
            let _ = undo(&user());
            e.to_string()
        })
    }

    pub fn give_back() -> Result<(), String> {
        undo(&user()).map_err(|e| e.to_string())
    }

    pub fn is_this_copy() -> bool {
        let command = user().open_subkey(format!(r"{CLASSES}\Directory\shell\{VERB}\command"));
        let command = command.and_then(|c| c.get_value::<String, _>("")).unwrap_or_default();
        std::env::current_exe().is_ok_and(|exe| {
            let exe = exe.display().to_string().to_lowercase();
            command.to_lowercase().contains(exe.trim_start_matches(r"\\?\"))
        })
    }

    fn verb_of(root: &RegKey, kind: &str) -> Option<String> {
        let shell = root.open_subkey(format!(r"{CLASSES}\{kind}\shell")).ok()?;
        shell.get_value::<String, _>("").ok()
    }

    fn has(root: &RegKey) -> bool {
        KINDS.iter().all(|kind| verb_of(root, kind).as_deref() == Some(VERB))
    }

    fn make(root: &RegKey, exe: &Path) -> io::Result<()> {
        let exe = exe.display().to_string();
        let exe = exe.strip_prefix(r"\\?\").unwrap_or(&exe);
        let (kept, _) = root.create_subkey(KEPT)?;
        for kind in KINDS {
            let before = verb_of(root, kind).filter(|v| v != VERB);
            if let Some(before) = before {
                kept.set_value(kind, &before)?;
            }
            let (verb, _) = root.create_subkey(format!(r"{CLASSES}\{kind}\shell\{VERB}"))?;
            verb.set_value("", &"Ferret")?;
            verb.set_value("Icon", &format!("\"{exe}\",0"))?;
            let (command, _) = verb.create_subkey("command")?;
            command.set_value("", &format!("\"{exe}\" \"%1\""))?;
            // Last: until here nothing has changed for who opens a folder.
            let (shell, _) = root.create_subkey(format!(r"{CLASSES}\{kind}\shell"))?;
            shell.set_value("", &VERB)?;
        }
        let (command, _) = root.create_subkey(format!(r"{CLASSES}\{WIN_E}\command"))?;
        command.set_value("", &format!("\"{exe}\""))?;
        // Without it, empty, Windows goes on with its own.
        command.set_value("DelegateExecute", &"")
    }

    fn undo(root: &RegKey) -> io::Result<()> {
        let kept = root.open_subkey(KEPT).ok();
        for kind in KINDS {
            let path = format!(r"{CLASSES}\{kind}\shell");
            // Another program may have taken its place since: then it stays.
            if verb_of(root, kind).as_deref() == Some(VERB) {
                let (shell, _) = root.create_subkey(&path)?;
                match kept.as_ref().and_then(|k| k.get_value::<String, _>(kind).ok()) {
                    Some(before) => shell.set_value("", &before)?,
                    None => gone(shell.delete_value(""))?,
                }
            }
            gone(root.delete_subkey_all(format!(r"{path}\{VERB}")))?;
        }
        let win_e = format!(r"{CLASSES}\{WIN_E}");
        let command = root.open_subkey(format!(r"{win_e}\command"));
        let ours = command
            .and_then(|c| c.get_value::<String, _>(""))
            .is_ok_and(|c| c.to_lowercase().contains("ferret-rs"));
        if ours {
            gone(root.delete_subkey_all(win_e))?;
        }
        gone(root.delete_subkey_all(KEPT))
    }

    /// What is not there is already as it has to be.
    fn gone(result: io::Result<()>) -> io::Result<()> {
        match result {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    mod tests {
        use super::*;

        #[test]
        fn taken_and_given_back() {
            // A corner of its own of the registry, not the real one.
            let name = format!(r"Software\FerretTest{}", std::process::id());
            let (root, _) = user().create_subkey(&name).unwrap();
            let (shell, _) = root.create_subkey(format!(r"{CLASSES}\Drive\shell")).unwrap();
            shell.set_value("", &"other").unwrap();
            let exe = Path::new(r"C:\Program Files\Ferret\ferret-rs.exe");
            make(&root, exe).unwrap();
            // A second time does not lose what was before.
            make(&root, exe).unwrap();
            assert!(has(&root));
            let command = |path: String| -> String { root.open_subkey(path).unwrap().get_value("").unwrap() };
            let folder = command(format!(r"{CLASSES}\Directory\shell\{VERB}\command"));
            assert_eq!(folder, r#""C:\Program Files\Ferret\ferret-rs.exe" "%1""#);
            undo(&root).unwrap();
            assert!(!has(&root));
            assert_eq!(verb_of(&root, "Drive").as_deref(), Some("other"));
            assert_eq!(verb_of(&root, "Directory"), None);
            assert!(root.open_subkey(format!(r"{CLASSES}\{WIN_E}")).is_err());
            assert!(root.open_subkey(format!(r"{CLASSES}\Directory\shell\{VERB}")).is_err());
            undo(&root).unwrap();
            user().delete_subkey_all(&name).unwrap();
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod system {
    pub fn is_default() -> bool {
        false
    }
    pub fn make_default() -> Result<(), String> {
        Err(crate::i18n::tr("Not on this system").into())
    }
    pub fn give_back() -> Result<(), String> {
        Err(crate::i18n::tr("Not on this system").into())
    }
}

pub use system::{give_back, is_default, make_default};

/// Whether the Open and Save window of the other programs can be chosen here.
pub const CAN_TAKE_FILE_WINDOW: bool = cfg!(target_os = "linux");

/// Ferret as the window with which the other programs open and save.
#[cfg(target_os = "linux")]
pub fn take_file_window() -> Result<(), String> {
    crate::file_portal::take()
}

#[cfg(not(target_os = "linux"))]
pub fn take_file_window() -> Result<(), String> {
    Err(crate::i18n::tr("This system does not let its Open and Save window be changed.").into())
}

/// Writes again what Ferret registered when the program it names is not there any more: moved,
/// removed, or written down wrong by an earlier version.
pub fn repair() {
    #[cfg(target_os = "linux")]
    {
        let Ok(program) = crate::platform::this_program() else {
            return;
        };
        if let Some(data) = dirs::data_dir()
            && crate::show_items::is_broken(&data)
            && crate::show_items::install(&data, &program).is_ok()
        {
            crate::show_items::tell_bus();
        }
        if crate::file_portal::is_broken()
            && let Err(e) = crate::file_portal::take()
        {
            log::warn!("the Open and Save window could not be repaired: {e}");
        }
    }
}

/// The one that there was.
pub fn give_back_file_window() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    crate::file_portal::give_back()?;
    Ok(())
}

/// This copy of Ferret goes away. Another one that has the folders keeps them.
pub fn leaving() -> Result<(), String> {
    #[cfg(windows)]
    if !system::is_this_copy() {
        return Ok(());
    }
    give_back_file_window()?;
    give_back()
}
