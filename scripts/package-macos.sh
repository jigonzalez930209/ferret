#!/usr/bin/env bash
# Builds a release and wraps it in Ferret.app, producing .dmg, .pkg, and .zip in dist/.
# Usage: scripts/package-macos.sh [--target <aarch64-apple-darwin|x86_64-apple-darwin>]
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

target=""
if [[ "${1:-}" == "--target" && -n "${2:-}" ]]; then
  target="$2"
fi

if [[ -n "$target" ]]; then
  rustup target add "$target"
  cargo build --release --locked -p ferret-app --target "$target"
  bin="target/${target}/release/ferret-rs"
  arch="${target%%-*}"
else
  cargo build --release --locked -p ferret-app
  bin="target/release/ferret-rs"
  arch=$(uname -m)
  [[ "$arch" == arm64 ]] && arch=aarch64
fi

name="ferret-rs-${version}-macos-${arch}"
stage="dist/${name}"
app="${stage}/Ferret.app"
rm -rf "$stage"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/ferret-rs"
cp packaging/macos/ferret.icns "$app/Contents/Resources/ferret.icns"
cp -r plugins themes "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Ferret</string>
  <key>CFBundleDisplayName</key><string>Ferret</string>
  <key>CFBundleIdentifier</key><string>io.github.jigonzalez930209.ferret</string>
  <key>CFBundleVersion</key><string>${version%%-*}</string>
  <key>CFBundleShortVersionString</key><string>${version%%-*}</string>
  <key>CFBundleExecutable</key><string>ferret-rs</string>
  <key>CFBundleIconFile</key><string>ferret.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --deep --sign - "$app" || true
cp LICENSE-MIT LICENSE-APACHE README.md "$stage/"

# 1. .zip
(cd dist && ditto -c -k --sequesterRsrc --keepParent "${name}" "${name}.zip")
echo "dist/${name}.zip"

# 2. .dmg
dmg_stage="dist/${name}-dmg"
rm -rf "$dmg_stage"
mkdir -p "$dmg_stage"
cp -R "$app" "$dmg_stage/Ferret.app"
ln -s /Applications "$dmg_stage/Applications"
hdiutil create -volname "Ferret" -srcfolder "$dmg_stage" -ov -format UDZO "dist/${name}.dmg"
rm -rf "$dmg_stage"
echo "dist/${name}.dmg"

# 3. .pkg
# Without this, the installer puts it over another copy that it finds, wherever that is, and
# not in /Applications.
root=$(mktemp -d)
cp -R "$app" "$root/Ferret.app"
pkgbuild --analyze --root "$root" "$root.plist"
plutil -replace 0.BundleIsRelocatable -bool NO "$root.plist"
pkgbuild \
  --root "$root" \
  --component-plist "$root.plist" \
  --install-location "/Applications" \
  --identifier "io.github.jigonzalez930209.ferret" \
  --version "${version%%-*}" \
  "dist/${name}.pkg"
rm -rf "$root" "$root.plist"
echo "dist/${name}.pkg"
