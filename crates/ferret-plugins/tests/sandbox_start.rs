//! A sandbox that fails to start because something was unmounted meanwhile.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use ferret_plugins::{Plugin, PluginError, sandbox};

const FOLDER: &str = "FERRET_TEST_SANDBOX";
const T: Duration = Duration::from_secs(20);

/// Stands for bubblewrap: fails as many times as the file `failures` says, as the real one
/// does when Docker unmounts a folder, and then runs the program without confining it.
const BWRAP: &str = r#"#!/bin/sh
here=$(dirname "$0")
left=$(cat "$here/failures")
echo x >> "$here/starts"
if [ "$left" -gt 0 ]; then
    echo $((left - 1)) > "$here/failures"
    cat "$here/error" >&2
    exit 1
fi
while [ $# -gt 0 ] && [ "$1" != -- ] && [ "$1" != true ]; do shift; done
[ "$1" = -- ] && shift
exec "$@"
"#;

const LOST: &str = r#"bwrap: Can't bind mount /oldroot/ on /newroot/: Unable to apply mount flags: remount "/newroot/tmp/containerd-mount1": Invalid argument"#;

const PLUGIN: &str = r#"#!/bin/sh
read -r request
echo x >> "$(dirname "$0")/runs"
case "$request" in
    *'"fail"'*) echo "bwrap: Can't bind mount /a on /b" >&2; echo '{"jsonrpc":"2.0","id":1,"error":{"message":"bwrap: Can'"'"'t bind mount of its own"}}' ;;
    *) echo '{"jsonrpc":"2.0","id":1,"result":{"message":"hello"}}' ;;
esac
"#;

fn executable(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// How many times `file` was written to since the last time.
fn count(file: &Path) -> usize {
    let n = fs::read_to_string(file).unwrap_or_default().lines().count();
    let _ = fs::remove_file(file);
    n
}

/// `bwrap` is looked for in the `PATH`, so the checks run in another process with its own.
#[test]
fn a_sandbox_that_loses_a_mount_starts_again() {
    let dir = tempfile::tempdir().unwrap();
    executable(&dir.path().join("bwrap"), BWRAP);
    let plugin = dir.path().join("plugin");
    fs::create_dir(&plugin).unwrap();
    executable(&plugin.join("run.sh"), PLUGIN);
    fs::write(
        plugin.join("plugin.toml"),
        "id = \"hello\"\nname = \"Hello\"\nversion = \"1.0.0\"\napi = 2\ncommand = [\"./run.sh\"]\n",
    )
    .unwrap();
    let path = std::env::var("PATH").unwrap();
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "inside", "--ignored", "--nocapture"])
        .env("PATH", format!("{}:{path}", dir.path().display()))
        .env(FOLDER, dir.path())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && said.contains("1 passed"),
        "{said}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
#[ignore = "run by the test above"]
fn inside() {
    let Some(dir) = std::env::var_os(FOLDER).map(std::path::PathBuf::from) else {
        return;
    };
    let (starts, runs) = (dir.join("starts"), dir.join("plugin/runs"));
    let fail = |times: u32, error: &str| {
        fs::write(dir.join("failures"), times.to_string()).unwrap();
        fs::write(dir.join("error"), error).unwrap();
    };

    // Bad luck in the first check does not leave the plugins unconfined.
    fail(2, LOST);
    assert!(sandbox::available());
    assert_eq!(count(&starts), 3);

    let mut plugin = Plugin::load(&dir.join("plugin")).unwrap();
    plugin.policy.sandbox = true;
    let call = |method: &str| plugin.call(method, serde_json::json!({}), T);

    fail(3, LOST);
    assert_eq!(call("hello").unwrap().message.as_deref(), Some("hello"));
    assert_eq!((count(&starts), count(&runs)), (4, 1));

    // It does not try for ever, and says what happened.
    fail(1000, LOST);
    let error = call("hello").unwrap_err();
    assert!(
        matches!(&error, PluginError::Spawn(e) if e.to_string().contains("containerd-mount1")),
        "{error}"
    );
    assert_eq!((count(&starts), count(&runs)), (11, 0));

    // Any other failure is told at once.
    fail(1, "bwrap: No permissions to create a new namespace");
    assert!(matches!(call("hello"), Err(PluginError::Remote(_))));
    assert_eq!((count(&starts), count(&runs)), (1, 0));

    // A plugin that did start is never run twice.
    fail(0, LOST);
    assert!(matches!(call("fail"), Err(PluginError::Remote(_))));
    assert_eq!((count(&starts), count(&runs)), (1, 1));

    // Stopped by the user while it tries.
    fail(1000, LOST);
    let stopped = plugin.call_watched("hello", serde_json::json!({}), &[], &[], T, &mut |_| false);
    assert!(matches!(stopped, Err(PluginError::Cancelled)));
    assert!(count(&starts) <= 2);
}
