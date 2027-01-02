<div align="center">

<img src="src-tauri/icons/icon.svg" width="88" alt="">

# openclip

**Hit the shot, press a key, keep the clip.**

openclip exists because instant replay shouldn't need an account or a bloated launcher. Your clips stay yours, and go nowhere unless you choose it.<br>
Free and open source, for Windows, Mac and Linux.

<a href="https://github.com/chendagoat/openclip/releases/latest/download/openclip-windows-x64-setup.exe"><img src="docs/images/download-windows-x64.svg" height="58" alt="Download for Windows, x64"></a>

<a href="https://github.com/chendagoat/openclip/releases/latest/download/openclip-mac-apple-silicon.dmg"><img src="docs/images/download-mac-apple-silicon.svg" height="46" alt="Download for Mac, Apple silicon"></a>
<a href="https://github.com/chendagoat/openclip/releases/latest/download/openclip-mac-intel.dmg"><img src="docs/images/download-mac-intel.svg" height="46" alt="Download for Mac, Intel"></a><br>
<a href="https://github.com/chendagoat/openclip/releases/latest/download/openclip-linux-ubuntu.deb"><img src="docs/images/download-linux-ubuntu.svg" height="46" alt="Download for Linux, Ubuntu .deb"></a>
<a href="https://github.com/chendagoat/openclip/releases/latest/download/openclip-linux.AppImage"><img src="docs/images/download-linux-appimage.svg" height="46" alt="Download for Linux, AppImage"></a>

<sub><a href="#install">Which one do I need?</a> · <a href="#where-it-stands">What works right now</a> · <a href="https://github.com/chendagoat/openclip/issues">Report a problem</a></sub>

</div>

![The openclip library: clips and sessions grouped by day, with the recorder on the left](docs/images/library.webp)

<sub>The app is real, the matches aren't: these are drawn demo scenes until there's footage worth showing.</sub>

## What it does

You're playing, and something happens that nobody will believe. Press <kbd>F8</kbd>. The last 30 seconds are saved, and
you never left the game.

- **Clips** are as long as you like, from 15 seconds to 5 minutes.
- **Whole matches** work too. <kbd>F9</kbd> records until you press it again, and <kbd>F8</kbd> still saves clips along the way.
- **Counter-Strike 2 saves itself.** openclip notices when you play it, and keeps every kill as a highlight. Under **Games** you choose how many kills in a row it takes, how much you see around them and which modes count, or turn it off.
- **Geometry Dash too, if you like.** Say yes once, and openclip keeps the levels you complete and your new bests from 50%. It needs [Geode](https://geode-sdk.org), the game's mod loader.
- **Gentle on slower PCs.** **Record lighter** in Settings takes far less of your PC, and openclip offers it if yours can't keep up.
- **Trim** off the running around. Drag the two handles, mute your microphone if you need to, and save just the good part. The picture stays just as sharp.
- **Show your friends.** One button makes a version that fits Discord's 20 MB, or 10 MB if you like, and you paste it straight into the chat. Another copies the file as it is.
- **Updates itself.** When there's a new version, one button downloads it, installs it and opens openclip again. Nothing is installed until you press it.
- **Never tidy up.** Set a storage limit, and the oldest clips make room for new ones, once you've said they may. openclip also tells you before your drive is full. Highlights have a limit of their own, so they never push out your clips. What you star stays.
- **Keep a second copy.** Under **Cloud**, pick a folder, such as one on another drive or one that your cloud app sends on, and back up the clips you choose. You can get them back from there, also after you reinstall openclip. While it's on, no storage limit deletes anything.

| Keep just the good part | See what a setting does before you need it |
|---|---|
| ![Trimming a clip with amber handles on a timeline](docs/images/trim.webp) | ![The settings page, with clip length, hotkeys and picture](docs/images/settings.webp) |

## Where it stands

openclip is early. Here's what works right now, and what nobody has tried yet:

- **Windows** is the furthest along, and saves clips on a real gaming PC with an AMD card. NVIDIA and Intel cards
  should work, but nobody has tried them.
- **Mac** passes its tests on Apple silicon and Intel machines, where it records the screen and saves clips. Nobody has
  played on it yet.
- **Linux** passes the same kind of tests on X11. Wayland is untested, and its hotkeys need
  setting up by hand (see [Install](#install)).
- **Automatic highlights** work for Counter-Strike 2 on Windows and Linux, and for Geometry Dash on all three. They've been
  tested with made-up matches more than with real ones, and nobody has played Geometry Dash with openclip yet. League of
  Legends is next.

## Install

- **Windows:** run the installer and open openclip from the Start menu.
- **Mac:** open the download and drag openclip to Applications. Pick *Apple silicon* for an M chip, *Intel* for older Macs.
- **Ubuntu 24.04:** `sudo apt install ./openclip-linux-ubuntu.deb`
- **Other Linux:** make the AppImage executable and run it.

Then turn the recorder on and go play. Nothing is recorded before you do, with one exception: if you play Counter-Strike 2,
the recorder turns on with the game and off again after it. openclip tells you so the first time, next to the switch for it.
Every other game does that only after you've said yes.

<details>
<summary><b>Windows or macOS warns me about it</b></summary>

<br>

The apps aren't signed yet, because the certificates cost money every year, so your system doesn't know openclip.

- **Windows** may say it doesn't recognize the installer. Choose **More info**, then **Run anyway**.
- **macOS** refuses to open it the first time. Go to **System Settings**, **Privacy & Security**, and choose
  **Open Anyway**. It then asks if openclip may record the screen.

If you'd rather not take that on trust, all the code is here and you can [build it yourself](docs/building.md).

</details>

<details>
<summary><b>What my system needs, and every file</b></summary>

<br>

| | File | Records |
|---|---|---|
| **Windows** 10 and 11, x64 | [`openclip-windows-x64-setup.exe`](https://github.com/chendagoat/openclip/releases/latest/download/openclip-windows-x64-setup.exe) | the fullscreen game, or the whole screen |
| **Mac** with an M chip, macOS 13 and later | [`openclip-mac-apple-silicon.dmg`](https://github.com/chendagoat/openclip/releases/latest/download/openclip-mac-apple-silicon.dmg) | the whole screen |
| **Mac** with an Intel chip, macOS 13 and later | [`openclip-mac-intel.dmg`](https://github.com/chendagoat/openclip/releases/latest/download/openclip-mac-intel.dmg) | the whole screen |
| **Ubuntu** 24.04 | [`openclip-linux-ubuntu.deb`](https://github.com/chendagoat/openclip/releases/latest/download/openclip-linux-ubuntu.deb) | the whole screen, or what you pick on Wayland |
| **Other Linux**, 2024 or later | [`openclip-linux.AppImage`](https://github.com/chendagoat/openclip/releases/latest/download/openclip-linux.AppImage) | the same |

You don't need OBS Studio for any of them. Older versions are on the
[releases page](https://github.com/chendagoat/openclip/releases).

</details>

<details>
<summary><b>Hotkeys on Wayland</b></summary>

<br>

Programs can't listen for keys there, so your desktop has to do it. In its keyboard settings, add a shortcut that runs
`openclip --save-clip`, and one that runs `openclip --toggle-session`.

</details>

<details>
<summary><b>Updating, uninstalling, and where my clips are</b></summary>

<br>

To update, press **Update to** in openclip when it shows up, or install the newer version over the old one, which 0.2.0 and
earlier need. Your clips and settings stay as they are. Clips go in an
`openclip` folder inside your videos folder, unless you choose another. The [install guide](docs/install.md) has the
rest, including everything the installer adds.

</details>

## Privacy

Your clips are yours. There's no account to make, openclip has no server for them to go to, and nobody is counting how often
you play. They stay on your computer, unless you turn on copies under **Cloud** and choose clips for it. Those go to the
folder that you picked, and if a cloud app sends that folder on, to that cloud. Twice a day openclip asks GitHub if there's a newer version, without saying anything about you or your
clips. You can switch that off in Settings.

openclip keeps a small log on your computer of what went wrong, 1 MB at most, and never sends it. If you report a problem,
**Copy report** in Settings gives you text to paste. It leaves out your name, your folders and the titles of your clips.

For highlights, openclip adds one small file to Counter-Strike 2's `cfg` folder, `gamestate_integration_openclip.cfg`. It makes
the game tell openclip, on your own computer, how many kills you have. That's a feature of the game itself: openclip doesn't
read its memory or change anything else. The file goes when you turn highlights off or uninstall.

Geometry Dash has no such feature, so if you turn it on, openclip adds a small mod of its own for Geode. It tells openclip,
on your own computer, which level you completed and how far you got. [Its code](mods/geometry-dash) is here too, and it goes
the same way.

## Help out

You don't have to write code. At this point, an evening of playing with it on and a note about how it went helps most.
These are the biggest gaps right now:

- **You have a Mac or use Wayland.** Does it record? Do the hotkeys work? "Yes, all fine" is useful too.
- **You have an NVIDIA or Intel card.** Are clips smooth, and does your game stay smooth?
- **A hotkey does nothing, or fights with your game.** Tell us which key and which game.
- **You want highlights for your game.** Say which moments you'd want saved without pressing anything.

[Open an issue](https://github.com/chendagoat/openclip/issues) and write it like you'd tell a friend. Say what you run
it on, and that's plenty. If you do write code, the [build guide](docs/building.md) gets you started. It's Rust and
[Tauri](https://tauri.app), with a [Svelte](https://svelte.dev) window.

## License

[GPL-3.0-or-later](LICENSE). Recording is built on [OBS](https://obsproject.com) and
[libobs-rs](https://github.com/libobs-rs/libobs-rs). openclip isn't affiliated with either, just grateful.
