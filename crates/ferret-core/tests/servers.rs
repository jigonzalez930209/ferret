//! The SFTP and FTP client against real servers.
//!
//! On Linux they are started here, as the user who runs the tests, on ports of their own
//! (skipped when `sshd` or `vsftpd` are not installed). Elsewhere, `FERRET_SERVER_URIS`
//! and `FERRET_SERVER_PASSWORD` name servers that are running, whose folder is empty.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use ferret_core::net_client::{self as net, Login, NetError};
use ferret_core::remote::Profile;
use ferret_core::worker::Cancel;

const WAIT: Duration = Duration::from_secs(20);

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}

fn start(mut cmd: Command, port: u16) -> Running {
    let child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let running = Running(child.spawn().unwrap());
    for _ in 0..100 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return running;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the server did not start");
}

fn names(base: &str, folder: &str) -> Vec<String> {
    let mut names: Vec<String> = net::list(base, folder).unwrap().into_iter().map(|i| i.name).collect();
    names.sort();
    names
}

/// Everything that can be done, in the folder `top` of a connected server.
fn try_everything(base: &str, top: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let cancel = Cancel::new();
    let under = |name: &str| {
        if top.is_empty() {
            name.to_owned()
        } else {
            format!("{top}/{name}")
        }
    };
    let mut quiet = |_: u64, _: u64| {};

    let local = tmp.path().join("out");
    fs::create_dir_all(local.join("inside/deep")).unwrap();
    let big: Vec<u8> = (0..3_000_000u32).map(|n| (n % 251) as u8).collect();
    fs::write(local.join("big.bin"), &big).unwrap();
    fs::write(local.join("inside/ñ a.txt"), "hola").unwrap();
    fs::write(local.join("inside/deep/empty"), "").unwrap();

    // Up.
    let mut seen = Vec::new();
    let sent = net::upload(base, top, std::slice::from_ref(&local), &cancel, &mut |d, t| {
        seen.push((d, t))
    })
    .unwrap();
    assert_eq!((sent.files, sent.bytes), (3, 3_000_004));
    assert_eq!(seen.last(), Some(&(3_000_004, 3_000_004)));
    assert_eq!(names(base, top), ["out"]);
    assert_eq!(names(base, &under("out")), ["big.bin", "inside"]);
    assert_eq!(names(base, &under("out/inside")), ["deep", "ñ a.txt"]);
    let about = net::list(base, &under("out")).unwrap();
    let item = about.iter().find(|i| i.name == "big.bin").unwrap();
    assert_eq!((item.size, item.is_dir), (3_000_000, false));
    assert!(item.modified.is_some());

    // The same again takes another name.
    let one = local.join("big.bin");
    net::upload(base, top, &[one.clone(), one], &cancel, &mut quiet).unwrap();
    assert_eq!(names(base, top), ["big (2).bin", "big.bin", "out"]);

    // Down, twice: the second one does not replace the first.
    let here = tmp.path().join("here");
    for _ in 0..2 {
        let got = net::download(base, &[under("out")], &here, &cancel, &mut quiet).unwrap();
        assert_eq!((got.files, got.bytes, got.skipped.len()), (3, 3_000_004, 0));
    }
    assert_eq!(fs::read(here.join("out/big.bin")).unwrap(), big);
    assert_eq!(fs::read_to_string(here.join("out (2)/inside/ñ a.txt")).unwrap(), "hola");
    assert_eq!(fs::read_dir(&here).unwrap().count(), 2);

    // Stopped in the middle: nothing is left on either side.
    let stop = Cancel::new();
    let halfway = |stop: &Cancel| {
        let stop = stop.clone();
        move |d: u64, _: u64| {
            if d > 1_000_000 {
                stop.cancel();
            }
        }
    };
    let stopped = net::download(base, &[under("big.bin")], &here, &stop, &mut halfway(&stop));
    assert_eq!(stopped, Err(NetError::Cancelled));
    assert_eq!(fs::read_dir(&here).unwrap().count(), 2);
    let stop = Cancel::new();
    let another = tmp.path().join("another.bin");
    fs::write(&another, &big).unwrap();
    let stopped = net::upload(base, top, &[another], &stop, &mut halfway(&stop));
    assert_eq!(stopped, Err(NetError::Cancelled));
    assert_eq!(names(base, top), ["big (2).bin", "big.bin", "out"]);

    // New ones, and other names.
    assert_eq!(net::make_folder(base, top, "new").unwrap(), "new");
    assert_eq!(net::make_folder(base, top, "new").unwrap(), "new (2)");
    assert_eq!(net::make_file(base, &under("new"), "a.txt").unwrap(), "a.txt");
    net::rename(base, &under("new/a.txt"), "b.txt").unwrap();
    assert_eq!(names(base, &under("new")), ["b.txt"]);
    assert!(net::rename(base, &under("new (2)"), "new").is_err(), "it exists");
    for bad in ["../x", "a/b", "a\r\nb"] {
        assert!(net::rename(base, &under("new"), bad).is_err(), "{bad:?}");
    }

    let (_kept, file) = net::copy_to_open(base, &under("out/inside/ñ a.txt"), &cancel, &mut quiet).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "hola");
    let (_kept, file) = net::copy_to_preview(base, &under("out/inside/ñ a.txt"), &cancel).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "hola");

    assert!(net::list(base, &under("not there")).is_err());
    // And after an error the connection still works.
    let all: Vec<String> = names(base, top).iter().map(|n| under(n)).collect();
    let gone = net::delete(base, &all, &cancel, &mut quiet).unwrap();
    assert_eq!(gone, 11);
    assert!(names(base, top).is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn sftp_with_a_key() {
    let sshd = Path::new("/usr/sbin/sshd");
    if !sshd.is_file() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let keygen = |name: &str, phrase: &str| {
        let mut cmd = Command::new("ssh-keygen");
        cmd.args(["-q", "-t", "ed25519", "-N", phrase, "-f"])
            .arg(dir.join(name));
        assert!(cmd.status().unwrap().success());
    };
    for (name, phrase) in [
        ("host", ""),
        ("host2", ""),
        ("user", ""),
        ("locked", "a phrase"),
        ("stranger", ""),
    ] {
        keygen(name, phrase);
    }
    let public = |n: &str| fs::read_to_string(dir.join(format!("{n}.pub"))).unwrap();
    fs::write(dir.join("authorized"), public("user") + &public("locked")).unwrap();
    let port = free_port();
    let serve = |host_key: &str| {
        let config = dir.join("config");
        let text = format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {d}/{host_key}\nAuthorizedKeysFile {d}/authorized\n\
             StrictModes no\nUsePAM no\nPasswordAuthentication no\nPidFile none\nSubsystem sftp internal-sftp\n",
            d = dir.display()
        );
        fs::write(&config, text).unwrap();
        let mut cmd = Command::new(sshd);
        cmd.arg("-D").arg("-f").arg(&config);
        start(cmd, port)
    };
    let server = serve("host");

    let folder = dir.join("served");
    fs::create_dir(&folder).unwrap();
    let mut profile = Profile::parse(&format!("sftp://127.0.0.1:{port}/")).unwrap();
    let who = Command::new("id").arg("-un").output().unwrap();
    profile.user = String::from_utf8(who.stdout).unwrap().trim().to_owned();
    let mut login = Login::new(profile, "", WAIT);
    login.known_hosts = dir.join("known/hosts");
    login.agent = false;
    login.keys = vec![dir.join("user")];

    // The first time it asks, and nothing is written until the answer is yes.
    let Err(NetError::UnknownServer(fingerprint)) = net::connect(login.clone()) else {
        panic!("it was trusted without asking");
    };
    assert!(fingerprint.starts_with("SHA256:"));
    assert!(!login.known_hosts.exists());
    let mut wrong = login.clone();
    wrong.trust = Some("SHA256:other".into());
    assert!(matches!(net::connect(wrong), Err(NetError::UnknownServer(_))));
    login.trust = Some(fingerprint);
    let base = net::connect(login.clone()).unwrap();
    login.trust = None;
    assert_eq!(net::connect(login.clone()).unwrap(), base, "known from now on");
    assert!(net::connected().contains(&base));

    let top = folder.to_str().unwrap().trim_start_matches('/').to_owned();
    try_everything(&base, &top);

    // Links: shown as what they point to, deleted without touching it.
    fs::create_dir(folder.join("real")).unwrap();
    fs::write(folder.join("real/keep"), "x").unwrap();
    std::os::unix::fs::symlink(folder.join("real"), folder.join("link")).unwrap();
    std::os::unix::fs::symlink(&folder, folder.join("real/loop")).unwrap();
    let link = net::list(&base, &top)
        .unwrap()
        .into_iter()
        .find(|i| i.name == "link")
        .unwrap();
    assert!(link.is_dir && link.is_symlink);
    let cancel = Cancel::new();
    let here = dir.join("here");
    let got = net::download(&base, &[format!("{top}/real")], &here, &cancel, &mut |_, _| {}).unwrap();
    assert_eq!((got.files, got.skipped), (1, vec!["real/loop".to_owned()]));
    net::delete(&base, &[format!("{top}/link")], &cancel, &mut |_, _| {}).unwrap();
    assert!(folder.join("real/keep").is_file() && !folder.join("link").exists());
    net::delete(&base, &[format!("{top}/real")], &cancel, &mut |_, _| {}).unwrap();
    assert!(folder.is_dir());

    // A key with a phrase, and one the server does not know.
    let mut locked = login.clone();
    locked.keys = vec![dir.join("locked")];
    assert_eq!(net::connect(locked.clone()), Err(NetError::Refused));
    locked.password = "a phrase".into();
    assert!(net::connect(locked).is_ok());
    let mut stranger = login.clone();
    stranger.keys = vec![dir.join("stranger")];
    assert_eq!(net::connect(stranger), Err(NetError::Refused));

    // Another server in the same place is not given anything.
    drop(server);
    let _other = serve("host2");
    assert_eq!(net::connect(login), Err(NetError::ServerChanged));
    net::disconnect(&base);
    assert_eq!(net::list(&base, ""), Err(NetError::NotConnected));
}

#[cfg(target_os = "linux")]
fn vsftpd(dir: &Path, port: u16, more: &str) -> Option<Running> {
    let vsftpd = Path::new("/usr/sbin/vsftpd");
    if !vsftpd.is_file() {
        return None;
    }
    fs::create_dir_all(dir.join("root/pub")).unwrap();
    let config = dir.join("vsftpd.conf");
    let text = format!(
        "listen=YES\nlisten_address=127.0.0.1\nlisten_port={port}\nbackground=NO\nrun_as_launching_user=YES\n\
         anonymous_enable=YES\nlocal_enable=NO\nno_anon_password=YES\nanon_root={d}/root\nwrite_enable=YES\n\
         anon_upload_enable=YES\nanon_mkdir_write_enable=YES\nanon_other_write_enable=YES\nanon_umask=022\n\
         anon_world_readable_only=NO\nallow_writeable_chroot=YES\nseccomp_sandbox=NO\none_process_model=YES\n\
         connect_from_port_20=NO\nvsftpd_log_file={d}/log\nsecure_chroot_dir={d}\n{more}",
        d = dir.display()
    );
    fs::write(&config, text).unwrap();
    let mut cmd = Command::new(vsftpd);
    cmd.arg(&config);
    Some(start(cmd, port))
}

#[cfg(target_os = "linux")]
#[test]
fn ftp() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let port = free_port();
    let Some(_server) = vsftpd(dir, port, "") else { return };
    let profile = Profile::parse(&format!("ftp://127.0.0.1:{port}/")).unwrap();
    let base = net::connect(Login::new(profile, "", WAIT)).unwrap();
    // Started by a normal user it cannot lock itself in its folder and shows the whole
    // disk: everything is done inside the folder of this test.
    let top = dir.join("root/pub");
    fs::write(top.join("mark"), "").unwrap();
    let top = top.to_str().unwrap().trim_start_matches('/').to_owned();
    assert_eq!(names(&base, &top), ["mark"]);
    fs::remove_file(dir.join("root/pub/mark")).unwrap();
    try_everything(&base, &top);
    // A hidden file, which this server does not list, is not replaced.
    fs::write(dir.join("root/pub/.hidden"), "old").unwrap();
    fs::write(dir.join(".hidden"), "new").unwrap();
    let sent = net::upload(&base, &top, &[dir.join(".hidden")], &Cancel::new(), &mut |_, _| {});
    assert!(sent.is_err());
    assert_eq!(fs::read_to_string(dir.join("root/pub/.hidden")).unwrap(), "old");
    assert_eq!(fs::read_dir(dir.join("root/pub")).unwrap().count(), 1);
    net::disconnect(&base);
}

#[cfg(target_os = "linux")]
#[test]
fn ftps_checks_the_certificate() {
    for version in ["", "ssl_tlsv12=NO\nssl_tlsv11=NO\nssl_tlsv1=NO\nrequire_ssl_reuse=NO\n"] {
        ftps(version);
    }
}

#[cfg(target_os = "linux")]
fn ftps(version: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let port = free_port();
    let made = Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "2",
            "-subj",
            "/CN=localhost",
        ])
        .args([
            "-addext",
            "subjectAltName=DNS:localhost",
            "-addext",
            "basicConstraints=critical,CA:FALSE",
        ])
        .arg("-keyout")
        .arg(dir.join("key.pem"))
        .arg("-out")
        .arg(dir.join("cert.pem"))
        .stderr(Stdio::null())
        .status();
    if !made.is_ok_and(|s| s.success()) {
        return;
    }
    let more = format!(
        "ssl_enable=YES\nallow_anon_ssl=YES\nforce_anon_logins_ssl=YES\nforce_anon_data_ssl=YES\nrsa_cert_file={d}/cert.pem\nrsa_private_key_file={d}/key.pem\n{version}",
        d = dir.display()
    );
    let Some(_server) = vsftpd(dir, port, &more) else {
        return;
    };
    let profile = Profile::parse(&format!("ftps://localhost:{port}/")).unwrap();
    let mut login = Login::new(profile, "", WAIT);
    // Signed by nobody: neither the password nor anything else is sent.
    let Err(NetError::Other(why)) = net::connect(login.clone()) else {
        panic!("it was trusted");
    };
    assert!(why.contains("certificate"), "{why}");
    let der = Command::new("openssl")
        .args(["x509", "-outform", "der", "-in"])
        .arg(dir.join("cert.pem"))
        .output()
        .unwrap();
    login.authorities = vec![der.stdout];
    let base = net::connect(login).unwrap();
    let top = dir
        .join("root/pub")
        .to_str()
        .unwrap()
        .trim_start_matches('/')
        .to_owned();
    try_everything(&base, &top);
    net::disconnect(&base);
}

/// Servers that somebody else has started, entered with a password.
#[test]
fn servers_given_from_outside() {
    let get = |name: &str| std::env::var(name).ok();
    let (Some(uris), Some(password)) = (get("FERRET_SERVER_URIS"), get("FERRET_SERVER_PASSWORD")) else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    for uri in uris.split_whitespace() {
        let profile = Profile::parse(uri).unwrap();
        let folder = profile.path.clone();
        let mut login = Login::new(profile, "wrong", WAIT);
        login.known_hosts = tmp.path().join("known_hosts");
        login.agent = false;
        login.keys = Vec::<PathBuf>::new();
        if let Err(NetError::UnknownServer(f)) = net::connect(login.clone()) {
            login.trust = Some(f);
        }
        assert_eq!(net::connect(login.clone()), Err(NetError::Refused), "{uri}");
        login.password.clone_from(&password);
        let base = net::connect(login).unwrap();
        try_everything(&base, folder.trim_matches('/'));
        net::disconnect(&base);
    }
}
