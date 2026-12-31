#!/usr/bin/env bash
# Builds the Linux packages from nothing but this repository:
#
#   scripts/build-linux.sh
#
# Makes a .deb for Ubuntu 24.04 and an AppImage for other distributions. Build on Ubuntu 24.04.
# Downloads are kept in target/downloads, so later runs are quicker.
set -euo pipefail
cd "$(dirname "$0")/.."

obs_version=32.1.0
libs=lib/x86_64-linux-gnu
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
work=$PWD/target/linux
obs=$work/obs/usr/local

# What building needs, and the libraries that the recording parts of OBS use.
packages=(ffmpeg libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev
  libwayland-dev dpkg-dev patchelf file gstreamer1.0-plugins-base gstreamer1.0-plugins-good
  gstreamer1.0-libav libavdevice60 librist4 libsrt1.5-openssl libvpl2 libpipewire-0.3-0t64
  libjansson4 libx264-164 libpci3 libpulse0 libuuid1 libva2 libva-drm2 libwayland-egl1
  libxcb-composite0 libxcb-randr0 libxcb-shm0 libxcb-xfixes0 libxcb-xinerama0)
if [ "${1:-}" = --packages ]; then
  echo "${packages[@]}"
  exit
fi

step() { printf '\n== %s\n' "$1"; }

step 'Checking what is installed'
missing=()
command -v cargo >/dev/null || missing+=('Rust: https://rustup.rs')
command -v npm >/dev/null || missing+=('Node 22 or later: https://nodejs.org')
for package in "${packages[@]}"; do
  dpkg-query -W -f '${Status}' "$package" 2>/dev/null | grep -q 'ok installed' || apt+=("$package")
done
[ -z "${apt+x}" ] || missing+=("sudo apt install ${apt[*]}")
if [ ${#missing[@]} -gt 0 ]; then
  printf 'Install these first, then run this again:\n' >&2
  printf '  %s\n' "${missing[@]}" >&2
  exit 1
fi

step 'Getting OBS'
mkdir -p target/downloads
deb=target/downloads/obs-$obs_version.deb
if [ ! -f "$deb" ]; then
  curl -fsSL -o "$deb.part" "https://github.com/obsproject/obs-studio/releases/download/$obs_version/OBS-Studio-$obs_version-Ubuntu-24.04-x86_64.deb"
  mv "$deb.part" "$deb"
fi
rm -rf "$work"
mkdir -p "$work/obs"
dpkg-deb -x "$deb" "$work/obs"

step 'Building openclip'
npm --prefix ui ci
npm --prefix ui run build
LIBOBS_PATH=$obs/$libs cargo build --release -p openclip --locked --features tauri/custom-protocol

# Puts the recording parts of OBS around a bin folder, the way OBS looks for them. The rest are
# left out: they add hundreds of megabytes, and one of them contacts obsproject.com.
add_obs() {
  mkdir -p "$1/bin" "$1/$libs/obs-plugins" "$1/share/obs/obs-plugins"
  install -m 755 "$obs/bin/obs-ffmpeg-mux" "$obs/bin/obs-nvenc-test" "$1/bin"
  patchelf --force-rpath --set-rpath "\$ORIGIN/../$libs:\$ORIGIN/../lib" "$1/bin/obs-ffmpeg-mux"
  cp -r "$obs/share/obs/libobs" "$1/share/obs"
  local plugin
  for plugin in linux-capture linux-pipewire linux-pulseaudio obs-ffmpeg obs-x264 obs-nvenc obs-qsv11; do
    install -m 644 "$obs/$libs/obs-plugins/$plugin.so" "$1/$libs/obs-plugins"
    [ ! -d "$obs/share/obs/obs-plugins/$plugin" ] ||
      cp -r "$obs/share/obs/obs-plugins/$plugin" "$1/share/obs/obs-plugins"
  done
}

add_icons() {
  local size name
  for size in 32x32 128x128 128x128@2x; do
    name=${size/128x128@2x/256x256}
    install -Dm644 "src-tauri/icons/$size.png" "$1/share/icons/hicolor/$name/apps/openclip.png"
  done
}

step 'Making the .deb'
root=$work/deb
app=$root/usr/lib/openclip
add_obs "$app"
install -m 644 "$obs/$libs/libobs.so.30" "$obs/$libs/libobs-opengl.so.30" "$app/$libs"
ln -s libobs-opengl.so.30 "$app/$libs/libobs-opengl.so"
install -m 755 target/release/openclip "$app/bin"
mkdir -p "$root/usr/bin"
ln -s ../lib/openclip/bin/openclip "$root/usr/bin/openclip"
install -Dm644 src-tauri/linux/openclip.desktop "$root/usr/share/applications/openclip.desktop"
add_icons "$root/usr"
install -Dm644 LICENSE "$root/usr/share/doc/openclip/copyright"
install -m 644 src-tauri/linux/third-party.txt "$root/usr/share/doc/openclip"

# Asks dpkg which packages the programs and plugins need.
mkdir -p "$work/shlibs/debian"
printf 'Source: openclip\n\nPackage: openclip\nArchitecture: amd64\n' >"$work/shlibs/debian/control"
mapfile -t programs < <(find "$app" -type f \( -name '*.so*' -o -path '*/bin/*' \))
depends=$(cd "$work/shlibs" && dpkg-shlibdeps -O --ignore-missing-info "-l$app/$libs" \
  "${programs[@]}" 2>"$work/shlibs/log" | sed -n 's/^shlibs:Depends=//p') ||
  { cat "$work/shlibs/log" >&2; exit 1; }
[ -n "$depends" ] || { echo 'dpkg-shlibdeps found nothing' >&2; exit 1; }
mkdir -p "$root/DEBIAN"
cat >"$root/DEBIAN/control" <<CONTROL
Package: openclip
Version: $version
Architecture: amd64
Section: video
Priority: optional
Maintainer: openclip <https://github.com/chendagoat/openclip>
Homepage: https://github.com/chendagoat/openclip
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $depends, ffmpeg, libayatana-appindicator3-1, gstreamer1.0-plugins-good, gstreamer1.0-libav
Recommends: xdg-desktop-portal
Description: Game clipping
 Keeps the last moments of your game in memory and saves them when you press a
 key. Your clips stay on your computer.
CONTROL
mkdir -p target/release/bundle/linux
rm -f target/release/bundle/linux/*
dpkg-deb --root-owner-group -Zxz --build "$root" "target/release/bundle/linux/openclip_${version}_amd64.deb"

step 'Making the AppImage'
image=$work/appimage
add_obs "$image"
add_icons "$image"
# Also brings the libraries that openclip and OBS need, so it doesn't matter what the system has.
export APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=1
LIBOBS_PATH=$obs/$libs LD_LIBRARY_PATH=$obs/$libs node ui/node_modules/@tauri-apps/cli/tauri.js build \
  --config src-tauri/linux/tauri.conf.json --bundles appimage -- --locked
mv target/release/bundle/appimage/*.AppImage "target/release/bundle/linux/openclip_${version}_x86_64.AppImage"

step 'Done'
ls -lh "$PWD"/target/release/bundle/linux/*
