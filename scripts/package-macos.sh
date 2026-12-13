#!/usr/bin/env bash
# Builds a release and wraps it in Ferret.app, zipped as
# dist/ferret-<version>-macos-<arch>.zip. The app is not signed: on first launch use
# right click › Open (or `xattr -dr com.apple.quarantine Ferret.app`).
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(uname -m)
[[ "$arch" == arm64 ]] && arch=aarch64
cargo build --release -p ferret-app
name="ferret-${version}-macos-${arch}"
app="dist/${name}/Ferret.app"
rm -rf "dist/${name}"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/ferret "$app/Contents/MacOS/"
cp packaging/macos/ferret.icns "$app/Contents/Resources/"
cp -r plugins themes "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Ferret</string>
  <key>CFBundleDisplayName</key><string>Ferret</string>
  <key>CFBundleIdentifier</key><string>io.github.jigonzalez930209.ferret</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleExecutable</key><string>ferret</string>
  <key>CFBundleIconFile</key><string>ferret.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
cp LICENSE-MIT LICENSE-APACHE README.md "dist/${name}/"
(cd dist && ditto -c -k --keepParent "${name}" "${name}.zip")
echo "dist/${name}.zip"
