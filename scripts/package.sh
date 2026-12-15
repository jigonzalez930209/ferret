#!/usr/bin/env bash
# Builds a release and lays out a relocatable tree plus Linux packages:
#   dist/ferret-rs-<version>-linux-<arch>.tar.gz
#   dist/ferret-rs_<version>_<deb_arch>.deb       (when dpkg-deb is available)
#   dist/ferret-rs-<version>-1.<rpm_arch>.rpm     (when rpmbuild is available)
#   dist/ferret-rs-<version>-linux-<arch>.AppImage (when appimagetool is available)
# `PREFIX=~/.local scripts/package.sh install` installs the relocatable tree instead.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(uname -m)
cargo build --release --locked -p ferret-app
name="ferret-rs-${version}-linux-${arch}"
out="dist/${name}"
rm -rf "$out"
mkdir -p "$out/bin" "$out/share/ferret-rs" "$out/share/applications" "$out/share/metainfo"
cp target/release/ferret-rs "$out/bin/"
cp -r plugins "$out/share/ferret-rs/plugins"
cp -r themes "$out/share/ferret-rs/themes"
cp packaging/linux/ferret-rs.desktop "$out/share/applications/"
cp packaging/linux/ferret-rs.appdata.xml "$out/share/metainfo/io.github.jigonzalez930209.ferret.appdata.xml"
mkdir -p "$out/share/icons/hicolor/scalable/apps"
cp packaging/linux/ferret-rs.svg "$out/share/icons/hicolor/scalable/apps/"
for sz in 32 64 128 256 512; do
  mkdir -p "$out/share/icons/hicolor/${sz}x${sz}/apps"
  cp "packaging/linux/icons/${sz}.png" "$out/share/icons/hicolor/${sz}x${sz}/apps/ferret-rs.png"
done
cp LICENSE-MIT LICENSE-APACHE README.md "$out/"

if [[ "${1:-}" == "install" ]]; then
  prefix="${PREFIX:-$HOME/.local}"
  mkdir -p "$prefix"
  cp -r "$out/bin" "$out/share" "$prefix/"
  echo "installed into $prefix"
  exit 0
fi

tar -C dist -czf "dist/${name}.tar.gz" "$name"
echo "dist/${name}.tar.gz"

# .deb
if command -v dpkg-deb >/dev/null 2>&1; then
  deb_arch="amd64"
  [[ "$arch" == "aarch64" || "$arch" == "arm64" ]] && deb_arch="arm64"
  deb_ver="${version//-/\~}"
  deb_root="dist/deb-root"
  rm -rf "$deb_root"
  mkdir -p "$deb_root/usr" "$deb_root/DEBIAN"
  cp -a "$out/bin" "$out/share" "$deb_root/usr/"
  mkdir -p "$deb_root/usr/share/doc/ferret-rs"
  cp LICENSE-MIT LICENSE-APACHE README.md "$deb_root/usr/share/doc/ferret-rs/"
  installed_kb=$(du -sk "$deb_root" | awk '{print $1}')
  cat > "$deb_root/DEBIAN/control" <<CTRL
Package: ferret-rs
Version: ${deb_ver}
Section: utils
Priority: optional
Architecture: ${deb_arch}
Maintainer: Ferret contributors <ferret@localhost>
Installed-Size: ${installed_kb}
Depends: libc6, libxkbcommon0, libwayland-client0, libgl1
Description: Fast native file explorer with built-in copier and disk usage map
 Ferret is a native desktop file explorer with background previews, a
 TeraCopy-style copier, plugins, and a multi-mode disk usage visualizer.
CTRL
  cat > "$deb_root/DEBIAN/postinst" <<'SH'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null && update-desktop-database /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
exit 0
SH
  cp "$deb_root/DEBIAN/postinst" "$deb_root/DEBIAN/postrm"
  chmod 0755 "$deb_root/DEBIAN/postinst" "$deb_root/DEBIAN/postrm"
  deb_out="dist/ferret-rs_${version//-/.}_${deb_arch}.deb"
  dpkg-deb --build --root-owner-group "$deb_root" "$deb_out"
  echo "$deb_out"
fi

# .rpm
if command -v rpmbuild >/dev/null 2>&1; then
  rpm_arch="$arch"
  [[ "$arch" == "arm64" ]] && rpm_arch="aarch64"
  rpm_ver="${version//-/\~}"
  rpm_top="$(pwd)/dist/rpm-top"
  rm -rf "$rpm_top"
  mkdir -p "$rpm_top"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS,rpmdb}
  stage_abs="$(pwd)/$out"
  cat > "$rpm_top/SPECS/ferret-rs.spec" <<SPEC
Name: ferret-rs
Version: ${rpm_ver}
Release: 1
Summary: Fast native file explorer with built-in copier and disk usage map
License: MIT OR Apache-2.0
BuildArch: ${rpm_arch}

%description
Ferret is a native desktop file explorer with background previews, a
TeraCopy-style copier, plugins, and a multi-mode disk usage visualizer.

%install
mkdir -p %{buildroot}/usr
cp -a ${stage_abs}/bin %{buildroot}/usr/
cp -a ${stage_abs}/share %{buildroot}/usr/

%post
command -v update-desktop-database >/dev/null && update-desktop-database /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true

%postun
command -v update-desktop-database >/dev/null && update-desktop-database /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true

%files
/usr/bin/ferret-rs
/usr/share/ferret-rs
/usr/share/applications/ferret-rs.desktop
/usr/share/metainfo/io.github.jigonzalez930209.ferret.appdata.xml
/usr/share/icons/hicolor
SPEC
  rpmbuild -bb --define "_topdir $rpm_top" --define "_dbpath $rpm_top/rpmdb" "$rpm_top/SPECS/ferret-rs.spec"
  rpm_built=$(find "$rpm_top/RPMS/$rpm_arch" -name '*.rpm' | head -1)
  rpm_out="dist/ferret-rs-${version//-/.}-1.${rpm_arch}.rpm"
  cp "$rpm_built" "$rpm_out"
  echo "$rpm_out"
fi

# .AppImage
if command -v appimagetool >/dev/null 2>&1; then
  appdir="dist/Ferret-${version}-${arch}.AppDir"
  rm -rf "$appdir"
  mkdir -p "$appdir/usr"
  cp -a "$out/bin" "$out/share" "$appdir/usr/"
  rm -f "$appdir/usr/share/metainfo/io.github.jigonzalez930209.ferret.appdata.xml"
  cp packaging/linux/ferret-rs.appdata.xml "$appdir/usr/share/metainfo/ferret-rs.appdata.xml"
  cat > "$appdir/AppRun" <<'APPRUN'
#!/bin/sh
HERE=$(dirname "$(readlink -f "$0")")
exec "$HERE/usr/bin/ferret-rs" "$@"
APPRUN
  chmod 0755 "$appdir/AppRun"
  cp packaging/linux/ferret-rs.desktop "$appdir/ferret-rs.desktop"
  cp packaging/linux/icons/256.png "$appdir/ferret-rs.png"
  appimage_out="dist/ferret-rs-${version}-linux-${arch}.AppImage"
  APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$arch" appimagetool "$appdir" "$appimage_out"
  echo "$appimage_out"
fi
