# Spec Delta

## Purpose

Connects openclip to Counter-Strike 2's own game state reports, and decides which of those reports are kills made
by the player in a live match.

## ADDED Requirements

### Requirement: Highlights turn on for people who play CS2
Until the player has used the switch, openclip SHALL turn CS2 highlights on by itself when Steam shows that CS2 is
installed and has been played.

#### Scenario: CS2 has been played
- **WHEN** openclip starts, the switch was never used, and Steam has a time at which CS2 was last played
- **THEN** CS2 highlights turn on and openclip adds its file

#### Scenario: CS2 was never played
- **WHEN** CS2 isn't installed, or Steam shows that it was never played
- **THEN** CS2 highlights stay off and CS2's folder is unchanged

#### Scenario: Played for the first time while openclip runs
- **WHEN** CS2 is first played while openclip is open
- **THEN** CS2 highlights turn on the next time openclip starts, and the player can turn them on by hand before that

#### Scenario: Turned off by the player
- **WHEN** the player has turned the switch off, and plays CS2 again
- **THEN** CS2 highlights stay off, also after openclip restarts or updates

#### Scenario: A system CS2 doesn't run on
- **WHEN** openclip runs on macOS
- **THEN** it doesn't look for CS2, and the Games page isn't shown

### Requirement: The player is told once
When CS2 highlights turn on by themselves, openclip SHALL say once in its window that kills are saved, that the
recorder turns on with CS2, that a file was added to CS2's folder, and where to turn it off.

#### Scenario: The window is opened
- **WHEN** the window opens after CS2 highlights turned on by themselves
- **THEN** the notice is shown each time until the player closes it, and never after that

#### Scenario: Turned on by hand
- **WHEN** the player turns the switch on
- **THEN** the same facts stand next to the switch, and the notice isn't shown

### Requirement: Turning it on sets up the game
When CS2 highlights turn on, openclip SHALL find CS2 in the player's Steam libraries and add one
configuration file of its own, leaving every other file in the folder unchanged.

#### Scenario: CS2 is in a second Steam library
- **WHEN** CS2 is installed in a library on another drive and CS2 highlights turn on
- **THEN** the file is added to that installation

#### Scenario: CS2 isn't found
- **WHEN** no Steam library holds CS2
- **THEN** the switch stays off and the player is told that CS2 wasn't found

#### Scenario: The folder can't be written to
- **WHEN** adding the file fails
- **THEN** the switch stays off and the player is told why

#### Scenario: It fails while turning on by itself
- **WHEN** CS2 highlights would turn on by themselves, but the file can't be added
- **THEN** they stay off, the Games page says why, and openclip tries again the next time it starts

#### Scenario: ffmpeg is missing
- **WHEN** openclip can't find ffmpeg, which cuts the highlights
- **THEN** the switch can't be turned on, and the Games page says why

#### Scenario: The file is missing or out of date at a later start
- **WHEN** openclip starts with CS2 highlights on, and its file is gone or differs from what it would write
- **THEN** openclip writes the file again

### Requirement: The player knows when the game has to be restarted
After adding or changing its file, openclip SHALL tell the player that CS2 has to be restarted if it is open,
and SHALL show in the Games page whether CS2 has reported since openclip started.

#### Scenario: No report yet
- **WHEN** the switch is on and CS2 hasn't reported since openclip started
- **THEN** the Games page says that CS2 hasn't reported yet, and to restart the game if it is open

#### Scenario: Connected
- **WHEN** a valid report has arrived and CS2 hasn't closed since
- **THEN** the Games page says that CS2 is connected

#### Scenario: CS2 was closed
- **WHEN** CS2 reported earlier and has closed
- **THEN** the Games page says that openclip is ready for the next time

#### Scenario: CS2 was removed
- **WHEN** openclip starts with CS2 highlights on and doesn't find CS2
- **THEN** the switch stays on, and the Games page says that CS2 wasn't found

### Requirement: Turning it off removes the file
When the player turns off CS2 highlights, openclip SHALL stop accepting reports and remove the file it added.

#### Scenario: Turned off
- **WHEN** the player turns the switch off
- **THEN** openclip's file is gone from CS2's folder and every other file is unchanged

#### Scenario: Turned off while CS2 is open
- **WHEN** the player turns the switch off during a match
- **THEN** openclip goes on as if CS2 had closed: it saves pending highlights, turns the recorder off if it had turned it on, and asks about Deathmatch if something is undecided

#### Scenario: The file can't be removed
- **WHEN** removing the file fails
- **THEN** detection is off all the same, and the player is told where the file is

#### Scenario: Uninstalling on Windows
- **WHEN** the player uninstalls openclip on Windows
- **THEN** openclip's file is removed from CS2's folder, and updating openclip leaves it there

### Requirement: Only this computer's game can report
openclip SHALL accept reports only from the same computer, and only those that carry the secret openclip wrote
into the file it added.

#### Scenario: A report without the secret
- **WHEN** a program on the computer sends a report with no secret or a wrong one
- **THEN** openclip rejects it, and no kill is detected

#### Scenario: A report that is too large or damaged
- **WHEN** a report is larger than 1 MB or can't be read
- **THEN** openclip rejects it and goes on accepting later reports

### Requirement: openclip works without the connection
If openclip can't listen for reports, it SHALL keep working otherwise and say so in the Games page.

#### Scenario: The address is taken
- **WHEN** another program already uses the address that openclip listens on
- **THEN** the Games page says that CS2 highlights can't run, and F8 and F9 work as usual

### Requirement: Only the player's own kills count
openclip SHALL detect a kill when the player's own match kill count rises during a live match, and SHALL detect
as many kills as the count rose by. A match is live from the end of warmup until the map is left, including breaks
and the moment the match ends.

#### Scenario: A kill
- **WHEN** the player's match kills go from 6 to 7 in a live match
- **THEN** one kill is detected

#### Scenario: Two kills in one report
- **WHEN** the player's match kills go from 6 to 8 between two reports
- **THEN** two kills are detected at the time of the second report

#### Scenario: Watching a teammate after dying
- **WHEN** reports describe another player because the player is spectating
- **THEN** no kill is detected, whatever that player's count does

#### Scenario: Back from spectating
- **WHEN** the player had 7 kills, spectates a teammate with 15, and then plays again with 7
- **THEN** no kill is detected

#### Scenario: A grenade kills after the player has died
- **WHEN** the player dies, spectates a teammate, and a grenade or fire of theirs then kills someone
- **THEN** no kill is detected, because CS2 doesn't report when it happened

#### Scenario: Warmup
- **WHEN** the count rises during warmup
- **THEN** no kill is detected

### Requirement: Kills from before openclip was listening don't count
openclip SHALL take the first count it sees in a match as the starting point, and SHALL start again from the new
count when the count falls, the map changes, or the player was spectating.

#### Scenario: openclip is started mid-match
- **WHEN** the first report of a match says 12 kills
- **THEN** no kill is detected, and a later report of 13 is one kill

#### Scenario: A new match
- **WHEN** the count goes from 20 to 0, and then to 1
- **THEN** one kill is detected

#### Scenario: Warmup kills carried into the match
- **WHEN** the count is 5 in warmup and 0 once the match is live
- **THEN** no kill is detected until the count rises above 0

### Requirement: Nothing from the game leaves the computer
openclip SHALL NOT send game reports anywhere, and SHALL NOT keep Steam IDs or player names.

#### Scenario: After a match
- **WHEN** a match with highlights ends
- **THEN** the library and the log hold no Steam ID or player name from the reports
