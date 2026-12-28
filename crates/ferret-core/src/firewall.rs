//! The firewall of this computer, when it does not let in the devices of the user's own
//! network. Nothing is changed here without a click, and the system asks for the password.
use std::path::Path;
use std::process::{Command, Stdio};

use crate::i18n::tr;

/// The addresses of home and office networks. The internet is still left out.
const NEAR: [&str; 4] = ["192.168.0.0/16", "10.0.0.0/8", "172.16.0.0/12", "169.254.0.0/16"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Firewall {
    Ufw,
    Firewalld,
    Windows,
}

/// The one that is on, of those that Ferret can open.
pub fn here() -> Option<Firewall> {
    if cfg!(windows) {
        return Some(Firewall::Windows);
    }
    if !cfg!(target_os = "linux") {
        return None;
    }
    let ufw = std::fs::read_to_string("/etc/ufw/ufw.conf").unwrap_or_default();
    if ufw.lines().any(|l| l.trim().eq_ignore_ascii_case("ENABLED=yes")) {
        return Some(Firewall::Ufw);
    }
    Path::new("/run/firewalld").exists().then_some(Firewall::Firewalld)
}

fn rule(kind: &str, port: u16) -> String {
    format!("Ferret {kind} {port}")
}

/// Every port with its kind.
fn each<'a>(tcp: &'a [u16], udp: &'a [u16]) -> impl Iterator<Item = (&'static str, u16)> + 'a {
    let tcp = tcp.iter().map(|p| ("tcp", *p));
    tcp.chain(udp.iter().map(|p| ("udp", *p)))
}

/// Whether Ferret has opened them already. Only Windows says it without a password.
pub fn is_open(tcp: &[u16], udp: &[u16]) -> bool {
    each(tcp, udp).all(|(kind, port)| {
        let mut netsh = Command::new("netsh");
        netsh.args(["advfirewall", "firewall", "show", "rule"]);
        netsh.arg(format!("name={}", rule(kind, port)));
        quiet(&mut netsh)
            .stdin(Stdio::null())
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

/// What opens them. `program` is who listens there: Windows keeps a rule against it when
/// its own question was closed.
fn script(firewall: Firewall, tcp: &[u16], udp: &[u16], program: Option<&Path>) -> String {
    let mut steps = Vec::new();
    match firewall {
        Firewall::Ufw => {
            for (kind, port) in each(tcp, udp) {
                for near in NEAR {
                    steps.push(format!(
                        "ufw allow proto {kind} from {near} to any port {port} comment Ferret"
                    ));
                }
            }
            steps.join(" && ")
        }
        Firewall::Firewalld => {
            for (kind, port) in each(tcp, udp) {
                for near in NEAR {
                    let rich =
                        format!("rule family=ipv4 source address={near} port port={port} protocol={kind} accept");
                    steps.push(format!("firewall-cmd -q --permanent --add-rich-rule='{rich}'"));
                }
            }
            steps.push("firewall-cmd -q --reload".into());
            steps.join(" && ")
        }
        Firewall::Windows => {
            let netsh = "netsh advfirewall firewall";
            // A path with these could be something else for the command line.
            let plain = |p: &&Path| !p.to_string_lossy().contains(['"', '%', '&', '^', '\'', '|', '<', '>']);
            if let Some(program) = program.filter(plain) {
                steps.push(format!(
                    "{netsh} delete rule name=all dir=in program=\"{}\"",
                    program.display()
                ));
            }
            for (kind, port) in each(tcp, udp) {
                let name = rule(kind, port);
                steps.push(format!("{netsh} delete rule name=\"{name}\""));
                steps.push(format!(
                    "{netsh} add rule name=\"{name}\" dir=in action=allow protocol={kind} localport={port} remoteip=localsubnet"
                ));
            }
            steps.join(" & ")
        }
    }
}

/// Lets the devices of the user's networks reach those ports. The system asks for the
/// password, and this waits for it.
pub fn open(firewall: Firewall, tcp: &[u16], udp: &[u16], program: Option<&Path>) -> Result<(), String> {
    let script = script(firewall, tcp, udp, program);
    let mut command = if firewall == Firewall::Windows {
        let mut shell = Command::new("powershell");
        shell.args(["-NoProfile", "-NonInteractive", "-Command"]);
        shell.arg(format!(
            "$ErrorActionPreference='Stop'; Start-Process cmd -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '/c {script}'"
        ));
        shell
    } else {
        let mut shell = Command::new("pkexec");
        shell.args(["/bin/sh", "-c", &script]);
        shell
    };
    let out = quiet(&mut command)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    let done = out.status.success() && (firewall != Firewall::Windows || is_open(tcp, udp));
    if done {
        return Ok(());
    }
    if firewall == Firewall::Windows || matches!(out.status.code(), Some(126 | 127)) {
        return Err(tr("The administrator's permission was not given.").to_owned());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    Err(said.trim().chars().take(400).collect())
}

fn quiet(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_networks_of_the_user_are_let_in() {
        let ufw = script(Firewall::Ufw, &[53317], &[53317], None);
        assert_eq!(ufw.matches("ufw allow proto tcp from ").count(), NEAR.len());
        assert_eq!(ufw.matches("ufw allow proto udp from ").count(), NEAR.len());
        assert!(!ufw.contains("from any") && !ufw.contains(';'));
        let other = script(Firewall::Firewalld, &[53317], &[], None);
        assert!(other.contains("source address=192.168.0.0/16 port port=53317 protocol=tcp accept'"));
        assert!(other.ends_with("&& firewall-cmd -q --reload"));
    }

    #[test]
    fn windows_forgets_the_rule_against_the_program() {
        let program = Path::new(r"C:\Users\Ana Ruiz\ferret-plugin-nearby.exe");
        let all = script(Firewall::Windows, &[53317], &[], Some(program));
        assert!(all.starts_with("netsh advfirewall firewall delete rule name=all dir=in program=\"C:"));
        assert!(all.contains("localport=53317 remoteip=localsubnet"));
        let odd = script(Firewall::Windows, &[1], &[], Some(Path::new("C:\\a'b & c.exe")));
        assert!(!odd.contains("program="));
    }

    /// Only where nobody would have to answer: the machines of the tests are administrators.
    #[cfg(windows)]
    #[test]
    fn windows_lets_them_in_when_it_is_asked() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() {
            return;
        }
        let program = std::env::current_exe().unwrap();
        assert!(!is_open(&[53399], &[53399]));
        open(Firewall::Windows, &[53399], &[53399], Some(&program)).unwrap();
        assert!(is_open(&[53399], &[53399]));
    }
}
