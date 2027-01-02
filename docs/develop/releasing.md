# Releasing

1. Move the `[Unreleased]` notes in `CHANGELOG.md` into a new `## [x.y.z] - date`
   section and bump `version` in the root `Cargo.toml`.
2. Merge to `main`.
3. Tag and push:

   ```bash
   git tag vx.y.z
   git push origin vx.y.z
   ```

The **Release** workflow then:

- creates the GitHub release with the changelog section as notes (a pre-release for
  versions like `1.0.0-rc.1`);
- builds, installs and uploads the packages of Linux and Windows, for x86-64 and ARM64, and of
  macOS, for Apple silicon only, with their sums in `SHA256SUMS`. Those of macOS are
  preliminary and not notarized until `v0.55.0`.

It can also be run by hand from the Actions tab: with a tag, to rebuild it; without one, as a
rehearsal of the branch chosen, that builds, installs and checks every package and publishes
nothing. It no longer runs on pull requests, so **run the rehearsal before tagging**.

## Workflows

| Workflow | When | What |
|---|---|---|
| `ci.yml` | Pushes and pull requests to `main` | rustfmt, clippy, tests and a release build on Linux and Windows, and on macOS with Apple silicon (preliminary); the desktop, screen readers and packages that need a real system; screenshots as artifacts |
| `release.yml` | Tags `v*`, or by hand | Release and packages, or their rehearsal |
| `docs.yml` | Changes in `docs/` on `main` | Builds this site and publishes it to GitHub Pages |

crisol comes from crates.io, so the workflows need no extra checkout.

## Signing updates

`scripts/update-key.sh <folder>` makes the pair of keys once. Commit the public one
(`packaging/update-key.pub`) and keep the private one as the secret `FERRET_UPDATE_KEY`:
the workflow then signs what it publishes, and Ferret refuses an update whose signature
does not match. Without a key, updates are checked by their SHA-256 and shown as unsigned.

## Signing the plugin catalog

`scripts/plugin-key.sh <folder> <path of ferret-official-plugin>` does the same for the
plugin catalog: the public key goes to `packaging/plugin-key.pub` of both repositories and
the private one is the secret `FERRET_PLUGIN_KEY` of the plugin repository, whose release
workflow publishes `plugins.json.sig`. Ferret then refuses a catalog whose signature does
not match, so **publish a signed plugin release before a Ferret release with the key**.
