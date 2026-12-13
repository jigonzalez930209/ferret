# Contributing to Ferret

Thanks for helping! Bug reports, ideas, themes, plugins and code are all welcome.

## Set up

Ferret is built on [crisol](https://github.com/jigonzalez930209/crisol), used as a
path dependency: clone both repositories side by side.

```bash
git clone https://github.com/jigonzalez930209/crisol
git clone https://github.com/jigonzalez930209/ferret
cd ferret
cargo run -p ferret-app -- ~/some/folder
```

The toolchain is pinned in `rust-toolchain.toml`; `rustup` installs it on the first
build. On Linux you also need the development files of `libxkbcommon` and Wayland.

## Before you open a pull request

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- **The UI thread never does I/O.** Reading folders, previews, hashing, copying and
  plugin calls run on workers (`ferret_core::worker`) and report back over channels.
- **No `unwrap`, `expect` or `panic!` outside tests**: the workspace lints deny them.
- **Every platform**: Ferret builds for Linux, Windows and macOS. Put OS-specific code
  behind `ferret_core::platform` and prefer crates that work on all three.
- **Tests with the change**: the copy engine has integration tests in temporary
  folders; the app has headless end-to-end tests (`crates/ferret-app/tests`) that click,
  type and render. `FERRET_SCREENSHOTS=/tmp/shots cargo test -p ferret-app --tests`
  writes a PNG of each screen.
- **User-visible changes** go in `CHANGELOG.md` under `[Unreleased]` and in `docs/`.

## Documentation

The site lives in `docs/` (VitePress):

```bash
cd docs
npm install
npm run dev
```

## Releases

Maintainers add a `## [x.y.z]` section to `CHANGELOG.md`, merge it, and push a tag
`vx.y.z` from `main`. The release workflow builds and uploads Linux, Windows and macOS
packages.

## License

By contributing you agree that your work is dual-licensed under MIT and Apache-2.0,
like the rest of Ferret.
