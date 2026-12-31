#!/usr/bin/env bash
# Builds the Mac app and its disk image from nothing but this repository:
#
#   scripts/build-mac.sh
#
# The result runs on the kind of Mac it was built on, Apple silicon or Intel. It is signed for this
# computer only, not with an Apple developer account.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
work=$PWD/target/mac
step() { printf '\n== %s\n' "$1"; }

step 'Checking what is installed'
missing=()
command -v cargo >/dev/null || missing+=('Rust: https://rustup.rs')
command -v npm >/dev/null || missing+=('Node 22 or later: https://nodejs.org')
command -v install_name_tool >/dev/null || missing+=('xcode-select --install')
if command -v brew >/dev/null; then
  for formula in simde nasm pkgconf; do
    brew list --versions "$formula" >/dev/null || missing+=("brew install $formula")
  done
else
  missing+=('Homebrew: https://brew.sh, then: brew install simde nasm pkgconf')
fi
if [ ${#missing[@]} -gt 0 ]; then
  printf 'Install these first, then run this again:\n' >&2
  printf '  %s\n' "${missing[@]}" >&2
  exit 1
fi

step 'Getting OBS'
cargo install cargo-obs-build --version 3.0.0 --locked
cargo obs-build build --out-dir target/release

step 'Building ffmpeg'
# Built here because the ready-made ones for Mac may not be passed on, or need Homebrew. It has what
# openclip uses and nothing that reaches the internet. Kept, so later runs skip it.
x264_commit=31e19f92f00c7003fa115047ce50978bc98c3a0d
ffmpeg_version=7.1.1
export MACOSX_DEPLOYMENT_TARGET=13.0
built=$PWD/target/downloads/ffmpeg-$ffmpeg_version-$(uname -m)
if [ ! -x "$built/ffmpeg" ]; then
  rm -rf "$built"
  mkdir -p "$built/x264" "$built/source"
  curl -fsSL "https://github.com/mirror/x264/archive/$x264_commit.tar.gz" | tar xz --strip-components 1 -C "$built/x264"
  curl -fsSL "https://github.com/FFmpeg/FFmpeg/archive/refs/tags/n$ffmpeg_version.tar.gz" | tar xz --strip-components 1 -C "$built/source"
  jobs=$(sysctl -n hw.ncpu)
  (
    cd "$built/x264"
    ./configure --prefix="$built/x264/out" --enable-static --disable-cli --disable-opencl
    make -j"$jobs" install-lib-static
    cd "$built/source"
    PKG_CONFIG_PATH=$built/x264/out/lib/pkgconfig ./configure --pkg-config-flags=--static \
      --enable-gpl --enable-libx264 --disable-autodetect --disable-network --disable-doc \
      --disable-ffplay --disable-ffprobe
    make -j"$jobs" ffmpeg
  ) >"$built/log" 2>&1 || { tail -40 "$built/log" >&2; exit 1; }
  mv "$built/source/ffmpeg" "$built/ffmpeg"
  rm -rf "$built/x264" "$built/source"
fi

step 'Building openclip'
npm --prefix ui ci
rm -rf target/release/bundle/macos "$work"
node ui/node_modules/@tauri-apps/cli/tauri.js build --config src-tauri/mac/tauri.conf.json \
  --bundles app -- --locked

step 'Adding the recording parts of OBS'
app=$work/openclip.app
mkdir -p "$work"
ditto target/release/bundle/macos/openclip.app "$app"
contents=$app/Contents
mkdir -p "$contents/Frameworks" "$contents/PlugIns"
ditto target/release/obs-ffmpeg-mux "$contents/MacOS/obs-ffmpeg-mux"
ditto target/release/libobs.framework "$contents/Frameworks/libobs.framework"
for library in target/release/*.dylib; do
  case $(basename "$library") in
    # Only OBS's own window uses these.
    libcef* | libobs-frontend* | libobs-scripting* | libluajit*) ;;
    *) ditto "$library" "$contents/Frameworks/$(basename "$library")" ;;
  esac
done
# The rest of the plugins are left out: they add hundreds of megabytes, and one of them contacts
# obsproject.com.
for plugin in mac-capture coreaudio-encoder mac-videotoolbox obs-ffmpeg obs-x264; do
  ditto "target/release/obs-plugins/$plugin.plugin" "$contents/PlugIns/$plugin.plugin"
done

install -m 755 "$built/ffmpeg" "$contents/MacOS/ffmpeg"
cp LICENSE src-tauri/mac/third-party.txt "$contents/Resources"

step 'Signing'
# From the inside out: every program and library first, the app last.
sign() { codesign --force --sign - "$@"; }
find "$contents/Frameworks" -type f -name '*.dylib' -print0 | while IFS= read -r -d '' file; do
  sign "$file"
done
sign "$contents/Frameworks/libobs.framework"
for plugin in "$contents"/PlugIns/*.plugin; do sign "$plugin"; done
sign "$contents/MacOS/obs-ffmpeg-mux" "$contents/MacOS/ffmpeg"
sign "$app"
codesign --verify --deep --strict "$app"

step 'Making the disk image'
mkdir -p "$work/image" target/release/bundle/dmg
ditto "$app" "$work/image/openclip.app"
ln -s /Applications "$work/image/Applications"
dmg=target/release/bundle/dmg/openclip_${version}_$(uname -m).dmg
rm -f target/release/bundle/dmg/*
hdiutil create -volname openclip -srcfolder "$work/image" -format UDZO -ov "$dmg"

step 'Done'
ls -lh "$PWD/$dmg"
