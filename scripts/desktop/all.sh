#!/usr/bin/env bash
# All the checks of check.py, two at a time (DESK_AT_ONCE), with their pictures and logs in a folder.
#
#   scripts/desktop/all.sh <ferret-rs> [folder]
set -euo pipefail
ferret=$(realpath "${1:?the program}")
logs=$(realpath -m "${2:-target/desktop}")
cd "$(dirname "$0")"
export ferret logs
one() {
    export DESK_LOGS="$logs/${1// /-}"
    mkdir -p "$DESK_LOGS"
    # shellcheck disable=SC2086
    if timeout 120 ./session.sh ./check.py "$ferret" $1 >"$DESK_LOGS/result.txt" 2>&1; then
        echo "ok      $1"
    else
        echo "FAILED  $1"
        tail -25 "$DESK_LOGS/result.txt"
        return 1
    fi
}
export -f one
printf '%s\0' first reader "share wayland wayland" "share x11 x11" "share wayland x11" "share x11 wayland" |
    xargs -0 -P "${DESK_AT_ONCE:-2}" -I{} bash -c 'one "{}"'
