# Build openclip

[Run it from source](#build-it-for-development) · [Tests](#tests) · [Layout](#layout) · [Windows installer](#build-the-windows-installer) ·
[Linux and Mac packages](#build-the-linux-packages-and-the-mac-disk-image) · [Releases](#release-a-new-version)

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
| `mods/geometry-dash` | the mod that tells openclip about Geometry Dash |

## The mod for Geometry Dash

GitHub builds it for every pull request and puts it inside the installers. Without it openclip works, but says so when
someone turns that game on. To build it yourself, set up the [Geode SDK](https://docs.geode-sdk.org), run `geode build` in
`mods/geometry-dash`, and copy the `.geode` file it makes to `target/geometry-dash/openclip.geode` before you build
openclip. When the game gets a new version, `gd` and `geode` in its `mod.json` have to follow.

## Show on Discord

The switch for it appears once `APPLICATION` in `src-tauri/src/presence.rs` holds the ID of an application made at
<https://discord.com/developers/applications>. To try one first, set `OPENCLIP_DISCORD_APPLICATION` to its ID and run
openclip.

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
scripts/build-mac.sh     # on a Mac, for its own kind; add arm64 or x86_64 for the other
```

Each says what to install first if something is missing, and prints where the result is.

## Release a new version

1. Write what's new in `docs/release-notes.md`. Change `version` in the top `Cargo.toml`, run `cargo check` so `Cargo.lock` follows, and commit them all.
2. Bring the change to `main`. GitHub builds and tests every installer and makes a draft release for the new
   version. A Mac app that couldn't be built is left out. The installers always get the same names there, which the
   download buttons in the README rely on.
3. Read the draft on GitHub and publish it. From then on, openclip tells people about it.
