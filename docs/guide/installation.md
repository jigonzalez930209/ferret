# Installation

Packages for every release are on the
[releases page](https://github.com/jigonzalez930209/ferret/releases). Each package has
a `.sha256` file next to it so you can check the download.

## Linux

Download `ferret-rs-<version>-linux-x86_64.tar.gz` and unpack it:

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

Download `ferret-rs-<version>-windows-x86_64.zip`, extract it anywhere and run
`ferret-rs.exe`. Keep the `plugins` and `themes` folders next to the executable.

Windows SmartScreen may warn about an unsigned program the first time: choose
**More info › Run anyway**.

## macOS

Download `ferret-rs-<version>-macos-aarch64.zip` for Apple silicon or `…-macos-x86_64.zip`
for Intel Macs. Unzip it and move `Ferret.app` to **Applications**.

The app is not signed yet. The first time, right-click it and choose **Open**, or run:

```bash
xattr -dr com.apple.quarantine /Applications/Ferret.app
```

## From source

See [Building from source](/develop/building).

## Opening a folder

Pass a folder on the command line to start there:

```bash
ferret-rs ~/Projects
```
