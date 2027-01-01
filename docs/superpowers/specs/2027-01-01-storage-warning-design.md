# A warning before storage runs out

Approved on January 1, 2027. The first step of cloud saving, and useful without a cloud.

**Why.** A full drive ends recording in the middle of a game, and the storage limit deletes recordings that
nobody was ever asked about. Once clips can go to a cloud, the limit must never delete by surprise.

## What the player meets

- **Drive warning.** Once, when less than 10 GB is free on the recordings drive, with the recorder on or off.
  Again only after 12 GB (the line plus a fifth) was free in between. A line in the window stays until then.
  Its button opens the library with the largest recordings first.
- **First deletion at a limit.** openclip asks "Make room by deleting the oldest?" and keeps everything until
  the player says yes, even over the limit. People who already use openclip are asked too. It asks by itself
  once for each limit, and again if that limit changes or its yes is lost. After "Not now" a line in the window stays, with a button that asks again.
- Lowering a limit and confirming what that deletes is a yes as well, for that limit only.
- **Never over a game.** Messages wait until no game is open and nothing is fullscreen. Games in a
  window, and any game off Windows, are only noticed if openclip makes highlights of them.
- **Sessions.** Starting one says for how long there is room.
- **Settings.** A switch for the drive warning and a choice of 5, 10, 25 or 50 GB. The alarm at about 1 GB stays
  and can't be turned off.
- **Library.** Newest first or largest first.

## Rules

- Clips and highlights have a limit each, so each needs its own yes. Without it, or if it can't be read, that
  limit deletes nothing.
- The window can't set the yes through the general settings call.
- A yes ends when the limits are lost, or when a folder with older recordings is chosen. It was meant for others.
- It also ends when that limit is lowered without a confirmation. openclip then saw nothing to delete, but there
  may be recordings on a drive that isn't plugged in.
- Nobody is asked about highlights while some still wait to be kept or deleted, because those would go first.
- A limit and its yes are saved together. Otherwise a yes could apply to the old limit.
- While the library is damaged, the limits are lost or videos are still being looked for, nobody is asked for
  the yes, and none counts: the message about that comes first.
- The drive warning also comes if the recorder already says that the next clip may not fit. Otherwise the window
  would open with nothing to read.

**The catch, accepted:** someone who ignores the question can fill the drive, and then no clip can be saved.

## Approaches

| | Trade-off |
|---|---|
| **A check every few seconds, apart from the recorder** (chosen) | Notices a drive that other programs fill |
| Check when something is saved | Less work, but misses that, and everything while the recorder is off |
| A queue of messages | Not needed: what there is to say follows from the state, so a restart loses nothing |

**Not part of it:** anything with a cloud, choosing which clips matter, and freeing space by itself.
