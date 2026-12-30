#!/usr/bin/env bash
# The times of Ferret on this computer, and those of the copier of GNOME and of `cp`.
#   scripts/times.sh [folder on the disk to measure]
# It writes about a million empty files there, and takes them away. The trash is one of its own.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target/tmp
work=$(mktemp -d "${1:-$PWD/target/tmp}/times.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
export FERRET_BENCH=$work FERRET_BENCH_TRASH=1 XDG_DATA_HOME=$work/data
mkdir -p "$XDG_DATA_HOME"
echo "$(uname -sr) · $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2) · $(findmnt -no FSTYPE,SOURCE -T "$work")"
cargo test -q --release -p ferret-app --test times -- --ignored --nocapture --test-threads=1 | grep ' | ' || exit 1
cargo test -q --release -p ferret-copy --test many -- --ignored --nocapture | grep ': ' | grep -v result || exit 1

seconds() { local from=$EPOCHREALTIME; "$@" >/dev/null; echo "$from $EPOCHREALTIME" | awk '{printf "%.2f s\n", $2 - $1}'; }
if command -v gio >/dev/null; then
  mkdir "$work/gnome"
  (cd "$work/gnome" && for i in $(seq 20000); do printf '%2000s' x > "file $i.txt"; done)
  # Called for each 1,000: more do not fit in a command.
  gio_all() { printf '%s\0' "$work/gnome/"*.txt | xargs -0 -n 1000 gio "$@"; }
  echo "gio trash 20000 files: $(seconds gio_all trash)"
fi
