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
  for formula in simde ffmpeg dylibbundler; do
    brew list --versions "$formula" >/dev/null || missing+=("brew install $formula")
  done
else
  missing+=('Homebrew: https://brew.sh, then: brew install simde ffmpeg dylibbundler')
fi
if [ ${#missing[@]} -gt 0 ]; then
  printf 'Install these first, then run this again:\n' >&2
  printf '  %s\n' "${missing[@]}" >&2
  exit 1
fi

step 'Getting OBS'
cargo install cargo-obs-build --version 3.0.0 --locked
cargo obs-build build --out-dir target/release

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
mkdir -p "$contents/Frameworks/ffmpeg" "$contents/PlugIns"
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

step 'Adding ffmpeg'
cp "$(brew --prefix ffmpeg)/bin/ffmpeg" "$contents/MacOS/ffmpeg"
chmod 755 "$contents/MacOS/ffmpeg"
dylibbundler --overwrite-dir --create-dir --bundle-deps --fix-file "$contents/MacOS/ffmpeg" \
  --dest-dir "$contents/Frameworks/ffmpeg" --install-path @executable_path/../Frameworks/ffmpeg/ \
  </dev/null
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
