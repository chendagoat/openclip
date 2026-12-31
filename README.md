# openclip

Open source game clipping for Windows, Linux and macOS. openclip sits in the tray and keeps the last
seconds of play in memory. Press a hotkey and they become a clip.

- **Clips:** F8 saves the last 30 seconds. The length is up to you, from 15 seconds to 5 minutes.
- **Sessions:** F9 starts and stops a full recording. You can still save clips while it runs.
- **Library:** watch, trim, rename, favorite and delete. Trims are instant and keep full quality.
- **Copy for Discord:** makes a copy under 19 MB, trimmed how you like, ready to paste.
- **Storage limit:** the oldest recordings make room for new ones. Favorites are never deleted.
- **Private:** no account, ads, uploads or telemetry. Twice a day openclip asks GitHub if there's a newer version,
  which you can turn off in Settings. It says nothing about you.

This is an early version. Automatic highlights are not here yet, and only Windows has an installer.

## Install it on Windows

Run `openclip_<version>_x64-setup.exe`. It installs for you alone, so Windows doesn't ask for an
administrator. The installer isn't signed yet, so Windows may say it doesn't recognize it. Choose **More
info**, then **Run anyway**.

To update, run the newer installer. It replaces the app and nothing else, because your things live elsewhere:

| | Where | Update | Uninstall |
|---|---|---|---|
| The app | `%LOCALAPPDATA%\openclip` | replaced | removed |
| Settings, clip titles, thumbnails | `%APPDATA%\io.github.chendagoat.openclip` | kept | kept, unless you tick the box |
| Clips, sessions and Discord copies | `Videos\openclip`, or the folder you chose | kept | kept |

What the installer does, all of it:

- Copies the app, with the recording parts of OBS, ffmpeg and Microsoft's C++ runtime next to it.
  `third-party.txt` there lists them.
- Adds a Start menu shortcut, an entry under Installed apps, and a desktop shortcut if you leave that ticked.
- Downloads WebView2 from Microsoft, only if Windows doesn't have it already. It says so when it does.

It doesn't start openclip with Windows, and openclip records nothing until you turn the recorder on.

## Install it on Linux

- **Ubuntu 24.04 and what's based on it:** `sudo apt install ./openclip_<version>_amd64.deb`. It adds a menu
  entry, and brings its own copy of OBS's recording parts, so you don't need OBS Studio.
- **Other distributions:** make `openclip_<version>_x86_64.AppImage` executable and run it. Everything is
  inside. It needs glibc 2.39 or later, which means a distribution from 2024 or later.

To update, install the newer package or replace the AppImage. Clips are in `openclip` in your videos folder,
settings in `~/.local/share/io.github.chendagoat.openclip`, and neither is touched.

## Install it on a Mac

Open `openclip_<version>_<arm64 or x86_64>.dmg` and drag openclip to Applications. It isn't signed with an
Apple developer account, so the first time macOS refuses to open it: go to **System Settings**, **Privacy &
Security**, and choose **Open Anyway**. macOS then asks whether openclip may record the screen.

To update, replace the app. Clips are in `Movies/openclip`, settings in
`~/Library/Application Support/io.github.chendagoat.openclip`, and neither is touched.

## What works where

| | Records | Hotkeys |
|---|---|---|
| Windows 10 and 11 | the fullscreen game, or the whole screen | yes |
| Linux, X11 | the whole screen | yes |
| Linux, Wayland | the screen or window you pick | through your desktop's settings, see below |
| macOS 13 and later | the whole screen | yes |

**Wayland:** programs can't listen for keys there. In your desktop's keyboard settings, add a shortcut
that runs `openclip --save-clip`, and one that runs `openclip --toggle-session`.

## Build the Windows installer

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-installer.ps1
```

You need [Rust](https://rustup.rs), [Node](https://nodejs.org) 22 or later, and the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with "Desktop
development with C++". The script says so if one is missing. It downloads OBS and ffmpeg itself, and prints
where the installer is. For a new version, change `version` in the top `Cargo.toml` first.

## Build the Linux packages and the Mac disk image

```sh
scripts/build-linux.sh   # on Ubuntu 24.04
scripts/build-mac.sh     # on a Mac
```

Each says what to install first if something is missing, and prints where the result is.

## Release a new version

1. Change `version` in the top `Cargo.toml`, run `cargo check` so `Cargo.lock` follows, and commit both.
2. Push a tag with the same number, such as `v0.2.0`. GitHub builds and tests every installer and makes a
   draft release.
3. Read the draft on GitHub and publish it. From then on, openclip tells people about it.

## Build it for development

You need [Rust](https://rustup.rs), Node 22 or later, [ffmpeg](https://ffmpeg.org), and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

openclip records with OBS 32.1.0:

- **Windows and macOS:** run `cargo install cargo-obs-build`, then
  `cargo obs-build build --out-dir target/release`. On macOS, run `brew install simde` first.
- **Linux:** install OBS Studio 32.1 or later with its development files. If linking can't find `libobs`,
  set `LIBOBS_PATH` to the folder that holds `libobs.so`.

```sh
npm --prefix ui install
npm --prefix ui run build
cargo build --release -p openclip --features tauri/custom-protocol
```

The app is then `target/release/openclip`.

## Tests

```sh
cargo test --workspace
npm --prefix ui test
cargo test -p openclip-engine -- --ignored   # records your screen for about 15 seconds
```

## Layout

| Folder | What it holds |
|---|---|
| `crates/core` | settings, library, trimming, and the rules that join them |
| `crates/engine` | recording, through OBS |
| `src-tauri` | the app: tray, hotkeys, window |
| `ui` | what's in the window |

## License

[GPL-3.0-or-later](LICENSE). openclip is built on [OBS](https://obsproject.com) and
[libobs-rs](https://github.com/libobs-rs/libobs-rs), and is not affiliated with either.
