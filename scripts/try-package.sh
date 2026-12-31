#!/usr/bin/env bash
# Runs a packaged openclip the way a person would and saves a clip with it (Linux and Mac):
#
#   scripts/try-package.sh <the installed openclip program>
#
# It writes to the real settings folder, so it only runs on a build server.
set -euo pipefail
[ -n "${CI:-}" ] || { echo 'This changes the openclip on this computer, so it only runs on a build server.' >&2; exit 1; }
openclip=$1
check=$(command -v ffmpeg) # to look at the clip; openclip has to find its own

if [ "$(uname)" = Darwin ]; then
  data="$HOME/Library/Application Support/io.github.chendagoat.openclip"
else
  data="${XDG_DATA_HOME:-$HOME/.local/share}/io.github.chendagoat.openclip"
fi
clips=$(mktemp -d)/clips
log=$(mktemp)

# What a Mac notes down about a program that crashed: why, and what it was doing.
crash() {
  [ "$(uname)" = Darwin ] || return 0
  sleep 8
  local report
  report=$(ls -t "$HOME"/Library/Logs/DiagnosticReports/openclip*.ips 2>/dev/null | head -1)
  [ -n "$report" ] || return 0
  echo '-- crash report:'
  tail -n +2 "$report" | /usr/bin/python3 -c '
import json, sys
report = json.load(sys.stdin)
print(report.get("exception"), report.get("asi"))
images = report["usedImages"]
for thread in report["threads"]:
    if thread.get("triggered"):
        print("thread", thread.get("name"), thread.get("queue"))
        for f in thread["frames"][:25]:
            print("  ", images[f["imageIndex"]].get("name"), f.get("symbol"))'
}

ok() { echo "ok: $1"; }
fail() { echo "FAILED: $1"; echo '-- log:'; cat "$log"; crash; kill -- "-$pid" 2>/dev/null || true; exit 1; }
# In a group of its own, because an AppImage is a program that starts another.
set -m
start() { "$openclip" >"$log" 2>&1 & pid=$!; }
stop() { kill -- "-$pid" || true; wait "$pid" 2>/dev/null || true; }
count() { find "$clips" -name '*.mp4' 2>/dev/null | wc -l | tr -d ' '; }

# Only what the system itself puts on the path, so a file missing from the package is noticed.
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
export RUST_LOG=info

rm -rf "$data"
mkdir -p "$data"
settings() { echo "{\"recordings_dir\":\"$clips\",\"capture\":\"screen\",\"toured\":true,\"started\":$1}" >"$data/settings.json"; }

settings false
start
sleep 12
kill -0 "$pid" || fail 'it stays open'
ok 'it opens'
"$openclip" --save-clip || true
sleep 3
[ "$(count)" = 0 ] || fail 'nothing is recorded before someone turns the recorder on'
kill -0 "$pid" 2>/dev/null || fail 'it stays open'
ok 'nothing is recorded before someone turns the recorder on'
stop

settings true
start
# Some build servers take half a minute to begin, and a clip saved right then is nearly empty.
for _ in $(seq 60); do
  if grep -q 'recording with' "$log"; then break; fi
  sleep 1
done
for _ in $(seq 10); do
  sleep 5
  if [ "$(count)" != 0 ] && [ -f "$data/library.json" ]; then break; fi
  "$openclip" --save-clip || true
done
[ "$(count)" != 0 ] || fail 'a clip is saved'
sleep 3
stop
clip=$(find "$clips" -name '*.mp4' | head -1)
problems=$("$check" -loglevel error -i "$clip" -f null - 2>&1) || true
[ -z "$problems" ] || fail "the clip plays to the end ($problems)"
ok 'a clip is saved and plays to the end'
grep -q '"duration_ms": [1-9]' "$data/library.json" || fail 'it found its own ffmpeg'
ok 'it found its own ffmpeg'
# The brightest pixel of every second, because recording a screen can take a moment to begin.
brightness() {
  "$check" -loglevel error -i "$1" -an -vf 'fps=1,signalstats,metadata=print:file=-' -f null - |
    sed -n 's/.*YMAX=\([0-9]*\).*/\1/p'
}
"$check" -hide_banner -i "$clip" 2>&1 | grep -E 'Duration|Stream' || true
# A clip can also have sound and no picture at all, which leaves these empty.
levels=$(brightness "$clip" 2>/dev/null) || true
seconds=$(echo "$levels" | tr '\n' ' ')
brightest=$(echo "$levels" | sort -n | tail -1)
if [ "${brightest:-0}" -le 100 ] && [ "$(uname)" = Darwin ]; then
  echo '-- what this Mac shows and allows:'
  screencapture -x "$clips/screen.png" && echo "its own screenshot: $(brightness "$clips/screen.png" || true)"
  sqlite3 '/Library/Application Support/com.apple.TCC/TCC.db' \
    "select client, auth_value from access where service = 'kTCCServiceScreenCapture'" || true
  system_profiler SPDisplaysDataType || true
fi
[ "${brightest:-0}" -gt 100 ] || fail "the clip shows a picture (brightest pixel each second: $seconds)"
ok "the clip shows a picture (brightest pixel each second: $seconds)"
