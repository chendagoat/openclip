#!/usr/bin/env bash
# Starts the packaged app, checks that its window opens, and saves a clip of the screen.
# Usage: try-windows.sh <folder made by package-windows.sh>
set -euo pipefail
app=$(cd "$1" && pwd)/openclip.exe
ffmpeg=$(dirname "$app")/tools/ffmpeg.exe
clips=$(mktemp -d)

data=$APPDATA/io.github.chendagoat.openclip
mkdir -p "$data"
printf '{"capture":"screen","recordings_dir":"%s"}' "$(cygpath -m "$clips")" > "$data/settings.json"

# Only what Windows itself puts on the path, so a file missing from the folder is noticed.
export PATH="/usr/bin:$(cygpath "$SYSTEMROOT")/System32:$(cygpath "$SYSTEMROOT")/System32/WindowsPowerShell/v1.0:$(cygpath "$SYSTEMROOT")"
RUST_LOG=info "$app" > "$clips/log.txt" 2>&1 &
trap 'taskkill //F //IM openclip.exe > /dev/null; cat "$clips/log.txt"' EXIT
sleep 20
title=$(powershell.exe -NoProfile -Command '(Get-Process openclip).MainWindowTitle' | tr -d '\r')
[ "$title" = openclip ] || { echo "no window opened (found \"$title\")"; exit 1; }
"$app" --save-clip
sleep 5

clip=$(find "$clips" -name '*.mp4' | head -1)
[ -n "$clip" ] || { echo "no clip was saved"; exit 1; }
brightest=$("$ffmpeg" -loglevel error -ss 1 -i "$(cygpath -m "$clip")" -an -frames:v 1 -vf signalstats,metadata=print:file=- -f null - |
  sed -n 's/.*YMAX=//p' | tail -1)
echo "saved $(basename "$clip"), brightest pixel $brightest"
[ "$brightest" -gt 100 ]
