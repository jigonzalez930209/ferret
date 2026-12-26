//! Plugin API 4: programs that stay ready, pages on demand and controls.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ferret_plugins::{
    ControlKind, OptionValue, Options, Part, Plugin, PluginError, Response, repository_of, sandbox, sessions,
};

const T: Duration = Duration::from_secs(20);

/// Held by the tests that start many programs or count on theirs: there is a limit for all.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ALONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Says its process, how many requests it has had, and does what the name of the file says.
const SCRIPT: &str = r#"
import json, os, sys, tempfile, time
served = 0
for line in sys.stdin:
    req = json.loads(line)
    p = req["params"]
    served += 1
    name = os.path.basename(p.get("path") or p.get("action") or "")
    out = {"text": "%d %d" % (os.getpid(), served), "message": json.dumps(p.get("options"))}
    if name == "crash" or (name == "once" and served > 1):
        sys.stderr.write("it broke\n")
        sys.exit(3)
    if name == "slow":
        for i in range(12):
            print(json.dumps({"method": "progress", "params": {"done": i / 12}}), flush=True)
            time.sleep(0.05)
        out["text"] = "late"
    if name == "hang":
        time.sleep(60)
    if name == "junk":
        print("debug: hello", flush=True)
    if name == "other":
        print(json.dumps({"jsonrpc": "2.0", "id": 999999, "result": {"text": "not yours"}}), flush=True)
    if name == "fail":
        print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "error": {"code": 1, "message": "no"}}), flush=True)
        continue
    if name == "touch":
        try:
            open(os.path.join(os.path.dirname(p["path"]), "made"), "w").close()
            out["message"] = "wrote"
        except OSError:
            out["message"] = "denied"
    if req["method"] == "preview/page" and "text" in p:
        t = p["text"]
        out["text"] = "\f".join("page %d" % n for n in range(t["first"], min(t["first"] + t["count"], 6)))
    elif req["method"] == "preview/page":
        d = os.path.join(tempfile.gettempdir(), "ferret-plugin-frames")
        os.makedirs(d, exist_ok=True)
        out["frames"] = []
        for part in p["parts"]:
            f = os.path.join(d, "api4-%d-%d.png" % (os.getpid(), part["page"]))
            open(f, "w").close()
            out["frames"].append({"path": "/etc/passwd" if part["page"] == 2 else f, "width": part["width"]})
        out["message"] = json.dumps(p["parts"])
    elif req["method"] == "preview/render":
        out["total_pages"] = 5
        out["page_sizes"] = [[100, 200]]
        out["controls"] = [
            {"id": "sheet", "type": "choice", "label": "Sheet\u0007", "options": [{"id": "a", "label": "A"}]},
            {"id": "sheet", "type": "toggle", "label": "Again"},
            {"id": "none", "type": "choice", "label": "Empty"},
        ]
    print(json.dumps({"jsonrpc": "2.0", "id": req["id"], "result": out}), flush=True)
"#;

const HEAD: &str = "name = \"P\"\nversion = \"1\"\ncommand = [\"python3\", \"main.py\"]\n";
const REST: &str = r#"
[[actions]]
id = "go"
title = "Go"
when = "any"

[[previewers]]
extensions = ["doc", "slow", "crash", "once", "hang", "junk", "other", "fail", "touch", "x"]
lazy_pages = true

[[previewers.controls]]
id = "by"
type = "choice"
label = "Group by"
labels = { es = "Agrupar por" }
options = [{ id = "day", label = "Day" }, { id = "week", label = "Week", labels = { es = "Semana" } }]
value = "week"

[[previewers.controls]]
id = "hidden"
type = "toggle"
label = "Hidden"

[[previewers.controls]]
id = "find"
type = "text"
label = "Find"

[[previewers.controls]]
id = "kinds"
type = "chips"
label = "Kinds"
options = [{ id = "a", label = "A" }, { id = "b", label = "B" }]
value = ["a", "gone"]
"#;

fn work() -> tempfile::TempDir {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap()
}

/// The tests share the programs that are ready, so each has a plugin with its own id.
fn plugin(root: &Path, id: &str) -> Plugin {
    let dir = root.join(id);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("main.py"), SCRIPT).unwrap();
    fs::write(dir.join("plugin.toml"), format!("api = 2\nid = \"{id}\"\n{HEAD}")).unwrap();
    let newer = format!("api = 4\nsession = true\nrequires = [\"session\"]\nid = \"{id}\"\n{HEAD}{REST}");
    fs::write(dir.join("plugin.api4.toml"), newer).unwrap();
    Plugin::load(&dir).unwrap()
}

fn show(p: &Plugin, root: &Path, name: &str) -> Result<Response, PluginError> {
    let file = root.join(name);
    fs::write(&file, "x").unwrap();
    p.render_preview(&file, false, T)
}

/// The process that answered, and how many requests it has had.
fn who(r: Result<Response, PluginError>) -> (u32, u32) {
    let text = r.unwrap().text.unwrap();
    let (pid, served) = text.split_once(' ').unwrap();
    (pid.parse().unwrap(), served.parse().unwrap())
}

fn alive(pid: u32) -> bool {
    // One that has ended and nobody has waited for is still listed.
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z "))
}

#[test]
fn a_program_answers_one_request_after_another() {
    let _alone = alone();
    let tmp = work();
    let p = plugin(tmp.path(), "warm");
    let (pid, served) = who(show(&p, tmp.path(), "a.doc"));
    assert_eq!(served, 1);
    assert_eq!(who(show(&p, tmp.path(), "b.doc")), (pid, 2));
    // An error is an answer: the program goes on.
    assert!(matches!(show(&p, tmp.path(), "fail"), Err(PluginError::Remote(m)) if m == "no"));
    // One that is for nobody is not taken for this one.
    assert_eq!(who(show(&p, tmp.path(), "other")), (pid, 4));
    // An action has a process of its own.
    let action = p.run_action("go", &[tmp.path().to_path_buf()], T);
    let (own, served) = who(action);
    assert!(own != pid && served == 1);
    assert_eq!(who(show(&p, tmp.path(), "a.doc")), (pid, 5));

    sessions::close("warm");
    if cfg!(target_os = "linux") {
        assert!(!alive(pid), "closed at once");
    }
    let (next, served) = who(show(&p, tmp.path(), "a.doc"));
    assert!(next != pid && served == 1);
}

#[test]
fn one_that_breaks_is_started_again() {
    let _alone = alone();
    let tmp = work();
    let p = plugin(tmp.path(), "breaks");
    let (pid, _) = who(show(&p, tmp.path(), "a.doc"));
    // It ends with the second request, which a new one answers.
    let (next, served) = who(show(&p, tmp.path(), "once"));
    assert!(next != pid && served == 1);
    // A file that always breaks it says why, and is not tried for ever.
    assert!(matches!(show(&p, tmp.path(), "crash"), Err(PluginError::Remote(m)) if m == "it broke"));
    // What is not a message ends it: nobody knows what comes next.
    assert!(matches!(show(&p, tmp.path(), "junk"), Err(PluginError::Protocol(_))));
    assert_eq!(who(show(&p, tmp.path(), "a.doc")).1, 1);
}

#[test]
fn a_cancelled_answer_is_thrown_away() {
    let _alone = alone();
    let tmp = work();
    let p = plugin(tmp.path(), "cancelled");
    let (pid, _) = who(show(&p, tmp.path(), "a.doc"));
    let slow = tmp.path().join("slow");
    fs::write(&slow, "").unwrap();
    let mut told = 0;
    let r = p.render_preview_with(&slow, false, &Options::new(), T, &mut |progress| {
        told += usize::from(progress.is_some());
        told < 2
    });
    assert!(matches!(r, Err(PluginError::Cancelled)));
    // Meanwhile another one answers.
    let (other, _) = who(show(&p, tmp.path(), "b.doc"));
    assert_ne!(other, pid);
    std::thread::sleep(Duration::from_millis(900));
    // Both are ready, and the late answer has gone to nobody.
    for _ in 0..3 {
        let (now, _) = who(show(&p, tmp.path(), "a.doc"));
        assert!(now == pid || now == other);
    }
}

#[test]
fn one_that_hangs_is_ended() {
    let _alone = alone();
    let tmp = work();
    let p = plugin(tmp.path(), "hangs");
    let (pid, _) = who(show(&p, tmp.path(), "a.doc"));
    let file = tmp.path().join("hang");
    fs::write(&file, "").unwrap();
    let begun = Instant::now();
    let r = p.render_preview(&file, false, Duration::from_millis(300));
    assert!(matches!(r, Err(PluginError::Timeout(_))));
    assert!(begun.elapsed() < Duration::from_secs(5));
    if cfg!(target_os = "linux") {
        assert!(!alive(pid));
    }
    // Many that nobody wants do not keep the next one waiting.
    for _ in 0..5 {
        let r = p.render_preview_with(&file, false, &Options::new(), T, &mut |_| false);
        assert!(matches!(r, Err(PluginError::Cancelled)));
    }
    let begun = Instant::now();
    assert_eq!(who(show(&p, tmp.path(), "a.doc")).1, 1);
    assert!(begun.elapsed() < Duration::from_secs(10));
}

#[test]
fn several_at_the_same_time() {
    let _alone = alone();
    let tmp = work();
    let p = plugin(tmp.path(), "many");
    let mut pids: Vec<u32> = std::thread::scope(|s| {
        let ask = |i: usize| {
            let (p, root) = (&p, tmp.path());
            move || {
                let calls = (0..10).map(|n| who(show(p, root, &format!("{i}-{n}.doc"))).0);
                calls.collect::<Vec<_>>()
            }
        };
        let threads: Vec<_> = (0..8).map(|i| s.spawn(ask(i))).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(pids.len(), 80);
    pids.sort_unstable();
    pids.dedup();
    assert!(pids.len() <= 3, "{} programs", pids.len());
}

#[test]
fn what_it_may_do_is_not_kept() {
    if !sandbox::available() {
        return;
    }
    let _alone = alone();
    let tmp = work();
    let mut p = plugin(tmp.path(), "confined");
    p.policy = sandbox::Policy {
        sandbox: true,
        ..Default::default()
    };
    // It stays ready though the thread that asked first has ended.
    let first = std::thread::scope(|s| s.spawn(|| who(show(&p, tmp.path(), "a.doc"))).join().unwrap());
    std::thread::sleep(Duration::from_millis(200));
    let again = who(show(&p, tmp.path(), "b.doc"));
    assert_eq!((first.1, again.1), (1, 2));
    assert_eq!(
        show(&p, tmp.path(), "touch").unwrap().message.as_deref(),
        Some("denied")
    );
    // With another permission, it is another program.
    p.policy.granted.insert(ferret_plugins::Permission::Network);
    assert_eq!(who(show(&p, tmp.path(), "a.doc")).1, 1);
}

#[test]
fn pages_and_their_text() {
    let tmp = work();
    let p = plugin(tmp.path(), "pages");
    assert!(p.previewer_of(Path::new("/x/A.DOC"), false).unwrap().lazy_pages);
    let r = show(&p, tmp.path(), "a.doc").unwrap();
    assert_eq!((r.total_pages, r.page_sizes.as_slice()), (Some(5), &[[100, 200]][..]));
    let file = tmp.path().join("a.doc");
    let part = |page, area| Part { page, width: 800, area };
    let parts = [part(3, None), part(2, None), part(1, Some([0, 512, 256, 256]))];
    let frames = p
        .render_parts(&file, true, &Options::new(), &parts, T, &mut |_| true)
        .unwrap();
    // The one refused leaves its place empty, and the others keep theirs.
    let got: Vec<Option<bool>> = frames
        .iter()
        .map(|f| Some(f.as_ref()?.path.to_string_lossy().ends_with("-3.png")))
        .collect();
    assert_eq!(got, [Some(true), None, Some(false)]);
    for frame in frames.into_iter().flatten() {
        let _ = fs::remove_file(frame.path);
    }
    let texts = p.page_texts(&file, &Options::new(), 4, 4, T, &mut |_| true).unwrap();
    assert_eq!(texts, ["page 4", "page 5", "", ""]);
}

#[test]
fn controls_and_what_is_chosen() {
    let tmp = work();
    let p = plugin(tmp.path(), "controls");
    let controls = &p.previewer_of(Path::new("a.doc"), false).unwrap().controls;
    assert_eq!(controls[0].kind, ControlKind::Choice);
    assert_eq!(
        (controls[0].label_in("es"), controls[0].label_in("en")),
        ("Agrupar por", "Group by")
    );
    assert_eq!(controls[0].options[1].label_in("es"), "Semana");
    let file = tmp.path().join("a.doc");
    fs::write(&file, "").unwrap();
    let sent = |chosen: &Options| -> serde_json::Value {
        let r = p.render_preview_with(&file, false, chosen, T, &mut |_| true).unwrap();
        serde_json::from_str(&r.message.unwrap()).unwrap()
    };
    // From the beginning it has the values of all of them, and only possible ones.
    let begin = serde_json::json!({"by": "week", "hidden": false, "find": "", "kinds": ["a"]});
    assert_eq!(sent(&Options::new()), begin);
    let text = |s: &str| OptionValue::Text(s.to_owned());
    let chosen: Options = [
        ("by".to_owned(), text("year")),
        ("hidden".to_owned(), OptionValue::Flag(true)),
        ("find".to_owned(), text(&format!("a\n{}", "b".repeat(400)))),
        ("sheet".to_owned(), text("a")),
    ]
    .into();
    let got = sent(&chosen);
    assert_eq!(
        (&got["by"], &got["hidden"], &got["sheet"]),
        (&"week".into(), &true.into(), &"a".into())
    );
    assert_eq!(got["find"].as_str().unwrap().len(), 200);
    // Of those in the answer, only the ones that make sense.
    let r = p.render_preview(&file, false, T).unwrap();
    assert_eq!(r.controls.len(), 1);
    assert_eq!(r.controls[0].label, "Sheet");
}

#[test]
fn manifests_of_several_versions() {
    let tmp = work();
    let p = plugin(tmp.path(), "versions");
    assert_eq!(p.manifest.api, 4);
    let put = |name: &str, text: String| fs::write(p.dir.join(name), text).unwrap();
    // One for a later Ferret, with keys that this one does not know.
    put(
        "plugin.api4.toml",
        format!("api = 4\nid = \"versions\"\n{HEAD}requires = [\"hologram\"]\nfuture = 1\n"),
    );
    assert_eq!(Plugin::load(&p.dir).unwrap().manifest.api, 2);
    put("plugin.api3.toml", format!("api = 3\nid = \"versions\"\n{HEAD}"));
    assert_eq!(Plugin::load(&p.dir).unwrap().manifest.api, 3);
    // With no other, it says that Ferret has to be updated.
    fs::remove_file(p.dir.join("plugin.api3.toml")).unwrap();
    fs::remove_file(p.dir.join("plugin.toml")).unwrap();
    let error = |dir: &PathBuf| Plugin::load(dir).unwrap_err().to_string();
    put(
        "plugin.api4.toml",
        format!("api = 4\nid = \"versions\"\n{HEAD}requires = [\"hologram\"]\n"),
    );
    assert!(error(&p.dir).contains("update Ferret"));
    // A mistake is said, not hidden by an older one.
    put("plugin.toml", format!("api = 2\nid = \"versions\"\n{HEAD}"));
    put(
        "plugin.api4.toml",
        format!("api = 4\nid = \"versions\"\n{HEAD}sesion = true\n"),
    );
    assert!(error(&p.dir).contains("sesion"));
    put(
        "plugin.api4.toml",
        format!("api = 3\nid = \"versions\"\n{HEAD}session = true\n"),
    );
    assert!(error(&p.dir).contains("needs api = 4"));
    let control = "[[previewers]]\n[[previewers.controls]]\nid = \"a\"\ntype = \"choice\"\nlabel = \"A\"\n";
    put(
        "plugin.api4.toml",
        format!("api = 4\nid = \"versions\"\n{HEAD}{control}"),
    );
    assert!(error(&p.dir).contains("no options"));
}

/// `cargo test --release -p ferret-plugins --test api_v4 -- --ignored --nocapture`
#[test]
#[ignore = "measures time"]
fn how_long_a_warm_call_takes() {
    let _alone = alone();
    let tmp = work();
    let mut p = plugin(tmp.path(), "timed");
    assert!(repository_of(Path::new("/")).is_none());
    for confined in [false, true] {
        if confined && !sandbox::available() {
            continue;
        }
        p.policy.sandbox = confined;
        let time = |n: usize| {
            let mut all: Vec<Duration> = (0..n)
                .map(|_| {
                    let begun = Instant::now();
                    who(show(&p, tmp.path(), "a.doc"));
                    begun.elapsed()
                })
                .collect();
            all.sort_unstable();
            (all[n / 2], all[n * 95 / 100])
        };
        let (cold, _) = time(1);
        let (half, most) = time(500);
        println!("sandbox {confined}: first {cold:?}, then {half:?} (95 %: {most:?})");
        assert!(half < Duration::from_millis(2));
    }
}
