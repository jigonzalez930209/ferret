#!/usr/bin/env bash
# Builds a release and lays out a relocatable tree:
#   dist/ferret-<version>-linux-x86_64/{bin/ferret, share/ferret/plugins, share/applications}
# plus a .tar.gz of it. `PREFIX=~/.local scripts/package.sh install` installs it instead.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo build --release -p ferret-app
name="ferret-${version}-linux-$(uname -m)"
out="dist/${name}"
rm -rf "$out"
mkdir -p "$out/bin" "$out/share/ferret" "$out/share/applications"
cp target/release/ferret "$out/bin/"
cp -r plugins "$out/share/ferret/plugins"
cp -r themes "$out/share/ferret/themes"
cp packaging/linux/ferret.desktop "$out/share/applications/"
mkdir -p "$out/share/icons/hicolor/scalable/apps"
cp packaging/linux/ferret.svg "$out/share/icons/hicolor/scalable/apps/"
for sz in 32 64 128 256 512; do
  mkdir -p "$out/share/icons/hicolor/${sz}x${sz}/apps"
  cp "packaging/linux/icons/${sz}.png" "$out/share/icons/hicolor/${sz}x${sz}/apps/ferret.png"
done
cp LICENSE-MIT LICENSE-APACHE README.md "$out/"
if [[ "${1:-}" == "install" ]]; then
  prefix="${PREFIX:-$HOME/.local}"
  mkdir -p "$prefix"
  cp -r "$out/bin" "$out/share" "$prefix/"
  echo "installed into $prefix"
else
  tar -C dist -czf "dist/${name}.tar.gz" "$name"
  echo "dist/${name}.tar.gz"
fi
