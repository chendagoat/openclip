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
# GitHub shows this next to the failed step, also to people who can't open the log.
announce() {
  { echo "FAILED: $1"; grep openclip "$log" | tail -n 25; echo '-- the end of the log:'; tail -n 15 "$log"; } | LC_ALL=C sed 's/%/%25/g' | LC_ALL=C awk '{ printf "%s%%0A", $0 }' | LC_ALL=C sed 's/^/::error::/'
  echo
}
fail() { echo "FAILED: $1"; echo '-- log:'; cat "$log"; announce "$1" || true; crash; kill -- "-$pid" 2>/dev/null || true; exit 1; }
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
settings() { echo "{\"recordings_dir\":\"$clips\",\"capture\":\"screen\",\"toured\":true,\"started\":$1${2:-}}" >"$data/settings.json"; }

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

# Games that only look installed, and report the way the real ones do. Nobody has turned the recorder
# on, so it has to go on by itself. CS2 doesn't run on a Mac.
if [ "$(uname)" = Darwin ]; then
  steam="$HOME/Library/Application Support/Steam"
  geode="$steam/steamapps/common/Geometry Dash/Geometry Dash.app/Contents/geode"
  expected=1
else
  steam="$HOME/.local/share/Steam"
  geode="$steam/steamapps/common/Geometry Dash/geode"
  expected=2
fi
cfg="$steam/steamapps/common/CS/game/csgo/cfg"
mkdir -p "$cfg" "$geode"
echo '"AppState" { "installdir" "CS" "LastPlayed" "1767200000" }' >"$steam/steamapps/appmanifest_730.acf"
echo '"AppState" { "installdir" "Geometry Dash" "LastPlayed" "1767200000" }' >"$steam/steamapps/appmanifest_322170.acf"
rm -rf "$clips" "$data"
mkdir -p "$data"
settings false ',"buffer_seconds":15,"cs2_told":true,"cs2_shown":true,"geometry_dash_highlights":true'
start
address="$geode/config/chendagoat.openclip/address.txt"
for _ in $(seq 30); do
  if [ -f "$geode/mods/chendagoat.openclip.geode" ]; then break; fi
  sleep 1
done
[ -s "$geode/mods/chendagoat.openclip.geode" ] || fail "openclip's part of Geometry Dash is in its place"
read -r port token <"$address"
say() { curl -fsS -m 5 -o /dev/null -d "$2" "http://127.0.0.1:$port$1" || fail "openclip takes reports at $1"; }
dash() { say /geometry-dash "{\"token\":\"$token\",\"event\":\"$1\",\"level\":\"Stereo Madness\"}"; }
cs2() { say / "{\"auth\":{\"token\":\"$token\"},\"provider\":{\"steamid\":\"1\"},\"map\":{\"name\":\"de_mirage\",\"phase\":\"live\",\"mode\":\"casual\"},\"player\":{\"steamid\":\"1\",\"match_stats\":{\"kills\":$1}}}"; }
dash open
if [ "$expected" = 2 ]; then
  grep -q "$token" "$cfg/gamestate_integration_openclip.cfg" || fail 'CS2 was asked to report kills'
  cs2 0
fi
for _ in $(seq 60); do
  if grep -q 'recording with' "$log"; then break; fi
  sleep 1
done
sleep 12
dash complete
if [ "$expected" = 2 ]; then
  cs2 1
fi
highlights() { find "$clips" -name '*highlight [0-9].mp4' 2>/dev/null | wc -l | tr -d ' '; }
# openclip waits 4 seconds for the moment to end, gives OBS 31 to save, and then cuts. A build server
# without a graphics card can need most of that.
began=$SECONDS
for _ in $(seq 75); do
  if [ "$(highlights)" = "$expected" ]; then break; fi
  sleep 1
done
sleep 3
[ "$(highlights)" = "$expected" ] || fail "every moment became a highlight ($(highlights) of $expected)"
grep -q 'Completed Stereo Madness' "$data/library.json" || fail 'the highlight of a level has its name'
[ "$expected" = 1 ] || grep -q '1 kill on Mirage' "$data/library.json" || fail 'the highlight of a kill has its name'
ok 'the recorder turned on with the game, and saved its highlights'
echo "::notice::The highlight took $((SECONDS - began)) s: $(grep -o 'OBS took .*' "$log" | tr '\n' ' ')"
stop
"$openclip" --forget-games
if [ -e "$address" ] || [ -e "$geode/mods/chendagoat.openclip.geode" ] || [ -e "$cfg/gamestate_integration_openclip.cfg" ]; then
  fail 'openclip can remove what it added to the games'
fi
ok 'openclip can remove what it added to the games'
rm -rf "$steam"
