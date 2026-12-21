#!/usr/bin/env bash
# Post-install E2E verification for Linux packages (.deb and .tar.gz).
# Usage: scripts/platform/linux-installers.sh --deb <path> --tarball <path> --out <dir>
set -euo pipefail

DEB=""
TARBALL=""
OUT=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --deb) DEB="$2"; shift 2 ;;
    --tarball) TARBALL="$2"; shift 2 ;;
    --out) OUT="$2"; shift 2 ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [[ -z "$DEB" || -z "$TARBALL" || -z "$OUT" ]]; then
  echo "Usage: $0 --deb <path> --tarball <path> --out <dir>" >&2
  exit 2
fi

mkdir -p "$OUT"
SUMMARY="$OUT/summary.md"
RESULTS_TMP="$OUT/.results.tsv"
: > "$RESULTS_TMP"
FAILED=0

record() {
  local name="$1" status="$2" detail="${3:-}"
  printf '%s\t%s\t%s\n' "$name" "$status" "$detail" >> "$RESULTS_TMP"
  echo "[$status] $name ${detail}"
  if [[ "$status" == "FAIL" ]]; then
    FAILED=1
  fi
}

cleanup() {
  sudo dpkg -r ferret-rs >/dev/null 2>&1 || true
  if [[ -n "${EXTRACT_DIR:-}" && -d "$EXTRACT_DIR" ]]; then
    rm -rf "$EXTRACT_DIR"
  fi
}
trap cleanup EXIT

# --- Install .deb ------------------------------------------------------------
DEB_ABS="$(realpath "$DEB")"
if sudo apt-get install -y --no-install-recommends "$DEB_ABS" > "$OUT/deb-install.log" 2>&1; then
  record "deb: installs" "PASS" "$DEB"
else
  record "deb: installs" "FAIL" "see deb-install.log"
fi

if [[ -x /usr/bin/ferret-rs ]]; then
  record "deb: /usr/bin/ferret-rs executable" "PASS" ""
else
  record "deb: /usr/bin/ferret-rs executable" "FAIL" "missing or not executable"
fi

if [[ -f /usr/share/applications/ferret-rs.desktop ]]; then
  record "deb: desktop entry installed" "PASS" "/usr/share/applications/ferret-rs.desktop"
else
  record "deb: desktop entry installed" "FAIL" "missing desktop entry"
fi

if [[ -f /usr/share/metainfo/io.github.jigonzalez930209.ferret.appdata.xml ]]; then
  record "deb: appdata metainfo installed" "PASS" "/usr/share/metainfo/io.github.jigonzalez930209.ferret.appdata.xml"
else
  record "deb: appdata metainfo installed" "FAIL" "missing metainfo"
fi

if find /usr/share/icons/hicolor -type f \( -name 'ferret-rs.png' -o -name 'ferret-rs.svg' \) 2>/dev/null | grep -q .; then
  record "deb: icons installed" "PASS" "/usr/share/icons/hicolor"
else
  record "deb: icons installed" "FAIL" "no ferret-rs icon found under /usr/share/icons/hicolor"
fi

# --- Post-install runtime E2E fixture ----------------------------------------
FIXTURE="$OUT/e2e-fixture"
mkdir -p "$FIXTURE/copy-dest"
cat > "$FIXTURE/qa-sample.md" <<'MD'
# QA Markdown

See [Ferret](https://example.com) and https://docs.rs/.

This is ==highlighted text==.
MD
echo "hello linux post-install" > "$FIXTURE/qa-note.txt"

if command -v ffmpeg >/dev/null 2>&1; then
  if ffmpeg -y -loglevel error -f lavfi -i "color=c=blue:s=64x64:d=1" -c:v libx264 -pix_fmt yuv420p "$FIXTURE/qa-video.mp4" 2>/dev/null; then
    record "fixture: qa-video.mp4 generated" "PASS" ""
  else
    record "fixture: qa-video.mp4 generated" "WARN" "ffmpeg failed to generate sample video"
  fi
else
  record "fixture: ffmpeg available" "WARN" "ffmpeg not installed; skipping video fixture"
fi

# Launch installed binary under Xvfb with isolated config/data dirs.
if [[ -x /usr/bin/ferret-rs ]] && command -v xvfb-run >/dev/null 2>&1; then
  ISO_HOME="$OUT/iso-home"
  mkdir -p "$ISO_HOME/.config" "$ISO_HOME/.local/share"
  xvfb-run -a -s "-screen 0 1280x800x24" \
    env HOME="$ISO_HOME" XDG_CONFIG_HOME="$ISO_HOME/.config" XDG_DATA_HOME="$ISO_HOME/.local/share" \
    LIBGL_ALWAYS_SOFTWARE=1 RUST_LOG=warn \
    /usr/bin/ferret-rs "$FIXTURE" > "$OUT/linux-runtime.log" 2>&1 &
  APP_WRAP_PID=$!
  sleep 3
  if kill -0 "$APP_WRAP_PID" 2>/dev/null; then
    record "deb: installed app stays alive under Xvfb (3s)" "PASS" "pid=$APP_WRAP_PID"
    kill "$APP_WRAP_PID" 2>/dev/null || true
    wait "$APP_WRAP_PID" 2>/dev/null || true
  else
    record "deb: installed app stays alive under Xvfb (3s)" "FAIL" "exited early; see linux-runtime.log"
  fi
  if command -v import >/dev/null 2>&1; then
    xvfb-run -a -s "-screen 0 1280x800x24" bash -c "
      HOME='$ISO_HOME' XDG_CONFIG_HOME='$ISO_HOME/.config' XDG_DATA_HOME='$ISO_HOME/.local/share' \
      LIBGL_ALWAYS_SOFTWARE=1 /usr/bin/ferret-rs '$FIXTURE' >/dev/null 2>&1 &
      PID=\$!
      sleep 3
      import -window root '$OUT/linux-e2e-folder.png' >/dev/null 2>&1 || true
      kill \$PID 2>/dev/null || true
      wait \$PID 2>/dev/null || true
    " || true
  fi
else
  record "deb: Xvfb runtime launch" "WARN" "xvfb-run or /usr/bin/ferret-rs unavailable"
fi

# --- Uninstall .deb ----------------------------------------------------------
if sudo dpkg -r ferret-rs > "$OUT/deb-uninstall.log" 2>&1; then
  if [[ ! -e /usr/bin/ferret-rs ]]; then
    record "deb: uninstalls cleanly" "PASS" ""
  else
    record "deb: uninstalls cleanly" "FAIL" "/usr/bin/ferret-rs still exists"
  fi
else
  record "deb: uninstalls cleanly" "FAIL" "see deb-uninstall.log"
fi

# --- Verify .tar.gz portable archive -----------------------------------------
EXTRACT_DIR="$(mktemp -d)"
if tar -xzf "$TARBALL" -C "$EXTRACT_DIR"; then
  if find "$EXTRACT_DIR" -type f -name 'ferret-rs' -executable | grep -q 'bin/ferret-rs'; then
    record "tarball: contains executable bin/ferret-rs" "PASS" "$TARBALL"
  else
    record "tarball: contains executable bin/ferret-rs" "FAIL" "missing bin/ferret-rs"
  fi
else
  record "tarball: extracts" "FAIL" "$TARBALL"
fi

{
  echo "| Check | Result | Detail |"
  echo "|---|---|---|"
  while IFS=$'\t' read -r name status detail; do
    echo "| ${name} | ${status} | ${detail//|//} |"
  done < "$RESULTS_TMP"
} > "$SUMMARY"
rm -f "$RESULTS_TMP"

if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
  {
    echo "## Linux installers"
    echo ""
    cat "$SUMMARY"
    echo ""
  } >> "$GITHUB_STEP_SUMMARY"
fi

exit "$FAILED"
