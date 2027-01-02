# Install, update and uninstall

[Windows](#windows) · [Linux](#linux) · [macOS](#macos)

The [home page](../README.md#install) has a download for each system. Every version is on the
[releases page](https://github.com/chendagoat/openclip/releases), and you can also [build one yourself](building.md).

## Windows

Run `openclip-windows-x64-setup.exe`, which is for 64-bit (x64) Windows 10 and 11. It installs for you
alone, so Windows doesn't ask for an administrator. The installer isn't signed yet, so Windows may say it doesn't
recognize it. Choose **More info**, then **Run anyway**.

To update, press **Update to** in openclip. It downloads the new installer from this project's releases, checks that it's
the file that was released, closes, installs it, and opens again. Up to 0.2.0, run the newer installer yourself. Either
way only the app is replaced, because your things live elsewhere:

| | Where | Update | Uninstall |
|---|---|---|---|
| The app | `%LOCALAPPDATA%\openclip` | replaced | removed |
| The file that has Counter-Strike 2 report kills | `gamestate_integration_openclip.cfg` in the game's `cfg` folder | kept | removed |
| openclip's mod for Geometry Dash, if you turned that on | `chendagoat.openclip.geode` in `geode\mods`, and its address in `geode\config\chendagoat.openclip` | kept | removed |
| Settings, clip titles, thumbnails | `%APPDATA%\io.github.chendagoat.openclip` | kept | kept, unless you tick the box |
| Clips, sessions and Discord copies | `Videos\openclip`, or the folder you chose | kept | kept |
| Copies of your clips, if you turned that on | `openclip` in the folder you chose under **Cloud** | kept | kept |
| The log | `%LOCALAPPDATA%\io.github.chendagoat.openclip\logs` | kept | kept, unless you tick the box |

What the installer does, all of it:

- Copies the app, with the recording parts of OBS, ffmpeg and Microsoft's C++ runtime next to it.
  `third-party.txt` there lists them.
- Adds a Start menu shortcut, an entry under Installed apps, and a desktop shortcut if you leave that ticked.
- Downloads WebView2 from Microsoft, only if Windows doesn't have it already. It says so when it does.

It doesn't start openclip with Windows. openclip records nothing until you turn the recorder on, except while you play
Counter-Strike 2, or Geometry Dash if you said yes to it. You can turn that off under **Games**.

To uninstall, open **Settings**, **Apps**, **Installed apps** in Windows, find openclip and choose **Uninstall**. It closes
openclip first, and your clips stay where they are.

## Linux

- **Ubuntu 24.04 and what's based on it:** `sudo apt install ./openclip-linux-ubuntu.deb`. It adds a menu
  entry, and brings its own copy of OBS's recording parts, so you don't need OBS Studio.
- **Other distributions:** make `openclip-linux.AppImage` executable and run it. Everything is
  inside. It needs glibc 2.39 or later, which means a distribution from 2024 or later.

To update, press **Update to** in openclip. The package needs your password for that, and the AppImage has to be in a folder
that you can write to. Up to 0.2.0, install the newer package or replace the AppImage yourself. Clips are in `openclip` in your videos folder,
settings in `~/.local/share/io.github.chendagoat.openclip`, and neither is touched.

Before you remove openclip, run `openclip --forget-games`. That takes its file,
`gamestate_integration_openclip.cfg`, out of Counter-Strike 2's `cfg` folder, and its mod out of Geometry Dash, which removing the
package can't do. Left behind, they do nothing.

## macOS

Open `openclip-mac-apple-silicon.dmg` if your Mac has an M chip, or `openclip-mac-intel.dmg` if it has an Intel one, and
drag openclip to Applications. **About This Mac** in the Apple menu says which it is. It isn't signed with an
Apple developer account, so the first time macOS refuses to open it: go to **System Settings**, **Privacy &
Security**, and choose **Open Anyway**. macOS then asks whether openclip may record the screen.

Before you remove openclip, turn off Geometry Dash under **Games** if you had it on, so its mod goes too.

To update, press **Update to** in openclip, which has to be in Applications or another folder that you can write to. Up to
0.2.0, replace the app yourself. Because the app isn't signed with a developer account, macOS may ask again whether the new
one may record the screen. Clips are in `Movies/openclip`, settings in
`~/Library/Application Support/io.github.chendagoat.openclip`, and neither is touched.

## Copies in a folder

Under **Cloud**, openclip can keep a second copy of the clips you choose in a folder of yours. Pick one on another drive, or one
that the app of a cloud sends on. Next to each video is a small file with its title and star, so they come back too.

- New clips aren't copied by themselves, sessions can't be copied yet, and nothing is copied while you play.
- While it's on, no storage limit deletes anything, so keep an eye on your drive.
- Deleting a clip in openclip leaves its copy alone. To delete the copy, do it in the folder.
- On a new PC, or after you reinstall openclip, turn it on with the same folder, and **Get it back** is next to each clip.
- openclip only sees the folder. Whether your cloud app has sent a clip on, only that app can tell you.

## Geometry Dash

openclip hears about your levels from a small mod of its own, and mods for this game need
[Geode](https://geode-sdk.org/install). Install Geode, open the game with it once, then turn Geometry Dash on under
**Games** and restart the game. openclip finds the Steam version only. A new version of the game can stop every mod until
it's updated, this one too.
