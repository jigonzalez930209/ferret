#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::path::{Path, PathBuf};
use std::time::Duration;

use ferret_core::remote::{self, Profile, Protocol};

#[test]
fn profiles_round_trip_through_addresses() {
    let p = Profile {
        name: "Work".into(),
        protocol: Protocol::Sftp,
        host: "files.example.com".into(),
        port: 2222,
        user: "ana maría".into(),
        path: "/srv/data".into(),
    };
    assert_eq!(p.uri(), "sftp://ana%20mar%C3%ADa@files.example.com:2222/srv/data");
    let back = Profile::parse(&p.uri()).unwrap();
    assert_eq!(
        (back.user.as_str(), back.port, back.path.as_str()),
        ("ana maría", 2222, "srv/data")
    );
    // Default ports are left out; ssh:// and https:// are understood.
    let q = Profile::parse("ssh://bob@host:22/").unwrap();
    assert_eq!(q.protocol, Protocol::Sftp);
    assert_eq!(q.uri(), "sftp://bob@host/");
    assert_eq!(
        Profile::parse("https://cloud.example.org/remote.php/dav")
            .unwrap()
            .protocol,
        Protocol::WebDavs
    );
    let v6 = Profile::parse("smb://[fe80::1]:4450/share").unwrap();
    assert_eq!((v6.host.as_str(), v6.port), ("[fe80::1]", 4450));
    assert!(Profile::parse("gopher://x").is_none());
    assert!(Profile::parse("sftp://").is_none());
    assert!(Profile::parse("sftp://host:notaport/").is_none());
    assert_eq!(q.title(), "bob@host");
}

#[test]
fn reads_gvfs_mount_names() {
    let m = remote::parse_mount_name(Path::new("/run/user/1000/gvfs/sftp:host=example.com,user=ana")).unwrap();
    assert_eq!(
        (m.protocol, m.host.as_str(), m.user.as_str()),
        (Some(Protocol::Sftp), "example.com", "ana")
    );
    assert_eq!(m.uri(), "sftp://ana@example.com/");
    let s = remote::parse_mount_name(Path::new("/x/smb-share:server=nas.local,share=photos,user=me")).unwrap();
    assert_eq!((s.protocol, s.share.as_str()), (Some(Protocol::Smb), "photos"));
    assert_eq!(s.title(), "me@nas.local · photos");
    let d = remote::parse_mount_name(Path::new("/x/dav:host=cloud.org,ssl=true,prefix=%2Fremote.php%2Fdav")).unwrap();
    assert_eq!(
        (d.protocol, d.share.as_str()),
        (Some(Protocol::WebDavs), "remote.php/dav")
    );
    assert!(remote::parse_mount_name(Path::new("/x/notamount")).is_none());
}

#[test]
fn reads_avahi_and_gio_output() {
    let text = "+;wlan0;IPv4;NAS;_smb._tcp;local\n\
=;wlan0;IPv4;My\\032NAS;_smb._tcp;local;nas.local;192.168.1.5;445;\n\
=;wlan0;IPv4;pi;_sftp-ssh._tcp;local;pi.local;192.168.1.9;22;\n\
=;wlan0;IPv4;printer;_ipp._tcp;local;p.local;192.168.1.7;631;\n";
    let found = remote::parse_avahi(text);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].name, "My NAS");
    assert_eq!(
        (found[0].protocol, found[0].host.as_str(), found[0].port),
        (Protocol::Smb, "nas.local", 445)
    );
    assert_eq!(found[1].profile().uri(), "sftp://pi.local/");
    let info = "name: tmp\nuri: localtest:///tmp\nlocal path: /run/user/1000/gvfs/localtest:/tmp\n";
    assert_eq!(
        remote::parse_local_path(info),
        Some(PathBuf::from("/run/user/1000/gvfs/localtest:/tmp"))
    );
    assert_eq!(remote::parse_local_path("name: x\n"), None);
}

#[test]
fn errors_say_what_to_do() {
    assert_eq!(
        remote::friendly_error("gio: sftp://x/: Permission denied"),
        "The server refused the user name or password."
    );
    assert!(remote::friendly_error("Error resolving “nope”: Name or service not known").contains("not found"));
    assert!(remote::friendly_error("gio: Connection refused").contains("refused the connection"));
    assert_eq!(remote::friendly_error("gio: something odd"), "something odd");
}

/// A real mount, listing and unmount through GVFS's local test backend.
#[test]
fn mounts_lists_and_unmounts() {
    if !remote::available()
        || std::process::Command::new("gio")
            .args(["mount", "-l"])
            .output()
            .is_err()
    {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hello.txt"), "hi").unwrap();
    let uri = format!("localtest://{}", dir.path().display());
    let local = match remote::mount(&uri, None, Duration::from_secs(15)) {
        Ok(path) => path,
        // No session bus (CI): nothing to test here.
        Err(e) if e.contains("bus") || e.contains("not supported") || e.contains("no local folder") => return,
        Err(e) => panic!("{e}"),
    };
    assert!(remote::is_remote(&local), "{local:?}");
    assert_eq!(std::fs::read_to_string(local.join("hello.txt")).unwrap(), "hi");
    // Mounting again is instant: it is already there.
    assert_eq!(remote::mount(&uri, None, Duration::from_secs(5)).unwrap(), local);
    remote::unmount("localtest:///").unwrap();
}
