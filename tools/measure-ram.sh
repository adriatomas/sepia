#!/bin/bash
# Launch the installed (or freshly built) app on a repository and report its memory:
# the physical footprint (macOS `footprint`) of the app process plus the WebKit
# processes it starts, after it settles. This is the method behind the README numbers.
#
# Usage: tools/measure-ram.sh /path/to/repo [seconds-to-settle] [runs]   (defaults: 12, 3)
# Uses an isolated config dir and no GitHub CLI token, so your settings are untouched
# and nothing is sent to GitHub/GitLab beyond an anonymous pull-request listing.
set -eu
REPO="${1:?repo path}"
SETTLE="${2:-12}"
RUNS="${3:-3}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$ROOT/target/release/bundle/macos/GitOcean.app/Contents/MacOS/gitocean"
[ -x "$BIN" ] || BIN=/Applications/GitOcean.app/Contents/MacOS/gitocean
[ -x "$BIN" ] || { echo "build the app first (see README)"; exit 1; }
TMP="${TMPDIR:-/tmp}/gitocean-measure"
mkdir -p "$TMP"

webkit_pids() { ps -axo pid=,comm= | awk '/com\.apple\.WebKit\./ {print $1}' | sort; }
footprint_mb() { footprint -p "$1" 2>/dev/null | awk '/phys_footprint:/ {v=$2; if ($3=="KB") v=v/1024; if ($3=="GB") v=v*1024; print v; exit}'; }

results=()
for run in $(seq 1 "$RUNS"); do
  BEFORE="$(webkit_pids)"
  GITOCEAN_CONFIG_DIR="$TMP/config" GITOCEAN_NO_GH=1 GITOCEAN_SECRETS_FILE="$TMP/secrets.json" "$BIN" "$REPO" >/dev/null 2>&1 &
  APP=$!
  sleep "$SETTLE"
  NEW="$(comm -13 <(echo "$BEFORE") <(webkit_pids))"   # WebKit helpers started by the app
  total=0
  for pid in $APP $NEW; do
    mb="$(footprint_mb "$pid")"
    [ -n "$mb" ] && total="$(echo "$total + $mb" | bc)"
  done
  kill "$APP" 2>/dev/null || true
  wait "$APP" 2>/dev/null || true
  sleep 2
  printf 'run %s: %.1f MB\n' "$run" "$total"
  results+=("$total")
done
printf '%s\n' "${results[@]}" | sort -n | awk '{a[NR]=$1} END {printf "median: %.1f MB (app + WebKit processes, physical footprint)\n", a[int((NR+1)/2)]}'
