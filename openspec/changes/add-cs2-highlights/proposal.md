# Proposal

## Why

openclip only keeps a moment if the player remembers to press F8 in time. Counter-Strike 2 can report the
player's kill count to a program on the same computer, so openclip can save those moments without a key press.
The README already names CS2 as the first game to get automatic highlights.

## What Changes

- CS2 highlights turn on by themselves once Steam shows that the player has played CS2. openclip says so once, in
  its window. If the player turns them off, they stay off.
- To hear from the game, openclip adds one small settings file to CS2's folder. Turning highlights off, or
  uninstalling openclip on Windows, removes it. CS2 reads the file only when it starts, so openclip says when the
  game has to be restarted.
- The recorder turns on when CS2 opens, and off when it closes if openclip turned it on. openclip itself has to be
  open, because it doesn't start with Windows. **This changes a promise:** until now openclip recorded nothing until
  the player turned the recorder on.
- A new **Games** page in the sidebar above Settings, with a tile for each game. It holds the CS2 switch, its
  connection status and the storage limit for highlights.
- Deathmatch kills are saved but kept out of the library. When CS2 closes, openclip asks whether to keep them,
  and asks again when its window next opens if there was no answer.
- While the recorder is on, every kill the player makes in a live match is saved as a clip. Each clip starts
  5 seconds before the kill and ends 4 seconds after it. Kills whose clips would overlap share one clip.
- The footage comes from the replay buffer that is already running. No session is started, and the video is cut
  without re-encoding.
- Highlights appear in the library among the clips, marked as highlights and titled with the map and the number
  of kills.
- Highlights have a storage limit of their own, 10 GB by default. The existing limit counts only the clips and
  sessions the player made, so neither kind pushes out the other.
- F8 and F9 keep working as they do now, also while a highlight is being saved.

### Not in this change

- Other games. League of Legends is next, and gets its own change.
- One video that joins a whole match's highlights.
- Starting a session (F9) when a game launches, or the recorder for any game but CS2.
- Clips for assists, deaths, round wins or bomb plants.
- macOS, which CS2 doesn't run on. The Games page isn't shown there.
- Reading the screen or the game's memory. openclip uses only what CS2 itself sends.

## Capabilities

### New Capabilities

- `cs2-kill-detection`: connecting to CS2, and deciding which of its reports are kills made by the player in a
  live match.
- `automatic-highlights`: turning detected kills into clips from the replay buffer, and how those clips are
  kept and shown in the library.
- `automatic-recording`: turning the recorder on and off with the game, and when it must not.

### Modified Capabilities

None. The repository has no OpenSpec specs yet.

## Impact

- **`crates/core`**: kill detection, grouping kills into plays, cutting and listing highlights, new settings,
  and a new mark on library entries. Older library and settings files must still load.
- **`src-tauri`**: a second local web server, which only this computer can reach, and finding the CS2 folder.
- **`crates/engine`**: saving a clip also returns when it was asked for, so cuts land in the right place.
- **`ui`**: the Games page, the one-time notice, the Deathmatch question, the first highlights shown once, the highlight mark and the second limit.
- **Installer**: the Windows uninstaller removes openclip's file from CS2's folder.
- **Dependencies**: `winreg` on Windows, to find Steam. It is already in `Cargo.lock` for building.
- **Outside openclip**: one file in CS2's `cfg` folder. Removing the Linux packages leaves it behind unless the
  switch is turned off first.
- **Documents**: `README.md`, `docs/install.md`, `docs/release-notes.md` and the installer's welcome text. All but the
  release notes say that nothing is recorded until the player turns the recorder on.
- **CI**: the Windows job also runs clippy, which so far never sees code that only Windows compiles.
