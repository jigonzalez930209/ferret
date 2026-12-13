# Crates and examples

| Crate | Purpose | Main items |
|---|---|---|
| `ferret-core` | Everything about files, without a window | `entry` (list, sort, filter), `search`, `ops` (create, rename, trash, delete), `places`, `preview`, `props` (properties, sizes, hashes), `settings`, `theme_file`, `worker`, `platform` |
| `ferret-copy` | The copy and move engine | `start`, `JobSpec`, `Handle` (pause, resume, cancel, resolve, verify), `Event` |
| `ferret-plugins` | Plugins | `Manifest`, `discover`, `Plugin::run_action`, `Plugin::render_preview` |
| `ferret-app` | The application | `App`, `Command`, views, dialogs, copier window |

## Examples

The `examples/` package has command-line programs that use the crates directly. They
are handy for trying the engine or debugging without the window.

| Example | Run |
|---|---|
| `list` | `cargo run -p ferret-examples --example list -- ~/Downloads [filter]` |
| `search` | `cargo run -p ferret-examples --example search -- ~/Projects main.rs` |
| `properties` | `cargo run -p ferret-examples --example properties -- Cargo.toml` |
| `preview` | `cargo run -p ferret-examples --example preview -- src/lib.rs` |
| `copy` | `cargo run -p ferret-examples --example copy -- src1 src2 /dest` |
| `plugins` | `cargo run -p ferret-examples --example plugins -- README.md` |

In `copy`, type `p` and <kbd>Enter</kbd> to pause or resume, and `c` to cancel.
Conflicts are asked on the terminal.

## Using the copy engine

```rust
use ferret_copy::{start, ConflictPolicy, Event, HashAlgo, JobSpec, Op};
use ferret_core::worker::noop_waker;

let mut spec = JobSpec::new(Op::Copy, vec!["photos".into()], "/backup".into());
spec.verify = Some(HashAlgo::Blake3);
spec.conflict = ConflictPolicy::Rename;
let job = start(spec, noop_waker());
for event in job.events.iter() {
    match event {
        Event::Progress(p) => println!("{:.0}%", p.fraction() * 100.0),
        Event::Log(line) => eprintln!("{line}"),
        Event::Finished(s) => { println!("{} done, {} failed", s.done, s.failed); break }
        _ => {}
    }
}
```
