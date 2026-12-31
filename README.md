<div align="center">

<img src="src-tauri/icons/icon.svg" width="88" alt="">

# openclip

**Press a key and keep the last 30 seconds of your game.**

Free, open source game clipping for Windows, Linux and macOS.<br>
No account, no ads, no uploads.

<a href="https://github.com/chendagoat/openclip/releases/latest/download/openclip-windows-x64-setup.exe"><img src="docs/images/download-windows-x64.svg" height="58" alt="Download for Windows, x64"></a>

<sub>Windows 10 and 11, 64-bit (x64). <a href="#install">Other systems</a></sub>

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
> openclip is an early version. The Mac app isn't ready yet, so for now you can [build it yourself](docs/building.md).

The Windows button above always gets the latest version. Everything else is on the
[releases page](https://github.com/chendagoat/openclip/releases/latest).

| | File | Good to know |
|---|---|---|
| **Windows** 10 and 11, x64 | [`openclip-windows-x64-setup.exe`](https://github.com/chendagoat/openclip/releases/latest/download/openclip-windows-x64-setup.exe) | Not signed yet. If Windows doesn't recognize it, choose **More info**, then **Run anyway**. |
| **Ubuntu** 24.04 | `.deb` | You don't need OBS Studio. |
| **Other Linux**, 2024 or later | `.AppImage` | Make it executable and run it. |
| **macOS** 13 and later | `.dmg` | Still being tested. Not signed yet, so macOS asks you to allow it. |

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
