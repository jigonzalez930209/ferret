#!/usr/bin/env bash
# Tests saved passwords in a session bus, home and keyring of their own, never the user's.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test -p ferret-core --lib --no-run
box=$(mktemp -d)
trap 'rm -rf "$box"' EXIT
mkdir -m 700 "$box/run"
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
env -u DBUS_SESSION_BUS_ADDRESS -u GNOME_KEYRING_CONTROL -u DISPLAY -u WAYLAND_DISPLAY \
  HOME="$box" XDG_RUNTIME_DIR="$box/run" XDG_DATA_HOME="$box/data" XDG_CONFIG_HOME="$box/config" \
  FERRET_TEST_KEYRING=1 timeout 100 dbus-run-session -- bash -c '
    printf test | gnome-keyring-daemon --unlock --components=secrets >/dev/null
    cargo test -p ferret-core --lib -- --ignored a_password_comes_back'
