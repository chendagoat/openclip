# Install, update and uninstall

[Windows](#windows) · [Linux](#linux) · [macOS](#macos)

Installers are published on the [releases page](https://github.com/chendagoat/openclip/releases). If there are none
there yet, you can [build one yourself](building.md).

## Windows

Run `openclip-windows-x64-setup.exe`, which is for 64-bit (x64) Windows 10 and 11. It installs for you
alone, so Windows doesn't ask for an administrator. The installer isn't signed yet, so Windows may say it doesn't
recognize it. Choose **More info**, then **Run anyway**.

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

## Linux

- **Ubuntu 24.04 and what's based on it:** `sudo apt install ./openclip_<version>_amd64.deb`. It adds a menu
  entry, and brings its own copy of OBS's recording parts, so you don't need OBS Studio.
- **Other distributions:** make `openclip_<version>_x86_64.AppImage` executable and run it. Everything is
  inside. It needs glibc 2.39 or later, which means a distribution from 2024 or later.

To update, install the newer package or replace the AppImage. Clips are in `openclip` in your videos folder,
settings in `~/.local/share/io.github.chendagoat.openclip`, and neither is touched.

## macOS

Open `openclip_<version>_<arm64 or x86_64>.dmg` and drag openclip to Applications. It isn't signed with an
Apple developer account, so the first time macOS refuses to open it: go to **System Settings**, **Privacy &
Security**, and choose **Open Anyway**. macOS then asks whether openclip may record the screen.

To update, replace the app. Clips are in `Movies/openclip`, settings in
`~/Library/Application Support/io.github.chendagoat.openclip`, and neither is touched.
