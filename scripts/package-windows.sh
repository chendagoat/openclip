#!/usr/bin/env bash
# Collects openclip and the parts of OBS it uses into one folder that runs from anywhere.
# Usage: package-windows.sh <build folder> <output folder>
set -euo pipefail
from=$1 to=$2

# The rest of OBS's plugins are left out: they add hundreds of megabytes, and one of them
# contacts obsproject.com.
plugins=(win-capture win-wasapi obs-ffmpeg obs-x264 obs-nvenc obs-qsv11)

mkdir -p "$to/obs-plugins/64bit" "$to/data/obs-plugins" "$to/tools"
cp "$from/openclip.exe" LICENSE README.md "$to"
find "$from" -maxdepth 1 \( -name '*.dll' -o -name 'obs-*.exe' \) -exec cp {} "$to" \;
# Away from openclip.exe, so nobody opens it by mistake and gets a command window.
cp "$from/ffmpeg.exe" "$to/tools"
cp -r "$from/data/libobs" "$to/data"
for plugin in "${plugins[@]}"; do
  cp "$from/obs-plugins/64bit/$plugin.dll" "$to/obs-plugins/64bit"
  if [ -d "$from/data/obs-plugins/$plugin" ]; then
    cp -r "$from/data/obs-plugins/$plugin" "$to/data/obs-plugins"
  fi
done
