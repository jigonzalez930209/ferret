# Ferret examples

Command-line programs that use the same crates as the app (no GUI), handy to try the
core, the copier and plugins in isolation.

| Example | Run |
|---|---|
| `list` | `cargo run -p ferret-examples --example list -- ~/Downloads [filter]` |
| `search` | `cargo run -p ferret-examples --example search -- ~/github main.rs` |
| `properties` | `cargo run -p ferret-examples --example properties -- Cargo.toml` |
| `preview` | `cargo run -p ferret-examples --example preview -- crates/ferret-core/src/lib.rs` |
| `copy` | `cargo run -p ferret-examples --example copy -- src1 src2 /dest` (`p` pause/resume, `c` cancel) |
| `plugins` | `cargo run -p ferret-examples --example plugins -- README.md` |

The bundled plugins and themes live in [`../plugins`](../plugins) and [`../themes`](../themes).
