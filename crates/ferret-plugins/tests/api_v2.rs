//! Plugin API 2: compatibility, capability negotiation, permissions and the sandbox.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ferret_plugins::{Permission, Plugin, sandbox};

const T: Duration = Duration::from_secs(20);

fn plugin(root: &Path, id: &str, manifest_extra: &str, api: u32, script: &str) -> PathBuf {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("plugin.toml"),
        format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1\"\napi = {api}\ncommand = [\"python3\", \"main.py\"]\n{manifest_extra}"),
    )
    .unwrap();
    fs::write(dir.join("main.py"), script).unwrap();
    dir
}

/// A plugin that does what `params.paths[0]`'s action says and reports the outcome.
const PROBE: &str = r#"
import json, sys, socket, os
req = json.loads(sys.stdin.readline())
p = req["params"]
action = p.get("action")
out = {}
if action == "hello":
    out["message"] = json.dumps(p.get("ferret"))
elif action == "write":
    try:
        with open(os.path.join(p["paths"][0], "made.txt"), "w") as f:
            f.write("x")
        out["message"] = "wrote"
    except OSError as e:
        out["message"] = "denied: " + type(e).__name__
elif action == "net":
    try:
        s = socket.create_connection(("127.0.0.1", int(p["paths"][0])), timeout=2)
        s.close()
        out["message"] = "connected"
    except OSError as e:
        out["message"] = "offline: " + type(e).__name__
elif action == "frame":
    d = os.path.join(os.environ.get("TMPDIR", "/tmp"), "ferret-plugin-frames")
    os.makedirs(d, exist_ok=True)
    path = os.path.join(d, "probe-%d.txt" % os.getpid())
    with open(path, "w") as f:
        f.write("frame")
    out["message"] = path
print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "result": out}))
"#;

fn message(p: &Plugin, action: &str, paths: &[PathBuf]) -> String {
    p.run_action(action, paths, T).unwrap().message.unwrap_or_default()
}

#[test]
fn api_1_still_loads_and_api_2_negotiates() {
    let root = tempfile::tempdir().unwrap();
    let v1 = Plugin::load(&plugin(root.path(), "old", "", 1, PROBE)).unwrap();
    assert_eq!(v1.manifest.api, 1);
    // Every request carries what this Ferret can do.
    let hello: serde_json::Value = serde_json::from_str(&message(&v1, "hello", &[])).unwrap();
    assert_eq!(hello["api"], ferret_plugins::API_VERSION);
    assert!(hello["capabilities"].as_array().unwrap().iter().any(|c| c == "widgets"));
    // A v2 manifest with the new fields.
    let extra = "requires = [\"widgets\", \"batch\"]\npermissions = [\"write\", \"network\", \"read\"]\n\
                 [[actions]]\nid = \"shrink\"\ntitle = \"Shrink\"\nicon = \"scaling\"\ntoolbar = true\nbatch = true\n\
                 [[widgets]]\nid = \"weather\"\ntitle = \"Weather\"\n";
    let v2 = Plugin::load(&plugin(root.path(), "new", extra, 2, PROBE)).unwrap();
    assert!(v2.manifest.actions[0].toolbar && v2.manifest.actions[0].batch);
    let dirs = Plugin::load(&plugin(
        root.path(),
        "gitview",
        "[[previewers]]\ndirectories = true\n",
        2,
        PROBE,
    ))
    .unwrap();
    assert!(dirs.previews_directories());
    assert!(!dirs.previews("rs"));
    assert_eq!(v2.manifest.widgets[0].id, "weather");
    assert_eq!(v2.manifest.consent_needed(), [Permission::Write, Permission::Network]);
    // Needs something this build does not have: a clear message, not a crash.
    let e = Plugin::load(&plugin(root.path(), "future", "requires = [\"teleport\"]\n", 2, PROBE)).unwrap_err();
    assert!(e.to_string().contains("update Ferret"), "{e}");
    let e = Plugin::load(&plugin(root.path(), "api9", "", 9, PROBE)).unwrap_err();
    assert!(e.to_string().contains("api 9"), "{e}");
}

#[test]
fn the_sandbox_blocks_writes_and_network_until_granted() {
    if !sandbox::available() || std::process::Command::new("python3").arg("-V").output().is_err() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let mut p = Plugin::load(&plugin(
        root.path(),
        "probe",
        "permissions = [\"write\", \"network\"]\n",
        2,
        PROBE,
    ))
    .unwrap();
    let work = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
    let target = vec![work.path().to_path_buf()];
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = vec![PathBuf::from(listener.local_addr().unwrap().port().to_string())];

    // Not confined: everything works (as for API 1 plugins with the sandbox off).
    assert_eq!(message(&p, "write", &target), "wrote");
    fs::remove_file(work.path().join("made.txt")).unwrap();
    assert_eq!(message(&p, "net", &port), "connected");

    // Confined, nothing granted.
    p.policy = sandbox::Policy {
        sandbox: true,
        ..Default::default()
    };
    assert!(message(&p, "write", &target).starts_with("denied"), "read-only");
    assert!(!work.path().join("made.txt").exists());
    assert!(message(&p, "net", &port).starts_with("offline"), "no network");
    // Previews still reach Ferret through the shared frames folder.
    let frame = PathBuf::from(message(&p, "frame", &[]));
    assert_eq!(fs::read_to_string(&frame).unwrap(), "frame");
    let _ = fs::remove_file(frame);

    // Granted: exactly what was allowed.
    p.policy.granted.insert(Permission::Write);
    assert_eq!(message(&p, "write", &target), "wrote");
    assert!(message(&p, "net", &port).starts_with("offline"));
    p.policy.granted.insert(Permission::Network);
    assert_eq!(message(&p, "net", &port), "connected");
}

#[test]
fn memory_is_capped() {
    if !sandbox::available() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let hog = r#"
import json, sys
req = json.loads(sys.stdin.readline())
try:
    block = bytearray(600 * 1024 * 1024)
    msg = "allocated"
except MemoryError:
    msg = "refused"
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result": {"message": msg}}))
"#;
    let mut p = Plugin::load(&plugin(root.path(), "hog", "", 2, hog)).unwrap();
    p.policy = sandbox::Policy {
        sandbox: true,
        memory_mb: 300,
        ..Default::default()
    };
    assert_eq!(message(&p, "x", &[]), "refused");
    p.policy.memory_mb = 4096;
    assert_eq!(message(&p, "x", &[]), "allocated");
}

/// Starts a program and several threads, and says how both went.
#[cfg(target_os = "linux")]
const STARTS: &str = r#"
import json, os, subprocess, sys, threading
json.loads(sys.stdin.readline())
def tried(what):
    try:
        return what()
    except OSError as e:
        return "refused " + str(e.errno)
def shell():
    pid = os.fork()
    if pid == 0:
        os._exit(0)
    os.waitpid(pid, 0)
    return "forked"
said = []
threads = [threading.Thread(target=lambda: said.append(1)) for _ in range(4)]
[t.start() for t in threads]
[t.join() for t in threads]
program = tried(lambda: subprocess.run(["echo", "started"], capture_output=True, text=True).stdout.strip())
print(json.dumps({"jsonrpc": "2.0", "id": 1, "result":
    {"text": program + ", " + tried(shell) + ", " + str(len(said)) + " threads"}}))
"#;

#[cfg(target_os = "linux")]
#[test]
fn only_who_may_run_programs_starts_them() {
    if !sandbox::enforces_exec() || std::process::Command::new("python3").arg("-V").output().is_err() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    fs::write(tmp.path().join("main.py"), STARTS).unwrap();
    fs::write(
        tmp.path().join("plugin.toml"),
        "api = 2\nid = \"starts\"\nname = \"Starts\"\nversion = \"1.0.0\"\ncommand = [\"python3\", \"main.py\"]\n\
         permissions = [\"exec\"]\n\n[[previewers]]\nextensions = [\"txt\"]\n",
    )
    .unwrap();
    let file = tmp.path().join("a.txt");
    fs::write(&file, "x").unwrap();
    let mut p = Plugin::load(tmp.path()).unwrap();
    let says = |p: &Plugin| p.render_preview(&file, false, T).unwrap().text.unwrap();
    let all = "started, forked, 4 threads";
    p.policy = sandbox::Policy {
        sandbox: true,
        ..Default::default()
    };
    assert_eq!(says(&p), "refused 1, refused 1, 4 threads");
    p.policy.granted.insert(Permission::Exec);
    assert_eq!(says(&p), all);
    // Nobody has answered yet.
    p.policy.granted.clear();
    p.policy.exec = true;
    assert_eq!(says(&p), all);
}
