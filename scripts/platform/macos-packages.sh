#!/usr/bin/env bash
# Installs Ferret from the .dmg and from the .pkg, as a person does, and starts it.
# Usage: scripts/platform/macos-packages.sh <folder with the packages> <version> <out>
# It replaces /Applications/Ferret.app: only for a machine that is thrown away.
set -euo pipefail
dist=$1 version=$2 out=$3
[[ "${CI:-}" == true ]] || { echo "only for CI: it replaces the installed Ferret" >&2; exit 2; }
mkdir -p "$out"
app=/Applications/Ferret.app
volume=$(mktemp -d)
trap 'hdiutil detach "$volume" -quiet -force || true' EXIT

check() {
  local kind=$1
  codesign --verify --deep --strict "$app"
  plutil -lint "$app/Contents/Info.plist"
  [[ "$(defaults read "$app/Contents/Info" CFBundleShortVersionString)" == "$version" ]]
  "$app/Contents/MacOS/ferret-rs" --version | tee "$out/$kind-version.txt" | grep -F "$version"
  open -n "$app"
  local pid=""
  for _ in $(seq 30); do
    pid=$(pgrep -f "$app/Contents/MacOS/ferret-rs" | head -1 || true)
    [[ -n "$pid" ]] && break
    sleep 1
  done
  [[ -n "$pid" ]] || { echo "$kind: it did not start" >&2; exit 1; }
  sleep 12
  screencapture -x "$out/$kind.png" || true
  kill -0 "$pid" || { echo "$kind: it closed by itself" >&2; exit 1; }
  kill "$pid"
  while kill -0 "$pid" 2>/dev/null; do sleep 1; done
  echo "$kind: installed and started"
}

hdiutil verify "$dist"/*.dmg
hdiutil attach "$(ls "$dist"/*.dmg)" -mountpoint "$volume" -nobrowse -readonly
[[ "$(readlink "$volume/Applications")" == /Applications ]]
sudo rm -rf "$app"
cp -R "$volume/Ferret.app" /Applications/
check dmg

sudo rm -rf "$app"
sudo installer -pkg "$(ls "$dist"/*.pkg)" -target /
check pkg
