#!/usr/bin/env bash
# Makes the key that signs the plugin catalog (plugins.json). Run once, by whoever owns
# the project:
#   scripts/plugin-key.sh <folder outside the repository> [path of ferret-official-plugin]
# It leaves the private key in that folder (keep a copy somewhere safe: without it no
# installed Ferret will accept another catalog) and the public one in packaging/ of this
# repository and, when given, of the plugin repository.
set -euo pipefail
out="${1:?folder for the private key}"
plugins="${2:-}"
root="$(cd "$(dirname "$0")/.." && pwd)"
key="$out/ferret-plugin-key.pem"
[[ -e "$key" ]] && { echo "$key already exists" >&2; exit 1; }
umask 077
mkdir -p "$out"
openssl genpkey -algorithm ed25519 -out "$key"
openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n' > "$root/packaging/plugin-key.pub"
echo "Public key written to packaging/plugin-key.pub: commit it."
if [[ -n "$plugins" ]]; then
  mkdir -p "$plugins/packaging"
  cp "$root/packaging/plugin-key.pub" "$plugins/packaging/plugin-key.pub"
  echo "Also copied to $plugins/packaging/plugin-key.pub: commit it there too."
fi
echo "Give the private one to the plugin release workflow with:"
echo "  gh secret set FERRET_PLUGIN_KEY -R jigonzalez930209/ferret-official-plugin < '$key'"
echo "Publish a signed catalog before a Ferret with this key is released."
