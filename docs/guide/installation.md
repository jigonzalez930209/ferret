# Installation

The only official downloads are on the
[releases page](https://github.com/jigonzalez930209/ferret/releases/latest). Any other site
that offers Ferret is not ours. `SHA256SUMS`, next to the packages, has the sum of each one:

```bash
sha256sum --check --ignore-missing SHA256SUMS
```

## Linux

For computers with an ARM processor, take the files that say `aarch64` or `arm64` in place of
`x86_64` or `amd64`.

| Your system | Download | Install |
|---|---|---|
| Ubuntu, Debian, Mint | `ferret-rs_<version>_amd64.deb` | `sudo apt install ./ferret-rs_*_amd64.deb` |
| Fedora, openSUSE | `ferret-rs-<version>-1.x86_64.rpm` | `sudo dnf install ./ferret-rs-*.x86_64.rpm` |
| Any, without installing | `ferret-rs-<version>-linux-x86_64.AppImage` | `chmod +x ferret-rs-*.AppImage`, and open it |
| Any with Flatpak | `ferret-rs-<version>-linux-x86_64.flatpak` | `flatpak install --user ferret-rs-*.flatpak` |
| Any, by hand | `ferret-rs-<version>-linux-x86_64.tar.gz` | See below |

The `.tar.gz` runs from where it is unpacked:

```bash
tar -xzf ferret-rs-*-linux-x86_64.tar.gz
cd ferret-rs-*-linux-x86_64
./bin/ferret-rs
```

To install it for your user, with a menu entry and an icon, copy the tree into
`~/.local`:

```bash
cp -r bin share ~/.local/
```

The binary needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and later).
It runs on Wayland and X11.

## Windows

For Windows 10 and 11, of 64 bits.

On Windows on ARM, take the files that say `aarch64`. There is no `.msi` for it.

| Download | For |
|---|---|
| `ferret-rs-<version>-windows-x86_64-setup.exe` | Most people: it installs Ferret with its menu entry |
| `ferret-rs-<version>-windows-x86_64.msi` | Computers managed by a company |
| `ferret-rs-<version>-windows-x86_64.zip` | Without installing: extract it anywhere and run `ferret-rs.exe` |

With the `.zip`, keep the `plugins` and `themes` folders next to the executable.

Ferret is not signed yet, so Windows SmartScreen may warn the first time. If you downloaded it
from the releases page, choose **More info › Run anyway**.

## macOS

There are no packages for macOS now. They come back in Ferret 0.50.0: see the
[roadmap](https://github.com/jigonzalez930209/ferret/blob/main/ROADMAP.md).

## From source

See [Building from source](/develop/building).

## Opening a folder

Pass a folder on the command line to start there:

```bash
ferret-rs ~/Projects
```
