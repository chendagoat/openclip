<div align="center">

<img src="src-tauri/icons/icon.svg" width="88" alt="">

# openclip

**Press a key and keep the last 30 seconds of your game.**

Free, open source game clipping for Windows, Linux and macOS.<br>
No account, no ads, no uploads.

<a href="https://github.com/chendagoat/openclip/releases/latest/download/openclip-windows-x64-setup.exe"><img src="docs/images/download-windows-x64.svg" height="58" alt="Download for Windows, x64"></a>

<a href="https://github.com/chendagoat/openclip/releases/latest/download/openclip-mac-apple-silicon.dmg"><img src="docs/images/download-mac-apple-silicon.svg" height="46" alt="Download for Mac, Apple silicon"></a>
<a href="https://github.com/chendagoat/openclip/releases/latest/download/openclip-mac-intel.dmg"><img src="docs/images/download-mac-intel.svg" height="46" alt="Download for Mac, Intel"></a><br>
<a href="https://github.com/chendagoat/openclip/releases/latest/download/openclip-linux-ubuntu.deb"><img src="docs/images/download-linux-ubuntu.svg" height="46" alt="Download for Linux, Ubuntu .deb"></a>
<a href="https://github.com/chendagoat/openclip/releases/latest/download/openclip-linux.AppImage"><img src="docs/images/download-linux-appimage.svg" height="46" alt="Download for Linux, AppImage"></a>

<sub>Windows 10 and 11 (x64), macOS 13 and later, Ubuntu 24.04, and other Linux from 2024 or later. <a href="#install">Which one do I need?</a></sub>

[Install](#install) · [What works where](#what-works-where) · [Build it](docs/building.md) · [Report a problem](https://github.com/chendagoat/openclip/issues)

</div>

![The openclip library: clips and sessions grouped by day, with the recorder on the left](docs/images/library.webp)

openclip sits in the tray and holds the last moments of play in memory. When something good happens, press
<kbd>F8</kbd> and it becomes a clip.

## What it does

- **Clips.** <kbd>F8</kbd> saves the last 30 seconds. Choose any length from 15 seconds to 5 minutes.
- **Sessions.** <kbd>F9</kbd> starts and stops a full recording. You can still save clips while it runs.
- **Library.** Watch, trim, rename, favorite and delete. Trims are instant and keep full quality.
- **Copy for Discord.** Makes a copy under 19 MB, trimmed how you like, ready to paste.
- **Storage limit.** The oldest recordings make room for new ones. Favorites are never deleted.

| Trim by dragging, or type the time | Every setting says what it changes |
|---|---|
| ![Trimming a clip with amber handles on a timeline](docs/images/trim.webp) | ![The settings page, with clip length, hotkeys and picture](docs/images/settings.webp) |

<sub>The clips in these pictures are made-up samples.</sub>

## Install

> [!NOTE]
> openclip is an early version. It has been used most on Windows. The Mac app has only been tried on test machines so
> far, and Linux only on X11, so please [say so](https://github.com/chendagoat/openclip/issues) if something is off.

The buttons above and the links below always get the latest version. Older ones are on the
[releases page](https://github.com/chendagoat/openclip/releases).

| | File | Good to know |
|---|---|---|
| **Windows** 10 and 11, x64 | [`openclip-windows-x64-setup.exe`](https://github.com/chendagoat/openclip/releases/latest/download/openclip-windows-x64-setup.exe) | Not signed yet. If Windows doesn't recognize it, choose **More info**, then **Run anyway**. |
| **Mac** with an M chip, macOS 13 and later | [`openclip-mac-apple-silicon.dmg`](https://github.com/chendagoat/openclip/releases/latest/download/openclip-mac-apple-silicon.dmg) | Not signed yet, so macOS [asks you to allow it](docs/install.md#macos). |
| **Mac** with an Intel chip, macOS 13 and later | [`openclip-mac-intel.dmg`](https://github.com/chendagoat/openclip/releases/latest/download/openclip-mac-intel.dmg) | The same. |
| **Ubuntu** 24.04 | [`openclip-linux-ubuntu.deb`](https://github.com/chendagoat/openclip/releases/latest/download/openclip-linux-ubuntu.deb) | You don't need OBS Studio. |
| **Other Linux**, 2024 or later | [`openclip-linux.AppImage`](https://github.com/chendagoat/openclip/releases/latest/download/openclip-linux.AppImage) | Make it executable and run it. |

The [install guide](docs/install.md) covers each system, what the installer adds, and where your clips are kept.
Updating never touches your clips or settings.

## What works where

| | Records | Hotkeys |
|---|---|---|
| Windows 10 and 11 | the fullscreen game, or the whole screen | yes |
| Linux, X11 | the whole screen | yes |
| Linux, Wayland | the screen or window you pick | [set up in your desktop's settings](#hotkeys-on-wayland) |
| macOS 13 and later | the whole screen | yes |

Automatic highlights aren't here yet. They're planned next, starting with CS2 and League of Legends.

### Hotkeys on Wayland

Programs can't listen for keys there. In your desktop's keyboard settings, add a shortcut that runs
`openclip --save-clip`, and one that runs `openclip --toggle-session`.

## Privacy

Your recordings stay on your computer. openclip has no account, ads, uploads or telemetry, and it records nothing
until you turn the recorder on. Twice a day it asks GitHub if there's a newer version. That request says nothing about
you, and you can turn it off in Settings.

## Help out

Found a bug, or missing something? [Open an issue](https://github.com/chendagoat/openclip/issues) and say which system
you're on. To work on the code, start with the [build guide](docs/building.md). The app is Rust and
[Tauri](https://tauri.app), with a [Svelte](https://svelte.dev) window.

## License

[GPL-3.0-or-later](LICENSE). openclip is built on [OBS](https://obsproject.com) and
[libobs-rs](https://github.com/libobs-rs/libobs-rs), and is not affiliated with either.
