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
- builds and uploads `ferret-rs-x.y.z-linux-x86_64.tar.gz`,
  `ferret-rs-x.y.z-windows-x86_64.zip`, `ferret-rs-x.y.z-macos-aarch64.zip` and
  `ferret-rs-x.y.z-macos-x86_64.zip`, each with a `.sha256`.

It can also be run by hand from the Actions tab to rebuild an existing tag.

## Workflows

| Workflow | When | What |
|---|---|---|
| `ci.yml` | Pushes and pull requests to `main` | rustfmt, clippy, tests and a release build on Linux and Windows (macOS is deferred until after 0.50.0); screenshots as artifacts |
| `release.yml` | Tags `v*` | Release and packages |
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
