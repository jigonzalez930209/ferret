#!/usr/bin/env bash
# Installs the .rpm, .AppImage and .flatpak and runs each: the program must start and
# say its version. The .deb and the tarball have a longer check in linux-installers.sh.
#   linux-packages.sh <folder with the packages> <version>
set -euo pipefail
dist="$(cd "${1:?folder}" && pwd)"
version="${2:?version}"
want="ferret-rs $version"

check() {
  local name="$1" got="$2"
  if [[ "$got" != *"$want"* ]]; then
    echo "::error::$name said \"$got\" instead of \"$want\""
    exit 1
  fi
  echo "ok: $name"
}

rpm="$(basename "$(ls "$dist"/*.rpm | head -n 1)")"
check rpm "$(docker run --rm -v "$dist:/dist:ro" fedora:latest \
  bash -c "dnf install -y -q /dist/$rpm >&2 && ferret-rs --version && test -f /usr/share/applications/*erret*.desktop")"

appimage="$(ls "$dist"/*.AppImage | head -n 1)"
chmod +x "$appimage"
check AppImage "$("$appimage" --appimage-extract-and-run --version)"

flatpak="$(ls "$dist"/*.flatpak | head -n 1)"
flatpak remote-add --user --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
flatpak install --user -y --noninteractive "$flatpak" >&2
check flatpak "$(flatpak run --user io.github.jigonzalez930209.ferret --version)"
