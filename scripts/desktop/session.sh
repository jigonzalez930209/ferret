#!/usr/bin/env bash
# Runs a program in a GNOME desktop of its own that nobody sees: with its own home, its own
# buses and a screen in memory, so it neither sees nor touches the desktop of whoever runs it.
#
#   scripts/desktop/session.sh program [arguments]
#
# Needs gnome-shell, dbus and python3-gi with GTK 3 and AT-SPI.
set -euo pipefail
base=$(mktemp -d)
export HOME="$base/home" XDG_RUNTIME_DIR="$base/run" DESK_LOGS="${DESK_LOGS:-$base/logs}"
mkdir -p "$HOME" "$XDG_RUNTIME_DIR" "$DESK_LOGS"
chmod 700 "$XDG_RUNTIME_DIR"
unset DISPLAY WAYLAND_DISPLAY XAUTHORITY DBUS_SESSION_BUS_ADDRESS PULSE_SERVER XDG_SESSION_ID \
    XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME GNOME_SETUP_DISPLAY
# The bus looks for the real home, whatever HOME says.
export XDG_DATA_HOME="$HOME/.local/share"
# An empty one, and not that of the computer: the desktop would tell it that somebody has come in.
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$base/system"
dbus-daemon --session --nofork --nopidfile --address="$DBUS_SYSTEM_BUS_ADDRESS" 2>/dev/null &
system=$!
# Some that the desktop starts do not go with it: they have the folder in their arguments.
trap 'kill $system 2>/dev/null; pkill -u "$USER" -f -- "$base/run" || true; rm -rf "$base" 2>/dev/null || true' EXIT
export GSETTINGS_BACKEND=keyfile XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=wayland LC_ALL=C.UTF-8
# Nothing of this goes to the internet.
export http_proxy=http://127.0.0.1:9 https_proxy=http://127.0.0.1:9 ALL_PROXY=http://127.0.0.1:9
status=0
dbus-run-session -- bash -c '
    gsettings set org.gnome.shell welcome-dialog-last-shown-version 9999
    gsettings set org.gnome.desktop.interface toolkit-accessibility true
    gsettings set org.gnome.desktop.interface enable-animations false
    gnome-shell --headless --wayland --wayland-display ferret-desk --virtual-monitor 1600x1000 --unsafe-mode \
        >"$DESK_LOGS/shell.log" 2>&1 &
    shell=$!
    for _ in $(seq 200); do
        gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval 1 >/dev/null 2>&1 && break
        sleep 0.1
    done
    status=0
    "$@" || status=$?
    kill $shell
    wait $shell 2>/dev/null
    exit $status
' desk "$@" 2>"$DESK_LOGS/session.log" || status=$?
if [ "$status" != 0 ]; then tail -30 "$DESK_LOGS/session.log" >&2; fi
exit "$status"
