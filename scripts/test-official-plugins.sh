#!/usr/bin/env bash
# Runs Ferret against the real official plugins: builds them, installs them in a
# staging folder, writes one small file per format and previews each one, first through
# the plugin host and then in the app.
#
#   scripts/test-official-plugins.sh [path to ferret-official-plugin]
set -euo pipefail
cd "$(dirname "$0")/.."
repo=$(cd "${1:-../ferret-official-plugin}" && pwd)
# Not in /tmp: sandboxed plugins see an empty one.
work="$PWD/target/official-plugins"
stage="$work/stage"
fixtures="$work/fixtures"
rm -rf "$work"
mkdir -p "$stage" "$fixtures"

(cd "$repo" && cargo build --release --workspace)
for manifest in "$repo"/crates/*/plugin.toml; do
    crate=$(basename "$(dirname "$manifest")")
    id=$(sed -nE 's/^id = "(.*)"/\1/p' "$manifest" | head -1)
    mkdir "$stage/$id"
    # Its manifests, its help in each language and its program.
    cp "$(dirname "$manifest")"/plugin*.toml "$(dirname "$manifest")"/help*.md \
        "$repo/target/release/$crate" "$stage/$id/"
done

cp "$repo/crates/ferret-plugin-font/tests/tiny.woff2" "$fixtures/font.woff2"
cp "$repo/crates/ferret-plugin-parquet/tests/alltypes_plain.snappy.parquet" "$fixtures/t.parquet"
cp "$repo/crates/ferret-plugin-cert/tests/cert.pem" "$fixtures/cert.pem"
cp "$repo/crates/ferret-plugin-comic/tests/two-pages.cbr" "$fixtures/c.cbr"
python3 - "$fixtures" "$repo/crates/ferret-plugin-raw/tests/tiny.jpg" <<'PY'
import json, pathlib, sqlite3, struct, sys, zipfile
out = pathlib.Path(sys.argv[1])
jpg = pathlib.Path(sys.argv[2]).read_bytes()
def write(name, text): (out / name).write_text(text)
def archive(name, files):
    with zipfile.ZipFile(out / name, "w") as z:
        for path, body in files.items(): z.writestr(path, body)
write("t.csv", "name;qty\napple;3\nkiwi;12\n")
write("notes.md", "# Title\n\n- See [Ferret](https://example.com)\n  - nested\n")
write("page.html", "<h1>Welcome</h1><p>text</p>")
write("main.rs", "fn main() {}\n")
write("n.ipynb", json.dumps({"cells": [{"cell_type": "markdown", "source": ["# Hello"]}]}))
write("a.torrent", "d4:infod6:lengthi42e4:name8:file.txtee")
db = sqlite3.connect(out / "t.sqlite")
db.executescript("CREATE TABLE fruit(name); INSERT INTO fruit VALUES ('kiwi');")
db.close()
archive("app.jar", {"META-INF/MANIFEST.MF": "Implementation-Title: Demo\n"})
archive("book.epub", {
    "META-INF/container.xml": '<container><rootfile full-path="b.opf"/></container>',
    "b.opf": '<package xmlns:dc="d"><dc:title>Dune</dc:title></package>'})
(out / "shot.dng").write_bytes(b"II*\0RAWDATA" + jpg)
psd = b"8BPS" + struct.pack(">H6xHIIHH", 1, 3, 2, 2, 8, 3) + bytes(12) + bytes(2)
(out / "a.psd").write_bytes(psd + bytes(range(12)))
PY

export FERRET_OFFICIAL_STAGE="$stage" FERRET_OFFICIAL_FIXTURES="$fixtures"
cargo test -p ferret-plugins --test official_stage -- --ignored
cargo test -p ferret-app --test official_plugins_ui --test official_git -- --ignored
FERRET_PLUGIN_PATH="$stage" cargo test -p ferret-app --test help_tour -- --ignored
