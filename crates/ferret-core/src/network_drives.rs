//! Drives of Windows that are a folder on another computer, and the shared folders of a
//! computer.
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::places::{DriveKind, Volume};

fn net(args: &[&str]) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let mut cmd = Command::new("net");
    cmd.args(args);
    crate::platform::hide_console(&mut cmd);
    Some(String::from_utf8_lossy(&cmd.output().ok()?.stdout).into_owned())
}

/// `Z:` → `\\nas\music`. Empty on the other systems.
pub fn mapped() -> Vec<Volume> {
    let found = parse_net_use(&net(&["use"]).unwrap_or_default());
    let volume = |(drive, share): (String, String)| {
        let mount = PathBuf::from(format!("{drive}\\"));
        let (total, free) = crate::places::space(&mount).unwrap_or_default();
        Volume {
            label: share.rsplit('\\').next().unwrap_or(&share).to_owned(),
            mount,
            fs_type: "Network".into(),
            total,
            free,
            kind: DriveKind::Network,
            device: Some(share),
            ..Default::default()
        }
    };
    found.into_iter().map(volume).collect()
}

/// The drive letters and shares in the output of `net use`, whatever its language.
fn parse_net_use(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let at = line.find("\\\\")?;
            let drive = line[..at].split_whitespace().last()?;
            let letter = drive.strip_suffix(':').filter(|d| d.len() == 1 && d.is_ascii())?;
            // The network's name follows in its own column.
            let share = line[at..].split("  ").next()?.trim();
            // Servers of SSHFS-Win are among the network locations.
            if share.to_ascii_lowercase().starts_with("\\\\sshfs") {
                return None;
            }
            Some((format!("{}:", letter.to_ascii_uppercase()), share.to_owned()))
        })
        .collect()
}

/// The computer in `\\nas`, which has shared folders but no listing of its own.
fn server(path: &Path) -> Option<&str> {
    let host = path.to_str()?.trim_end_matches('\\').strip_prefix("\\\\")?;
    let plain = |c: char| c.is_alphanumeric() || "-_.:".contains(c);
    (!host.is_empty() && host.chars().all(plain)).then_some(host)
}

/// Shared folders of the computer `path` names (`\\nas`).
pub fn shares(path: &Path) -> Option<Vec<PathBuf>> {
    let name = format!("\\\\{}", server(path)?);
    let found = parse_net_view(&net(&["view", &name])?);
    Some(found.iter().map(|s| PathBuf::from(format!("{name}\\{s}"))).collect())
}

/// Names in the output of `net view`: the lines after the rule that have columns.
fn parse_net_view(text: &str) -> Vec<String> {
    text.lines()
        .skip_while(|l| !l.starts_with("----"))
        .skip(1)
        .take_while(|l| l.contains("  "))
        .filter_map(|l| l.split("  ").next().map(|n| n.trim().to_owned()))
        .filter(|n| !n.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_drives_in_any_language() {
        let text = "Se registrarán las nuevas conexiones.\r\n\r\n\
                    Estado       Local     Remoto                    Red\r\n\
                    -------------------------------------------------------\r\n\
                    Conectado    Z:        \\\\nas\\music               Microsoft Windows Network\r\n\
                    OK                     \\\\nas\\IPC$                Microsoft Windows Network\r\n\
                    Unavailable  y:        \\\\server\\My files         Microsoft Windows Network\r\n";
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            parse_net_use(text),
            [pair("Z:", "\\\\nas\\music"), pair("Y:", "\\\\server\\My files")]
        );
        let view = "Shared resources at \\\\nas\r\n\r\nShare name  Type  Used as  Comment\r\n\r\n\
                    -----------------------------\r\nMusic       Disk\r\nMy films    Disk           all\r\n\
                    The command completed successfully.\r\n";
        assert_eq!(parse_net_view(view), ["Music", "My films"]);
        assert_eq!(server(Path::new("\\\\nas\\")), Some("nas"));
        for not in ["\\\\nas\\music", "C:\\", "\\\\", "\\\\a b"] {
            assert_eq!(server(Path::new(not)), None, "{not}");
        }
    }
}
