#!/usr/bin/env python3
"""The files that winget, Scoop and the AUR ask for, for a version that is published.

    scripts/catalogs.py <version> <SHA256SUMS of the release> <folder>

It only writes them. Sending them is done by a person, with their own account.
"""
import json
import re
import sys
from pathlib import Path

REPO = "https://github.com/jigonzalez930209/ferret"
ABOUT = "Fast file manager with previews, tabs, split panes and plugins"
ID = "jigonzalez930209.Ferret"


def sums(path):
    found = {}
    for line in Path(path).read_text().splitlines():
        digest, name = line.split(maxsplit=1)
        name = name.lstrip("*")
        if not re.fullmatch(r"[0-9a-f]{64}", digest):
            sys.exit(f"not a sum: {line}")
        found[name] = digest
    return found


def main():
    version, listed, out = sys.argv[1:]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        sys.exit("only finished versions go to the catalogs")
    listed, out = sums(listed), Path(out)
    base = f"{REPO}/releases/download/v{version}"

    def asset(name):
        if name not in listed:
            sys.exit(f"the release does not have {name}")
        return f"{base}/{name}", listed[name]

    setup, setup_sum = asset(f"ferret-rs-{version}-windows-x86_64-setup.exe")
    msi, msi_sum = asset(f"ferret-rs-{version}-windows-x86_64.msi")
    portable, portable_sum = asset(f"ferret-rs-{version}-windows-x86_64.zip")
    tar, tar_sum = asset(f"ferret-rs-{version}-linux-x86_64.tar.gz")
    arm_setup, arm_setup_sum = asset(f"ferret-rs-{version}-windows-aarch64-setup.exe")
    arm_msi, arm_msi_sum = asset(f"ferret-rs-{version}-windows-aarch64.msi")
    arm_portable, arm_portable_sum = asset(f"ferret-rs-{version}-windows-aarch64.zip")
    arm_tar, arm_tar_sum = asset(f"ferret-rs-{version}-linux-aarch64.tar.gz")

    head = f"PackageIdentifier: {ID}\nPackageVersion: {version}\n"
    end = "ManifestVersion: 1.6.0\n"
    winget = out / "winget"
    winget.mkdir(parents=True, exist_ok=True)
    (winget / f"{ID}.yaml").write_text(f"{head}DefaultLocale: en-US\nManifestType: version\n{end}")
    (winget / f"{ID}.locale.en-US.yaml").write_text(
        f"{head}PackageLocale: en-US\nPublisher: jigonzalez930209\nPackageName: Ferret\n"
        f"PackageUrl: {REPO}\nLicense: MIT OR Apache-2.0\nShortDescription: {ABOUT}\n"
        f"ReleaseNotesUrl: {REPO}/releases/tag/v{version}\nManifestType: defaultLocale\n{end}"
    )
    (winget / f"{ID}.installer.yaml").write_text(
        f"{head}MinimumOSVersion: 10.0.17763.0\nInstallers:\n"
        f"- Architecture: x64\n  InstallerType: nullsoft\n  Scope: user\n"
        f"  InstallerUrl: {setup}\n  InstallerSha256: {setup_sum.upper()}\n"
        f"- Architecture: x64\n  InstallerType: wix\n  Scope: machine\n"
        f"  InstallerUrl: {msi}\n  InstallerSha256: {msi_sum.upper()}\n"
        f"- Architecture: arm64\n  InstallerType: nullsoft\n  Scope: user\n"
        f"  InstallerUrl: {arm_setup}\n  InstallerSha256: {arm_setup_sum.upper()}\n"
        f"- Architecture: arm64\n  InstallerType: wix\n  Scope: machine\n"
        f"  InstallerUrl: {arm_msi}\n  InstallerSha256: {arm_msi_sum.upper()}\n"
        f"ManifestType: installer\n{end}"
    )

    scoop = {
        "version": version,
        "description": ABOUT,
        "homepage": REPO,
        "license": "MIT|Apache-2.0",
        "architecture": {
            "64bit": {"url": portable, "hash": portable_sum},
            "arm64": {"url": arm_portable, "hash": arm_portable_sum},
        },
        "bin": "ferret-rs.exe",
        "shortcuts": [["ferret-rs.exe", "Ferret"]],
        "checkver": "github",
        "autoupdate": {
            "architecture": {
                "64bit": {
                    "url": f"{REPO}/releases/download/v$version/ferret-rs-$version-windows-x86_64.zip"
                },
                "arm64": {
                    "url": f"{REPO}/releases/download/v$version/ferret-rs-$version-windows-aarch64.zip"
                },
            },
            "hash": {"url": "$baseurl/SHA256SUMS"},
        },
    }
    (out / "scoop").mkdir(exist_ok=True)
    (out / "scoop/ferret-rs.json").write_text(json.dumps(scoop, indent=4) + "\n")

    aur = out / "aur"
    aur.mkdir(exist_ok=True)
    (aur / "PKGBUILD").write_text(
        f"""pkgname=ferret-rs-bin
pkgver={version}
pkgrel=1
pkgdesc="{ABOUT}"
arch=('x86_64' 'aarch64')
url="{REPO}"
license=('MIT' 'Apache-2.0')
depends=('libgcc' 'glibc' 'libxkbcommon' 'wayland' 'libx11' 'libglvnd' 'hicolor-icon-theme')
optdepends=('ffmpeg: thumbnails and information of videos'
            'udisks2: mount and eject drives'
            'python: the example plugins')
provides=('ferret-rs')
conflicts=('ferret-rs')
options=('!strip' '!debug')
source_x86_64=("{tar.replace(version, "$pkgver")}")
sha256sums_x86_64=('{tar_sum}')
source_aarch64=("{arm_tar.replace(version, "$pkgver")}")
sha256sums_aarch64=('{arm_tar_sum}')

package() {{
  cd "ferret-rs-$pkgver-linux-$CARCH"
  install -Dm755 bin/ferret-rs "$pkgdir/usr/bin/ferret-rs"
  cp -r --no-preserve=ownership share "$pkgdir/usr/"
  install -Dm644 -t "$pkgdir/usr/share/licenses/$pkgname" LICENSE-*
}}
"""
    )
    print(f"written to {out}")


main()
