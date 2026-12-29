# Security policy

Ferret reads, copies and deletes files and runs plugins you enable, so security
reports matter to us.

## Reporting a vulnerability

Please **do not open a public issue**. Use GitHub's
[private vulnerability reporting](https://github.com/jigonzalez930209/ferret/security/advisories/new)
with a description, the steps to reproduce and the version affected. We aim to reply
within a week.

## Scope

- Data loss or corruption caused by the copy engine or file operations.
- A path or file name that makes Ferret act outside the folder the user chose.
- Plugins: a plugin is a program you install and enable yourself, and it runs with
  your permissions. Ferret never enables plugins on its own.

Only the latest release is supported.

## Threat model

What Ferret protects, from whom, and what it leaves to the system.

| Someone could… | What stops it | What remains |
|---|---|---|
| Send you an archive that writes outside its folder or fills the disk | Paths are checked before writing; limits on size and ratio; the readers are fuzzed | A new bug in a format's library: `cargo deny` reports known ones on every change |
| Send you a file made to break the previewer | Limits on size, resolution and time; plugins render in another process | On Windows it is confined, but the network is not cut. Without bubblewrap on Linux, and on macOS, that process has your permissions |
| Publish a harmful plugin | Nothing runs until you enable it and accept its permissions; downloads are checked against the SHA-256 of the catalog, and its signature when there is a key | You decide who you trust. The `exec` permission is enforced on Linux and Windows; what an update adds is asked again |
| Put another file in place of an update | HTTPS, SHA-256, and a signature when the release has one; the new version must start before it stays, or the old one comes back | The programs themselves have no paid certificate, and Windows says so when they are installed |
| Run a server that lies | The system (GVFS and SSH, Windows or macOS) checks who it is; where Ferret opens SFTP and FTPS itself, it checks the key against SSH's `known_hosts` (a new one is asked, a changed one is refused) or the certificate, before sending the password; names that could leave the folder are not copied; passwords are given to the tools of the system on standard input, never as arguments; passwords go to the system's keyring only if you ask | What the server says about its own files is shown as it is |
| Use your computer with your session | Nothing: they can already do what you can | Lock the session |

Ferret sends no usage data. It goes to the network to look for updates and plugins (both
can be turned off), to the servers you connect to and, if asked, to find those nearby.

## Built-in safeguards

- **File operations**: rejects path traversal, control characters, Windows reserved
  device names, and root deletion.
- **Copy engine**: creates exclusive temporary `.ferret-part` files (`O_CREAT | O_EXCL`),
  strips `SUID`/`SGID` bits on Unix, canonicalizes copy-into-self checks, and clamps
  buffer sizes.
- **Previewer & hashing**: skips special files (FIFOs, sockets, devices) and enforces
  image resolution and memory limits against decompression bombs.
- **Plugins & persistence**: clears sensitive environment variables before spawning
  plugins, validates and caps JSON-RPC output, writes settings atomically to private
  temporary files, and validates cached `redb` folder names.
