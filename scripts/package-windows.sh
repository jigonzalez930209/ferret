#!/usr/bin/env bash
# Builds a release and zips it: dist/ferret-rs-<version>-windows-<arch>.zip holding
# ferret-rs.exe, the bundled plugins and themes, README and licenses. Runs in Git Bash.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo build --release -p ferret-app
arch=x86_64
[[ "$(rustc -vV)" == *"host: aarch64"* ]] && arch=aarch64
name="ferret-rs-${version}-windows-${arch}"
out="dist/${name}"
rm -rf "$out"
mkdir -p "$out"
cp target/release/ferret-rs.exe "$out/"
cp -r plugins themes "$out/"
cp LICENSE-MIT LICENSE-APACHE README.md "$out/"
(cd dist && 7z a -tzip "${name}.zip" "${name}" >/dev/null)
echo "dist/${name}.zip"
