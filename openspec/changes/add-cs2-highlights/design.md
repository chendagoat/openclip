# Design

## Context

See `proposal.md` for why, and `specs/` for the behavior.

| Word | Means |
|---|---|
| Recorder | While it is on, OBS keeps the last stretch of play in memory: the replay buffer. F8 saves that as a clip |
| Clip length | The setting for how long the buffer is, from 15 seconds to 5 minutes |
| Session | A long recording straight to disk. F9 starts and ends it |
| Play | Kills close enough to share one highlight |
| Uncut file | The whole buffer as OBS wrote it, before the plays are cut from it |
| Undecided | A Deathmatch highlight the player hasn't kept or deleted yet |

What shapes the approach:

- `Controller` (`crates/core/src/controller.rs`) owns the recorder, library and settings. The window, tray and
  hotkeys all go through it, from any thread. The recorder is behind one lock, so two saves can't overlap.
- OBS's replay buffer can only be written out whole. At 20 Mbps that is about 76 MB for 30 seconds and 760 MB for
  5 minutes. Waiting for a save can take up to 30 seconds before it counts as failed.
- `Controller::start` notes that someone has turned the recorder on (`started`), and from then on it turns on whenever
  openclip opens. `Controller::open` also sets it if the library holds any recording.
- OBS loads in the background, and starting the recorder before that fails with `NotReady`. During a session, changed
  settings wait, so the recorder can run with another clip length than the settings say (`recording_with`).
- `save_clip` sleeps for up to about a second when the last save was under a second ago, because OBS names clips
  by the second.
- Videos have a keyframe every second, and trims copy from the keyframe at or before the chosen point. What comes before the point is
  marked as not to be shown.
- openclip finds its own recordings by file name (`kind_of` in `library.rs`), and stops listing files whose name
  it doesn't recognize. `store::load` sets the whole library file aside if any part of it can't be read.
- CS2's Game State Integration reads `game/csgo/cfg/gamestate_integration_<name>.cfg` when the game starts, and
  then sends JSON by HTTP POST to the address in it. Kills are only reported as a running total.

## Goals / Non-Goals

**Goals:**
- Detection and timing logic that can be tested without CS2, OBS or a clock.
- As few bytes written to disk as the replay buffer allows.

**Non-Goals:**
- Writing only part of the replay buffer. OBS has no call for it.
- Smaller highlight files through re-encoding.
- Re-encoding for cuts.

## Architecture

```
CS2 --HTTP POST--> game_reports (src-tauri)      listens, checks size and secret
                        |  body, time of arrival
                        v
                   cs2::Detector (core)          count went up -> kills
                        |  kill time, map, mode
                        v
                   highlights::Plays (core)      groups kills, says when to save
                        |  due
                        v
                   Controller (core)             saves buffer, cuts plays, deletes the uncut file
                        |                 \
                   Recorder (engine)       Ffmpeg, Library
```

| Part | Where | Does |
|---|---|---|
| `cs2` | new `crates/core/src/cs2.rs` | Reads a report, detects kills, makes the config text, reads Steam's files, names maps |
| `highlights` | new `crates/core/src/highlights.rs` | `Plays`: pending kills, when they are due, and which ranges to cut. No files, no clock |
| `Controller` | `crates/core/src/controller.rs` | Holds `Plays`, saves, cuts and lists highlights |
| `game_reports` | new `src-tauri/src/game_reports.rs` | The listener, the worker, finding Steam, adding and removing the config file |

### From a report to a kill

The fields, as used by [CounterStrike2GSI](https://github.com/antonpup/CounterStrike2GSI) and
[Segra](https://github.com/Segergren/Segra):

| Field | Holds |
|---|---|
| `auth.token` | The secret from openclip's file |
| `provider.steamid` | The account that CS2 runs under, so the person at this computer |
| `player.steamid`, `player.match_stats.kills` | The player on screen, who is someone else while spectating |
| `map.name`, `map.phase`, `map.mode` | `de_mirage`; `warmup`, `live`, `intermission` or `gameover`; `competitive`, `deathmatch` and others |

`Detector` keeps the map name and the last kill count, or no count at all. The first row that fits applies.

| Report | What it does |
|---|---|
| `player.steamid` differs from `provider.steamid` (spectating), or there are no stats | The last count is forgotten |
| Map phase is `warmup` or unknown, or there is no map | The last count is forgotten |
| Another map, or a lower count | The count becomes the new starting point |
| No last count | The count becomes the starting point |
| Phase is `live`, `intermission` or `gameover`, and the count rose by n | n kills at the time of arrival |

`gameover` is included because the kill that ends a match can arrive with it. Every kill in a report gets the time
the report arrived. With the intervals below that should be a few tenths of a second late, which the match log has to
confirm. The count is forgotten while spectating, because a kill by grenade after the player's death would otherwise
show up much later and save the wrong footage.

### Turning on, and the recorder

| Setting `cs2_highlights` | Means |
|---|---|
| none | The player never used the switch. openclip checks Steam when it starts |
| `true` | On, turned on by openclip or by the player |
| `false` | Turned off by the player. openclip never changes it |

CS2 counts as played if `LastPlayed` in `appmanifest_730.acf` is above 0. `cs2_told` notes that the player closed the
notice or used the switch. If `cs2_highlights` is `true` and CS2 isn't found, openclip listens all the same.

The first valid report opens the game, and 60 seconds without one, or turning highlights off, closes it. CS2 is asked
for a report at least every 10 seconds. Whether it also sends them during a long map load has to be seen in the match log.

The worker applies one rule every half second, so nothing depends on an event that came too early:

- **Start the recorder** if highlights are on, the game is open, `cs2_told` is set, OBS has loaded, a screen is
  remembered where Wayland needs one, and in this run of the game the player hasn't turned the recorder off and no start
  has failed. The game then owns the recorder. `start_for_game` doesn't set `started`.
- **Stop it** if the game owns it, the game has closed, and no session is running. Pending plays are saved first.

The player turning the recorder on or off ends the game's ownership. Restarts by `check_recorder` or a changed setting
don't. A recorder that came on with openclip isn't owned by the game.

`Controller::open` no longer sets `started` from the library. Otherwise a single highlight would turn the recorder on at
every start. Version 0.1.0 already saves `started`, so nobody who updates loses it.

### Deathmatch

`map.mode` is `deathmatch`. The mode travels with each kill, and plays never mix modes. Its highlights are listed with
`undecided: true`. `Controller::recordings` stays complete, so moving and the limits see them, and only the list for the
window leaves them out. Keeping clears the mark, deleting removes the files.

The question is a dialog in the window. When the game closes and something is undecided, openclip opens the window,
once nothing else is fullscreen and without taking the keyboard. `Snapshot` says how many are undecided, their size, and whether the game is open. The dialog shows only
while it is closed, also when the window is opened later.

The same dialog introduces highlights after the first game that left any, so that a player who never chose the feature
learns what it did. Two dialogs in a row would be one too many. `cs2_shown` is set however it is closed.

### From kills to saves

A kill covers `[kill - 5 s, kill + 4 s]`. Kills whose ranges overlap are one play. `B` is the clip length the
recorder runs with (`recording_with`), not the one in the settings. The margin `M` is 3 seconds plus a sixtieth of
`B`, at most 5: a keyframe (1), the half-second check, the naming wait in `save_clip` (1), and time for an F8 write that
is in the way. That write took 0.6 seconds for a 15-second buffer on the development PC. A larger margin would split
kills 2 seconds apart into two mostly identical highlights at that setting.

- **Due:** the start of the oldest play `+ B - M`, but never earlier than 4 seconds after its first kill. That is 21.5
  seconds after that kill with the default 30 seconds, and 6.75 seconds after it with 15.
- **At a save**, every play that can't grow any more (9 seconds since its last kill) is cut from that one file.
- **A play that can still grow** waits for a later save, unless it is the oldest one and therefore due. Then it is
  split: kills whose 4 seconds are complete are cut now, and the others start the next play.
- **Where to cut:** the file ends at the moment the save was asked for. A point `t` is at
  `length of file - (asked at - t)`, kept within the file.

The save time has to be taken after `save_clip`'s own wait, or cuts could be a second off. `Recorder::save_clip`
therefore returns an `Instant` together with the path, and kills are timed with the same clock.

### Files

| Step | Name | Why |
|---|---|---|
| OBS writes | `Clip 2026-12-31 19-07-00.mp4` | OBS's own pattern, the same as F8 |
| Renamed while the recorder is still locked | `Clip 2026-12-31 19-07-00 uncut.part.mp4` | `kind_of` skips names ending in `.part`, so it is never listed as a clip |
| Cut | `Clip 2026-12-31 19-07-00 highlight 1.mp4` | Still recognized, also by openclip 0.1.0 |
| A trim of it | `Clip 2026-12-31 19-07-00 highlight 1 trim 1.mp4` | An ordinary clip |

A recording is a highlight if its name has `highlight N` after the time and no `trim`. That is worked out from the name and
not stored, so it also survives a lost library, a stay in 0.1.0, and the number that moving adds to a name that is taken.

The uncut file is deleted after cutting, whether or not that worked. Uncut files and unfinished cuts
(`… highlight N.part.mp4`) left by a crash are deleted when openclip starts, by those exact patterns and only in the
recordings folder.

### Threads and locks

- The listener notes the time of a report and leaves the rest to a thread of its own, so a program that connects and then
  says nothing holds up nobody. That thread checks size and secret, passes the report on, and only then answers. CS2
  waits for the answer before it sends the next one, which keeps them in order.
- The worker takes the reports, applies the rule for the recorder, and saves and cuts when a save is due. The recorder is
  locked only while OBS writes, not while ffmpeg cuts. F8 and F9 therefore wait for at most one write.
- The worker never waits for the window or the tray. While openclip quits, the main thread waits for the worker, and
  Tauri's calls to the tray wait for the main thread.
- If a save fails, only the oldest play is given up. The others are tried again when they are due.
- Everything that stops the recorder goes through `Controller`. If kills are pending, it saves first and cuts once the
  recorder is released. If the recorder broke by itself, the pending kills are dropped and logged.
- One lock is held from the save until the last cut, as `making_thumbnail` does for thumbnails. Quitting stops the
  listener, waits up to 30 seconds until that lock is free, and then stops the recorder, which saves pending plays.

### The file in CS2's folder

`gamestate_integration_openclip.cfg`, with the address `http://127.0.0.1:31730/`, a secret under `auth`,
`buffer` and `throttle` of 0.1 seconds, a `heartbeat` of 10 seconds, and only the components `provider`, `map`,
`player_id` and `player_match_stats`. The secret is 32 random bytes, made the way `media_server.rs` makes its token and
stored the first time highlights turn on. The port is fixed because the file is read only when the game starts. It is
below the range that systems hand out to other programs.

CS2 is found through Steam's folder (the registry on Windows, `~/.steam/steam`, `~/.local/share/Steam` and the
Flatpak and Snap folders on Linux), then `steamapps/libraryfolders.vdf`, then `appmanifest_730.acf` in each library.

### Data

| | New | Default |
|---|---|---|
| `Settings` | `cs2_highlights: Option<bool>` | none |
| | `cs2_told: bool` | `false` |
| | `cs2_shown: bool` | `false` |
| | `highlight_limit_gb: u32`, 0 is no limit | `10` |
| | `cs2_secret: Option<String>` | none |
| `Recording` | `undecided: bool` | `false` |
| `Snapshot` | `games` (false on macOS), `highlight_bytes` with the undecided ones, `undecided` (number and size) | |
| | `cs2`: off, no report yet, connected, closed, and the last problem in words | |

`change_settings` can't change `cs2_highlights`, `cs2_told`, `cs2_shown` or `cs2_secret`, as it can't change `wayland_token` today. The
switch and the notice have commands of their own, so the setting and the file in CS2's folder always change together.

A smaller limit asks before it deletes. The number comes from `Library::cleanup_plan` through a command, because the
window's own copy of that rule, `wouldDelete`, can't see undecided highlights.

`Snapshot.total_bytes` becomes the size of the player's own recordings, to match the limit it is shown against.

## Decisions

- **Footage from the replay buffer.**
  - Record every match and cut it afterwards. Rejected by author: about 9 GB per hour at the default quality.
  - Only mark kills in F9 sessions. Rejected by author: forgetting F9 would mean no highlights.
- **Every kill is saved.**
  - Only multi-kills, or a setting to choose. Rejected by author: no kill is to be missed.
- **Highlights have their own storage limit.**
  - One limit, deleting the oldest or highlights first. Rejected by author: neither kind is to push out the other.
- **Save as late as the buffer allows.** The author asked for the most storage-efficient option. One write can serve
  several plays. Even with kills all match long, the temporary files add up to about the match's own length at the
  5-minute setting and about twice that at 30 seconds, because consecutive saves overlap. At 15 seconds it comes close to
  one 38 MB write per play, and never more than one per kill.
  - A second replay buffer of fixed length, only for highlights. Found in review, not taken: it costs memory all the
    time and adds a second OBS output to start, stop and watch.
  - Save 9 seconds after each play. Rejected by author: 20 separate kills at the 5-minute setting would write about
    15 GB.
- **On by itself, and the recorder with it.** Chosen by author.
  - Off until the player turns it on. Rejected by author: it should be on for people who play CS2.
  - Only highlights, with the recorder left to the player. Rejected by author: the recorder is to come on too.
- **Steam's record, not a running process, shows that someone plays CS2.** It is there before the game opens, so
  someone who has played before doesn't have to restart the game if openclip was opened first.
- **Reports, not the list of processes, show that CS2 is open.** They need no extra code for each system. The cost is a
  minute's delay after closing. If the match log shows pauses of over a minute, openclip also checks whether CS2 still
  runs before it counts as closed.
- **Deathmatch is saved first and asked about later.** Chosen by author. The buffer is long gone by the end of a match. Asking before it
  starts would interrupt the game.
  - Save it like other modes, and let the limit deal with it. Rejected by author: openclip is to ask.
- **One question for all undecided highlights**, when the game closes and not after each match, where the window would
  cover the game.
- **The Windows uninstaller removes the file**, by running `openclip.exe --forget-games` before it deletes openclip's own
  files, unless it is an update. `main` handles that before anything else starts, so it never reaches an openclip that is
  already open. If it fails, uninstalling goes on. openclip added the file without being asked, so it shouldn't stay.
- **The file name marks a highlight, not a third `Kind`.** openclip 0.1.0 can't read an unknown kind, and would set the whole
  library aside if someone went back to it. It ignores an unknown field like `undecided`.
- **Kills by counting, not by reading the screen.** The count is the same in every language and resolution, and costs
  the graphics card nothing.
- **A listener of its own, not the media server.** That one has a random port and token on each start, and CS2 needs
  an address that stays the same.
- **`winreg` for the Steam folder on Windows.** It is already in `Cargo.lock` for building. Running `reg.exe` and
  reading its output is the alternative, and breaks more easily.
- **No plugin system for games.** `Plays` takes a time, a map and a mode, and knows nothing of CS2. League of Legends can
  call it the same way.

## Risks / Trade-offs

- **Not tested in the real game.** CS2 isn't in the Steam libraries on the development PC → the reports of a real match
  are logged before the parts that depend on them are built, and a played match is a condition for the release.
- **Report format.** Valve's own page describes CS:GO. The fields used here come from two working CS2 integrations
  → an unexpected report is ignored, and the Games page keeps saying that there was no report yet.
- **Many clips.** A 20-kill match can add about 500 MB. Deathmatch can add far more → it is asked about, and the
  separate limit holds the total. A long Deathmatch can lose its own first highlights before the question comes.
- **Large temporary files.** A save at the 5-minute setting needs about 760 MB free for a moment → it goes to the
  recordings folder, and a failed save is logged and cleaned up.
- **A crash loses pending plays**, up to one buffer length → accepted for fewer writes.
- **A kill by grenade or fire after the player has died gets no highlight.** CS2 doesn't say when it happened.
- **Late arrival.** Highlights show up 20 seconds after the kill by default, and almost 5 minutes at the longest
  setting → the Games page says so.
- **F8 or F9 during a write** waits for it. An F8 clip then ends that much later and loses as much at its beginning, and
  a session starts that much later → the recorder is never locked while ffmpeg runs.
- **An F8 write of more than about 2 seconds** right before a save is due can cost a highlight its lead-in → the margin
  is used up before the kill itself is lost.
- **Another local program that reads the config file could send false reports.** It could turn the recorder on, add false
  highlights and so push out real ones → accepted, because such a program could record the screen itself.
- **Removing the Linux packages leaves the config file** in CS2's folder, where it does nothing without openclip → the
  README says to turn the switch off first.
- **The question can cover another game** that was opened within a minute of closing CS2 → it comes only if something is
  undecided.
- **openclip records without being asked each time**, and in whole-screen mode that includes the desktop → the notice
  comes first, the recorder stops with the game, and the README, install guide and installer text say so.
- **Reports may pause** for over a minute, in a long map load or a suspended game → openclip would stop early ask
  about Deathmatch over the game, and forget that the player had turned the recorder off. The match log shows whether
  this happens.

## Migration Plan

New fields have defaults, so files from 0.1.0 load as they are.

Version 0.1.0 can still open what this version saved, but shows highlights, also undecided ones, as ordinary clips. They
then count towards its single limit, so it may delete older recordings. It also forgets the highlight settings, including
that they were turned off. The file names still mark the highlights if openclip is updated again.
