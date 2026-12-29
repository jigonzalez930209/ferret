//! Plugins that stay ready (API 4, `session = true`): a program answers one request after
//! another, so the next one does not wait for it to start.
//!
//! A program is only used again by a call that would have started it in the very same way:
//! the same confinement, granted permissions and folders. It serves one request at a time,
//! and answers are matched by their `id`, so one that comes late is never taken for
//! another. It is closed after a while without work, when it holds too much memory, and
//! when what it may do changes.
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{ChildStderr, ChildStdin, ChildStdout};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

use crate::manifest::PluginError;
use crate::protocol::{MAX_RESPONSE, Progress, RpcReply, progress_of};
use crate::runner::{Child, Launch, MAX_WORKING};
use crate::sandbox;

/// How long a program without work is kept.
const IDLE: Duration = Duration::from_secs(90);
/// Programs of one plugin at the same time, and of all.
const MOST_OF_ONE: usize = 3;
const MOST: usize = 12;
/// Memory of a program without work, and of all of them, that is worth being ready.
const MAX_IDLE_BYTES: u64 = 512 << 20;
const MAX_ALL_IDLE_BYTES: u64 = 1 << 30;
const LOOK_AT_MEMORY: Duration = Duration::from_secs(5);
const MAX_ERROR_BYTES: usize = 4096;

/// The programs kept ready.
pub mod sessions {
    /// Closes those of a plugin now, also one that is answering: its files are about to
    /// change or to be deleted.
    pub fn close(plugin: &str) {
        super::pool().close(|id| id == plugin);
    }

    /// Closes them all, on leaving.
    pub fn close_all() {
        super::pool().close(|_| true);
    }

    /// Closes those without work now, and the others when they answer: what the plugins may
    /// do has changed.
    pub fn renew() {
        super::pool().renew();
    }
}

pub(crate) fn pool() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| Pool::new(IDLE))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

enum Heard {
    Progress(Progress),
    Answer(Box<RpcReply>),
    /// Not a message: what follows cannot be trusted.
    Broken(String),
}

/// What the thread that reads a program shares with those that ask it.
struct Status {
    /// The request it is working on.
    asked: Option<u64>,
    /// Who waits for the answer; nobody when it was cancelled.
    to: Option<Sender<Heard>>,
    /// One that was cancelled has until then to finish.
    until: Option<Instant>,
    /// Without work since then.
    since: Instant,
    /// It ended, with these last words.
    dead: Option<String>,
    /// Ferret closed it.
    closed: bool,
    /// Not to be used again.
    retired: bool,
}

struct Worker {
    plugin: String,
    launch: Launch,
    /// What was mounted when it started.
    mounts: u64,
    pid: u32,
    child: Mutex<Child>,
    stdin: Mutex<Option<ChildStdin>>,
    status: Arc<Mutex<Status>>,
}

impl Worker {
    fn is_idle(&self) -> bool {
        let s = lock(&self.status);
        s.asked.is_none() && s.dead.is_none() && !s.closed
    }

    fn idle_since(&self) -> Instant {
        lock(&self.status).since
    }

    /// Ends the program and waits for it, so that its files can be replaced.
    fn close(&self) {
        lock(&self.status).closed = true;
        *lock(&self.stdin) = None;
        let mut child = lock(&self.child);
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.close();
    }
}

#[derive(Default)]
struct Workers {
    all: Vec<Arc<Worker>>,
    /// The plugins of those that are being started.
    starting: Vec<String>,
}

impl Workers {
    /// Takes out those that `gone` says, to be closed once this is unlocked.
    fn take(&mut self, mut gone: impl FnMut(&Worker) -> bool) -> Vec<Arc<Worker>> {
        self.all.extract_if(.., |w| gone(w)).collect()
    }
}

struct Shared {
    workers: Mutex<Workers>,
    /// A program finished its work.
    freed: Condvar,
    idle: Duration,
}

impl Shared {
    fn tell_it_is_free(&self) {
        // Whoever is looking has either seen it or is waiting already.
        drop(lock(&self.workers));
        self.freed.notify_all();
    }
}

struct Start {
    launch: Launch,
    to: Sender<std::io::Result<Child>>,
}

pub(crate) struct Pool {
    shared: Arc<Shared>,
    /// Programs are started by a thread that does not end: bubblewrap ends with the thread
    /// that started it, not with the process.
    starter: Sender<Start>,
}

impl Pool {
    pub(crate) fn new(idle: Duration) -> Self {
        let shared = Arc::new(Shared {
            workers: Mutex::default(),
            freed: Condvar::new(),
            idle,
        });
        let (starter, asked) = crossbeam_channel::unbounded();
        let weak = Arc::downgrade(&shared);
        let spawned = std::thread::Builder::new()
            .name("ferret-sessions".into())
            .spawn(move || keep(&asked, &weak));
        if let Err(e) = spawned {
            log::error!("cannot keep plugins ready: {e}");
        }
        Self { shared, starter }
    }

    pub(crate) fn close(&self, which: impl Fn(&str) -> bool) {
        let gone = lock(&self.shared.workers).take(|w| which(&w.plugin));
        gone.iter().for_each(|w| w.close());
    }

    fn renew(&self) {
        let gone = lock(&self.shared.workers).take(|w| {
            lock(&w.status).retired = true;
            w.is_idle()
        });
        drop(gone);
    }

    /// One request to a program of `plugin` started as `launch`.
    pub(crate) fn call(
        &self,
        plugin: &str,
        launch: &Launch,
        method: &str,
        params: &serde_json::Value,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<RpcReply, PluginError> {
        let (worker, ready) = self.worker(plugin, launch, false, timeout, watch)?;
        match self.ask(&worker, method, params, timeout, watch) {
            // It may have been ending since before. Asked once more to one just started, which
            // is safe: only actions change things, and they are not asked here.
            Err(Failure::Ended(_)) if ready => {
                let (worker, _) = self.worker(plugin, launch, true, timeout, watch)?;
                self.ask(&worker, method, params, timeout, watch)
            }
            other => other,
        }
        .map_err(|failure| match failure {
            Failure::Told(error) => error,
            Failure::Ended(words) if words.is_empty() => PluginError::NoResponse,
            Failure::Ended(words) if !launch.wrapper.is_empty() && sandbox::lost_a_mount(&words) => {
                PluginError::Spawn(std::io::Error::other(words))
            }
            Failure::Ended(words) => PluginError::Remote(words),
        })
    }

    /// A program without work, marked as working, and whether it was ready.
    fn worker(
        &self,
        plugin: &str,
        launch: &Launch,
        fresh: bool,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<(Arc<Worker>, bool), PluginError> {
        let begun = Instant::now();
        let mounts = if launch.wrapper.is_empty() { 0 } else { mounts() };
        loop {
            // Closed when this is dropped, with nothing locked.
            let mut gone;
            let mut workers = lock(&self.shared.workers);
            gone = workers.take(|w| {
                let idle = w.is_idle();
                lock(&w.status).dead.is_some() || (idle && !w.launch.wrapper.is_empty() && w.mounts != mounts)
            });
            let of_plugin = |w: &Worker| w.plugin == plugin;
            if !fresh
                && let Some(ready) = workers
                    .all
                    .iter()
                    .find(|w| of_plugin(w) && w.launch == *launch && !lock(&w.status).retired && w.is_idle())
            {
                let ready = ready.clone();
                // Nobody else can take it: `workers` is locked.
                lock(&ready.status).asked = Some(0);
                return Ok((ready, true));
            }
            let mine = workers.all.iter().filter(|w| of_plugin(w)).count()
                + workers.starting.iter().filter(|p| *p == plugin).count();
            if mine >= MOST_OF_ONE {
                // One for something else that is resting, or one whose work nobody wants.
                // Not one that could answer this and has just finished: it is taken next time.
                let other = |w: &Worker| fresh || w.launch != *launch || lock(&w.status).retired;
                let rest = workers
                    .all
                    .iter()
                    .filter(|w| of_plugin(w) && other(w) && w.is_idle())
                    .min_by_key(|w| w.idle_since());
                let unwanted = || {
                    let until = |w: &Arc<Worker>| lock(&w.status).until;
                    workers
                        .all
                        .iter()
                        .filter(|w| of_plugin(w) && until(w).is_some())
                        .min_by_key(|w| until(w))
                };
                let Some(out) = rest.or_else(unwanted).cloned() else {
                    let (guard, _) = self
                        .shared
                        .freed
                        .wait_timeout(workers, Duration::from_millis(50))
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    drop(guard);
                    if !watch(None) {
                        return Err(PluginError::Cancelled);
                    }
                    if begun.elapsed() >= timeout {
                        return Err(PluginError::Timeout(timeout));
                    }
                    continue;
                };
                gone.extend(workers.take(|w| std::ptr::eq(w, &raw const *out)));
            } else if workers.all.len() + workers.starting.len() >= MOST {
                let rest = workers
                    .all
                    .iter()
                    .filter(|w| w.is_idle())
                    .min_by_key(|w| w.idle_since());
                if let Some(out) = rest.cloned() {
                    gone.extend(workers.take(|w| std::ptr::eq(w, &raw const *out)));
                }
            }
            workers.starting.push(plugin.to_owned());
            drop(workers);
            drop(gone);
            let started = self.start(plugin, launch, mounts);
            let mut workers = lock(&self.shared.workers);
            if let Some(i) = workers.starting.iter().position(|p| p == plugin) {
                workers.starting.swap_remove(i);
            }
            let worker = started.map_err(PluginError::Spawn)?;
            workers.all.push(worker.clone());
            return Ok((worker, false));
        }
    }

    fn start(&self, plugin: &str, launch: &Launch, mounts: u64) -> std::io::Result<Arc<Worker>> {
        let ended = || std::io::Error::other("the thread that starts plugins has ended");
        let (to, started) = crossbeam_channel::bounded(1);
        let start = Start {
            launch: launch.clone(),
            to,
        };
        self.starter.send(start).map_err(|_| ended())?;
        let mut child = started.recv().map_err(|_| ended())??;
        let status = Arc::new(Mutex::new(Status {
            // It is started because there is something to ask.
            asked: Some(0),
            to: None,
            until: None,
            since: Instant::now(),
            dead: None,
            closed: false,
            retired: false,
        }));
        let pipes = (child.stdout.take(), child.stderr.take());
        let worker = Arc::new(Worker {
            plugin: plugin.to_owned(),
            launch: launch.clone(),
            mounts,
            pid: child.id(),
            stdin: Mutex::new(child.stdin.take()),
            child: Mutex::new(child),
            status: status.clone(),
        });
        if let (Some(out), Some(err)) = pipes {
            let shared = Arc::downgrade(&self.shared);
            std::thread::Builder::new()
                .name("ferret-session".into())
                .spawn(move || listen(out, err, &status, &shared))?;
        }
        Ok(worker)
    }

    fn ask(
        &self,
        worker: &Arc<Worker>,
        method: &str,
        params: &serde_json::Value,
        timeout: Duration,
        watch: &mut dyn FnMut(Option<Progress>) -> bool,
    ) -> Result<RpcReply, Failure> {
        static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let (to, heard) = crossbeam_channel::unbounded();
        {
            let mut status = lock(&worker.status);
            if let Some(words) = &status.dead {
                return Err(Failure::Ended(words.clone()));
            }
            status.asked = Some(id);
            status.to = Some(to);
        }
        let request = serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if let Some(stdin) = lock(&worker.stdin).as_mut() {
            // When it cannot be written the program has ended, and its thread says so.
            let _ = writeln!(stdin, "{request}").and_then(|()| stdin.flush());
        }
        let started = Instant::now();
        let mut last = started;
        let wait = Duration::from_millis(100).min(timeout);
        loop {
            let go_on = match heard.recv_timeout(wait) {
                Ok(Heard::Answer(reply)) => return Ok(*reply),
                Ok(Heard::Broken(why)) => {
                    self.discard(worker);
                    return Err(Failure::Told(PluginError::Protocol(why)));
                }
                Ok(Heard::Progress(progress)) => {
                    last = Instant::now();
                    watch(Some(progress))
                }
                Err(RecvTimeoutError::Timeout) => watch(None),
                Err(RecvTimeoutError::Disconnected) => {
                    let (closed, words) = {
                        let status = lock(&worker.status);
                        (status.closed, status.dead.clone())
                    };
                    self.discard(worker);
                    return Err(if closed {
                        Failure::Told(PluginError::Cancelled)
                    } else {
                        Failure::Ended(words.unwrap_or_default())
                    });
                }
            };
            if !go_on {
                // It finishes by itself, and what it answers is thrown away.
                let mut status = lock(&worker.status);
                status.to = None;
                status.until = status.asked.map(|_| Instant::now() + timeout);
                return Err(Failure::Told(PluginError::Cancelled));
            }
            if last.elapsed() >= timeout || started.elapsed() >= MAX_WORKING {
                self.discard(worker);
                return Err(Failure::Told(PluginError::Timeout(timeout)));
            }
        }
    }

    fn discard(&self, worker: &Arc<Worker>) {
        let gone = lock(&self.shared.workers).take(|w| std::ptr::eq(w, &raw const **worker));
        drop(gone);
        worker.close();
        self.shared.tell_it_is_free();
    }

    #[cfg(all(test, unix))]
    fn count(&self) -> usize {
        lock(&self.shared.workers).all.len()
    }
}

enum Failure {
    /// The program ended without an answer, with these words.
    Ended(String),
    Told(PluginError),
}

/// Reads what a program says until it ends.
fn listen(out: ChildStdout, err: ChildStderr, status: &Mutex<Status>, shared: &Weak<Shared>) {
    let words: Arc<Mutex<Vec<u8>>> = Arc::default();
    let (over_tx, over) = crossbeam_channel::bounded::<()>(0);
    let kept = words.clone();
    std::thread::spawn(move || {
        last_words(err, &kept);
        drop(over_tx);
    });
    let mut out = BufReader::new(out);
    loop {
        let mut line = Vec::new();
        // One byte more, to tell a line that is too long from one that just fits.
        let read = (&mut out).take(MAX_RESPONSE as u64 + 1).read_until(b'\n', &mut line);
        if !matches!(read, Ok(1..)) {
            break;
        }
        let line = String::from_utf8_lossy(&line);
        if line.trim().is_empty() {
            continue;
        }
        if let Some(progress) = progress_of(&line) {
            if let Some(to) = &lock(status).to {
                let _ = to.send(Heard::Progress(progress));
            }
            continue;
        }
        let too_long = line.len() > MAX_RESPONSE;
        let told = match serde_json::from_str::<RpcReply>(line.trim()) {
            Ok(reply) if !too_long => Heard::Answer(Box::new(reply)),
            Ok(_) => Heard::Broken("the answer is too long".into()),
            Err(e) => Heard::Broken(e.to_string()),
        };
        let mut s = lock(status);
        if let Heard::Answer(reply) = &told {
            // One without an id is about what it was asked last: it could not read it.
            let ours = reply.id.is_null() || (reply.id.is_u64() && reply.id.as_u64() == s.asked);
            if s.asked.is_none() || !ours {
                continue;
            }
        }
        // Free before it is known, so that whoever waits finds it ready.
        let broken = matches!(told, Heard::Broken(_));
        let to = s.to.take();
        if !broken {
            s.asked = None;
            s.until = None;
            s.since = Instant::now();
        }
        drop(s);
        let unread = match to {
            Some(to) => to.send(told).err().map(|e| e.0),
            None => Some(told),
        };
        if let Some(Heard::Answer(reply)) = unread {
            forget_pictures(&reply);
        }
        if broken {
            break;
        }
        if let Some(shared) = shared.upgrade() {
            shared.tell_it_is_free();
        }
    }
    let _ = over.recv_timeout(Duration::from_secs(1));
    let words = String::from_utf8_lossy(&lock(&words)).trim().to_owned();
    let mut s = lock(status);
    s.dead = Some(words);
    s.to = None;
    drop(s);
    if let Some(shared) = shared.upgrade() {
        shared.tell_it_is_free();
    }
}

/// Deletes the pictures of an answer that nobody will read.
fn forget_pictures(reply: &RpcReply) {
    let Some(response) = &reply.result else { return };
    let Ok(shared) = sandbox::frames_dir().canonicalize() else {
        return;
    };
    let files = response.frames.iter().map(|f| &f.path).chain(&response.scene);
    for file in files
        .filter_map(|f| f.canonicalize().ok())
        .filter(|f| f.starts_with(&shared))
    {
        let _ = std::fs::remove_file(file);
    }
}

/// Reads the errors to the end, or the program would stop, and keeps the last ones.
fn last_words(mut err: ChildStderr, kept: &Mutex<Vec<u8>>) {
    let mut piece = [0; 1024];
    while let Ok(n @ 1..) = err.read(&mut piece) {
        let mut kept = lock(kept);
        kept.extend_from_slice(&piece[..n]);
        let extra = kept.len().saturating_sub(MAX_ERROR_BYTES);
        kept.drain(..extra);
    }
}

/// The thread that starts the programs and closes those that are not worth keeping.
fn keep(asked: &Receiver<Start>, shared: &Weak<Shared>) {
    let mut looked = Instant::now();
    loop {
        let busy = shared.upgrade().is_some_and(|s| {
            let workers = lock(&s.workers);
            !workers.all.is_empty() || !workers.starting.is_empty()
        });
        let start = if busy {
            match asked.recv_timeout(Duration::from_secs(1)) {
                Ok(start) => Some(start),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match asked.recv() {
                Ok(start) => Some(start),
                Err(_) => return,
            }
        };
        if let Some(Start { launch, to }) = start {
            // Nobody waits any more: the program is ended, not left behind.
            if let Err(crossbeam_channel::SendError(Ok(mut child))) = to.send(launch.start()) {
                let _ = child.kill();
                let _ = child.wait();
            }
            continue;
        }
        let Some(shared) = shared.upgrade() else { return };
        close_the_old(&shared);
        if looked.elapsed() >= LOOK_AT_MEMORY {
            looked = Instant::now();
            close_the_big(&shared);
        }
    }
}

fn close_the_old(shared: &Shared) {
    let now = mounts();
    let gone = lock(&shared.workers).take(|w| {
        let idle = w.is_idle();
        let s = lock(&w.status);
        let late = s.until.is_some_and(|until| until <= Instant::now());
        let old = idle && (s.retired || s.since.elapsed() >= shared.idle);
        old || late || s.dead.is_some() || (idle && !w.launch.wrapper.is_empty() && w.mounts != now)
    });
    drop(gone);
}

fn close_the_big(shared: &Shared) {
    let mut idle: Vec<(Instant, u32)> = {
        let workers = lock(&shared.workers);
        let idle = workers.all.iter().filter(|w| w.is_idle());
        idle.map(|w| (w.idle_since(), w.pid)).collect()
    };
    if idle.is_empty() {
        return;
    }
    // The ones used last are the first to stay.
    idle.sort_by_key(|(since, _)| std::cmp::Reverse(*since));
    let memory = memory_of(&idle.iter().map(|(_, pid)| *pid).collect::<Vec<_>>());
    let out = too_big(&memory);
    if out.is_empty() {
        return;
    }
    let gone = lock(&shared.workers).take(|w| out.contains(&w.pid) && w.is_idle());
    drop(gone);
}

/// Of programs without work and their memory, the last used first, those to close.
fn too_big(memory: &[(u32, u64)]) -> Vec<u32> {
    let mut all = 0;
    let mut out = Vec::new();
    for (pid, bytes) in memory {
        if *bytes > MAX_IDLE_BYTES || all + bytes > MAX_ALL_IDLE_BYTES {
            out.push(*pid);
        } else {
            all += bytes;
        }
    }
    out
}

/// The memory of these processes, each with those it has started: the sandbox is one, and
/// the plugin another inside it.
fn memory_of(roots: &[u32]) -> Vec<(u32, u64)> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    let what = ProcessRefreshKind::nothing().with_memory();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, what);
    let mut sums: Vec<(u32, u64)> = roots.iter().map(|pid| (*pid, 0)).collect();
    for process in system.processes().values() {
        // Threads are listed too, with the memory of their process.
        if process.thread_kind().is_some() {
            continue;
        }
        let mut at = Some(process.pid());
        // A chain of parents is short; one that goes round has no end.
        for _ in 0..64 {
            let Some(pid) = at else { break };
            if let Some((_, sum)) = sums.iter_mut().find(|(root, _)| *root == pid.as_u32()) {
                *sum += process.memory();
                break;
            }
            at = system.process(pid).and_then(sysinfo::Process::parent);
        }
    }
    sums
}

/// What is mounted now. A disk that is plugged in later could be seen by a sandbox that is
/// already running, and without being read-only as the rest is.
fn mounts() -> u64 {
    if !cfg!(target_os = "linux") {
        return 0;
    }
    let mut hash = DefaultHasher::new();
    std::fs::read("/proc/self/mountinfo")
        .unwrap_or_default()
        .hash(&mut hash);
    hash.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_big_ones_are_closed_and_the_last_used_stay() {
        let mb = |n: u64| n << 20;
        assert!(too_big(&[(1, mb(100)), (2, mb(400))]).is_empty());
        assert_eq!(too_big(&[(1, mb(600)), (2, mb(400))]), [1]);
        assert_eq!(too_big(&[(1, mb(500)), (2, mb(500)), (3, mb(100)), (4, mb(10))]), [3]);
    }

    #[cfg(unix)]
    fn launch(dir: &std::path::Path, script: &str) -> Launch {
        std::fs::write(dir.join("main.py"), script).unwrap();
        Launch {
            wrapper: Vec::new(),
            exe: "python3".into(),
            args: vec!["main.py".into()],
            dir: dir.to_path_buf(),
            data: None,
            agent: false,
            alone: false,
            #[cfg(windows)]
            limits: None,
        }
    }

    #[cfg(unix)]
    #[test]
    fn one_without_work_is_closed_and_its_memory_is_known() {
        let dir = tempfile::tempdir().unwrap();
        let script = "import sys, json\nkept = b'x' * (30 << 20)\nfor line in sys.stdin:\n    r = json.loads(line)\n    \
                      print(json.dumps({'jsonrpc': '2.0', 'id': r['id'], 'result': {}}), flush=True)\n";
        let launch = launch(dir.path(), script);
        let pool = Pool::new(Duration::from_millis(1500));
        let t = Duration::from_secs(20);
        for _ in 0..3 {
            pool.call("p", &launch, "x", &serde_json::json!({}), t, &mut |_| true)
                .unwrap();
        }
        assert_eq!(pool.count(), 1);
        let pid = lock(&pool.shared.workers).all[0].pid;
        let (_, bytes) = memory_of(&[pid])[0];
        assert!((30 << 20..300 << 20).contains(&bytes), "{bytes}");
        let begun = Instant::now();
        while pool.count() > 0 && begun.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(pool.count(), 0);
        assert!(begun.elapsed() >= Duration::from_secs(1), "closed too soon");
        // And another one is started when it is needed.
        pool.call("p", &launch, "x", &serde_json::json!({}), t, &mut |_| true)
            .unwrap();
        assert_eq!(pool.count(), 1);
    }

    /// In release, as the other budgets: `cargo test --release -p ferret-plugins --lib budget -- --ignored`
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "timing: meant for a release build"]
    fn budget_of_the_programs_kept_ready() {
        let dir = tempfile::tempdir().unwrap();
        // The memory asked for is written, so it is really taken.
        let script = "import sys, json\nkept = b''\nfor line in sys.stdin:\n    r = json.loads(line)\n    \
                      mb = r['params'].get('mb')\n    kept = b'x' * (mb << 20) if mb else kept\n    \
                      print(json.dumps({'jsonrpc': '2.0', 'id': r['id'], 'result': {}}), flush=True)\n";
        let launch = launch(dir.path(), script);
        let pool = Pool::new(IDLE);
        let t = Duration::from_secs(20);
        let ask = |id: &str, mb: u64| {
            let begun = Instant::now();
            pool.call(id, &launch, "x", &serde_json::json!({ "mb": mb }), t, &mut |_| true)
                .unwrap();
            begun.elapsed()
        };
        ask("small", 0);
        let mut warm: Vec<Duration> = (0..200).map(|_| ask("small", 0)).collect();
        warm.sort_unstable();
        println!(
            "a call to one that is ready: {:?}, the slowest {:?}",
            warm[100], warm[199]
        );
        assert!(warm[100] < Duration::from_millis(2), "{:?}", warm[100]);

        // Six of 300 MiB, one of 600 and the small one: more than what may stay.
        for i in 0..6 {
            ask(&format!("p{i}"), 300);
        }
        ask("big", 600);
        ask("small", 0);
        let memory = || {
            let pids: Vec<u32> = lock(&pool.shared.workers).all.iter().map(|w| w.pid).collect();
            memory_of(&pids).iter().map(|(_, bytes)| bytes).sum::<u64>()
        };
        let before = memory();
        assert!(before > 2 * MAX_ALL_IDLE_BYTES, "{before}");
        let begun = Instant::now();
        while memory() > MAX_ALL_IDLE_BYTES && begun.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(200));
        }
        let after = memory();
        println!("{} MiB, and {} after {:?}", before >> 20, after >> 20, begun.elapsed());
        assert!(after <= MAX_ALL_IDLE_BYTES, "{after}");
        let left: Vec<String> = lock(&pool.shared.workers)
            .all
            .iter()
            .map(|w| w.plugin.clone())
            .collect();
        assert!(left.contains(&"small".to_owned()), "{left:?}");
        assert!(!left.contains(&"big".to_owned()), "{left:?}");
    }
}
