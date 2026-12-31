# openclip v1 design

## Intent
An open source game clipping app in the spirit of Outplayed, for Windows, Linux and macOS.

## First version
- Lives in the tray and keeps the last N seconds of play (default 30). A hotkey saves them as a clip.
- Records full sessions on a second hotkey. Clips can still be saved while a session is recording.
- Library: watch, trim, rename, favorite, delete.
- Storage limit removes the oldest recordings first. It never removes favorites or the newest recording.
- Everything stays on the computer: no account, ads, uploads or telemetry.

## Later
Automatic highlights (CS2 and League of Legends first), starting when a game launches, native Wayland
hotkeys, installers for every platform.

## Approaches
| Approach | Trade-off |
|---|---|
| **Own app on OBS's engine (chosen)** | One proven capture and encoding stack on three systems; makes openclip GPL and means shipping OBS's libraries |
| Fork Segra | Strong on Windows at once; inherits its code, and Linux is an alpha with no Mac version |
| A native recorder per system | Smallest download; three capture stacks to write and maintain |

## How it is built
- `crates/core`: settings, library, storage limit, trimming. No OBS or UI, so it is testable anywhere.
- `crates/engine`: the only code that touches libobs. Replay buffer and session share one pair of encoders.
  Encoders are tried hardware first, then software, until one really starts.
- `src-tauri`: tray, hotkeys, commands, and a loopback-only media server for playback.
- `ui`: Svelte.
- Trims copy the video without re-encoding. They start on the keyframe at or before the chosen point; the
  engine asks for a keyframe every second, so a clip can start up to a second early.
- Renaming changes the title in the library, not the file name.
- A file that is missing (an unplugged drive, say) keeps its library entry but is hidden.

## Platforms
| | Video | Hotkeys |
|---|---|---|
| Windows | fullscreen game hook, or whole screen | global |
| Linux X11 | whole screen | global |
| Linux Wayland | the screen or window picked in the system dialog | bind `openclip --save-clip` in the desktop's settings |
| macOS 13+ | whole screen | global |

License: GPL-3.0-or-later, required by the Rust OBS bindings (GPL-3.0).
