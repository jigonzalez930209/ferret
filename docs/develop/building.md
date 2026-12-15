# Building from source

## Requirements

- **Rust**: the toolchain pinned in `rust-toolchain.toml` (rustup installs it on the
  first build).
- **crisol**: Ferret depends on [crisol](https://github.com/jigonzalez930209/crisol) as a
  path dependency, so clone it **next to** Ferret.
- **A C compiler**, used by the BLAKE3 crate's optimized code: GCC or Clang on Linux,
  Xcode command-line tools on macOS, Visual Studio Build Tools on Windows.
- **Linux only**: the development files of `libxkbcommon` and Wayland:

  ```bash
  sudo apt install libxkbcommon-dev libwayland-dev     # Debian, Ubuntu
  sudo dnf install libxkbcommon-devel wayland-devel    # Fedora
  ```

## Build and run

```bash
git clone https://github.com/jigonzalez930209/crisol
git clone https://github.com/jigonzalez930209/ferret
cd ferret
cargo run --release -p ferret-app -- ~/some/folder
```

## Packages

| System | Command | Output |
|---|---|---|
| Linux | `scripts/package.sh` | `dist/ferret-rs-<ver>-linux-<arch>.tar.gz` |
| Linux, install for your user | `PREFIX=~/.local scripts/package.sh install` | binary, menu entry and icon in `~/.local` |
| Windows (Git Bash) | `scripts/package-windows.sh` | `dist/ferret-rs-<ver>-windows-x86_64.zip` |
| macOS | `scripts/package-macos.sh` | `dist/ferret-rs-<ver>-macos-<arch>.zip` with `Ferret.app` |

## Disk usage

The workspace is set up to keep `target/` small: no incremental compilation, no debug
info, and dependencies built once with light optimization (`opt-level = 1`) so
hashing, image decoding and highlighting stay fast in debug builds. Backtraces still
show function names. A full build with tests is about 2 GB.
