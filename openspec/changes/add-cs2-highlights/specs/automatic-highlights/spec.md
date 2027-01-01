# Spec Delta

## Purpose

Turns detected kills into clips from the replay buffer without a key press, and keeps those clips apart from the
recordings the player chose to make.

## ADDED Requirements

### Requirement: Every kill is saved
While the recorder is on, openclip SHALL save a highlight that covers every detected kill, from 5 seconds before
it to 4 seconds after it.

#### Scenario: One kill
- **WHEN** the player makes one kill and no other within 9 seconds
- **THEN** one highlight is saved that holds the 5 seconds before the kill and the 4 seconds after it

#### Scenario: The recorder is off
- **WHEN** a kill is detected while the recorder is off
- **THEN** nothing is saved and no error is shown

#### Scenario: A kill right after the recorder started
- **WHEN** a kill is detected 2 seconds after the recorder started
- **THEN** the highlight starts where the recording does

#### Scenario: The recorder is turned off just after a kill
- **WHEN** the player turns the recorder off or quits openclip before the highlight is saved
- **THEN** openclip first saves what it has of the highlight

### Requirement: Kills close together share a highlight
Kills whose highlights would overlap SHALL be saved as one highlight, from 5 seconds before the first kill to 4
seconds after the last. Such a group of kills is called a play.

#### Scenario: Three quick kills
- **WHEN** the player makes kills at 0, 3 and 8 seconds
- **THEN** one highlight is saved that is about 17 seconds long

#### Scenario: Kills further apart
- **WHEN** the player makes kills at 0 and 20 seconds
- **THEN** two highlights are saved

### Requirement: Long plays are split
When a play gets too long for the replay buffer, openclip SHALL save what it has before its beginning is lost, and
continue in a new highlight.

#### Scenario: A play longer than the buffer
- **WHEN** the clip length is 30 seconds and the player makes a kill every 5 seconds for 50 seconds
- **THEN** several highlights are saved, and every kill is in at least one of them

#### Scenario: The shortest clip length
- **WHEN** the clip length is 15 seconds and the player makes one kill
- **THEN** the highlight still holds the 5 seconds before the kill and the 4 seconds after it

### Requirement: Cuts are exact without re-encoding
Highlights SHALL be cut without re-encoding, and SHALL NOT start later or end earlier than asked because of it.

#### Scenario: The cut falls between two keyframes
- **WHEN** the start of a highlight isn't on a keyframe
- **THEN** the file holds what comes after the keyframe before it, and playing it begins at the asked moment

### Requirement: The player's own clips come first
Saving highlights SHALL NOT make a clip or session that the player asks for fail.

#### Scenario: F8 during a play
- **WHEN** the player presses F8 while a play is going on
- **THEN** their clip is saved as usual, and the highlight is saved as well

#### Scenario: F8 while a highlight is being saved
- **WHEN** the player presses F8 at the moment openclip saves a highlight
- **THEN** both are saved. The player's clip ends when the highlight's file is written and begins later by the same time, and never waits for the cutting

#### Scenario: During a session
- **WHEN** a kill is detected while a session is being recorded
- **THEN** the highlight is saved and the session goes on without a gap

### Requirement: A failed highlight is not an interruption
If a highlight can't be saved, openclip SHALL note it in the log, leave no partial file behind, and go on with the
next one. It SHALL NOT interrupt the game with an error, and SHALL show the last failure in the Games page until a
highlight is saved again.

#### Scenario: One save fails
- **WHEN** cutting a highlight fails
- **THEN** no partial or uncut file is left, and the next kill is saved as usual

#### Scenario: The drive is full
- **WHEN** several highlights in a row can't be saved
- **THEN** the game isn't interrupted, and the Games page says why the last one failed

#### Scenario: openclip is closed while it cuts
- **WHEN** the player quits openclip while a highlight is being cut
- **THEN** openclip closes after the highlight is saved

### Requirement: Highlights can be told apart
The library SHALL show highlights among the clips, marked as highlights, with a title that says how many kills they
hold and on which map.

#### Scenario: A double kill on Mirage
- **WHEN** a highlight with two kills on `de_mirage` is saved
- **THEN** its title is "2 kills on Mirage" and it carries the highlight mark

#### Scenario: Renaming and trimming
- **WHEN** the player renames a highlight, or saves a trim of it
- **THEN** the renamed one stays a highlight, and the trim is an ordinary clip

#### Scenario: The library list is lost
- **WHEN** the library file is damaged and openclip finds its recordings again in their folder
- **THEN** highlights are still marked as highlights, though their titles are the file names, and undecided ones appear as kept

### Requirement: Deathmatch kills wait for an answer
Highlights from Deathmatch SHALL be saved like others, but SHALL NOT appear in the library until the player chooses
to keep them.

#### Scenario: During Deathmatch
- **WHEN** the player makes kills in Deathmatch
- **THEN** they are saved to disk, and the library doesn't show them

#### Scenario: Other modes in the same evening
- **WHEN** the player plays Deathmatch and then a competitive match
- **THEN** only the highlights from Deathmatch wait for an answer

### Requirement: The first highlights are shown once
When CS2 closes for the first time with highlights saved, openclip SHALL show the player, once, that it saved them and
where they are. It SHALL do that under the same conditions as the question about Deathmatch, and in the same dialog if
that question is due too.

#### Scenario: The first game with kills
- **WHEN** CS2 closes and highlights were saved for the first time
- **THEN** the window opens and shows how many there are, with up to three of them to watch

#### Scenario: Never again
- **WHEN** the player closes that dialog in any way
- **THEN** it doesn't come back, after later games or later starts

#### Scenario: A first game without kills
- **WHEN** CS2 closes and there are no highlights
- **THEN** nothing is shown, and the first game with kills still counts as the first

### Requirement: openclip asks about Deathmatch when the game closes
When CS2 closes and Deathmatch highlights are undecided, openclip SHALL open its window and ask whether to keep them,
saying how many there are and how much space they take. It SHALL NOT ask while CS2 is open,
nor open its window over another fullscreen program.

#### Scenario: Another game is open by then
- **WHEN** CS2 closes and another game fills the screen
- **THEN** the window opens only after that game no longer does, and doesn't take the keyboard

#### Scenario: Keep
- **WHEN** the player chooses to keep them
- **THEN** all of them appear in the library as highlights

#### Scenario: Delete
- **WHEN** the player chooses to delete them
- **THEN** their files are deleted

#### Scenario: No answer
- **WHEN** the player closes the window without answering
- **THEN** nothing is deleted, and openclip asks again the next time its window opens

#### Scenario: The window is opened during a match
- **WHEN** the player opens the window during Deathmatch
- **THEN** openclip doesn't ask yet

#### Scenario: No Deathmatch
- **WHEN** CS2 closes, no Deathmatch highlights are undecided, and the first highlights were shown before
- **THEN** openclip doesn't open its window or ask anything

#### Scenario: Undecided highlights and the limit
- **WHEN** highlights go over their storage limit while some are undecided
- **THEN** undecided ones are deleted first, oldest first, and others only if that isn't enough

#### Scenario: Moving the videos
- **WHEN** the player moves their videos to another folder while some highlights are undecided
- **THEN** those move too, and still wait for an answer

### Requirement: Games have a page of their own
The window SHALL have a Games page, listed above Settings. It SHALL show a tile with the name, state and switch of each
game that openclip makes highlights of. Below the tiles it SHALL hold the settings of the chosen game, and apart from
those the ones that all games share, such as the storage limit for highlights.

#### Scenario: Opening the page
- **WHEN** the player chooses Games in the sidebar
- **THEN** a tile for CS2 shows whether highlights are on and how the connection is, with its settings below

#### Scenario: More than one game
- **WHEN** openclip knows several games and the player chooses a tile
- **THEN** that game's settings replace the other's, and the shared ones stay

### Requirement: Saving is quiet
While a game is running, openclip SHALL NOT bring its window forward or play a sound because of a highlight.

#### Scenario: The window is open on a second screen
- **WHEN** a highlight is saved while the window is open
- **THEN** it appears in the library, without the message that F8 shows

### Requirement: Highlights have their own storage limit
Highlights SHALL have a storage limit of their own, 10 GB unless the player changes it. Going over it SHALL delete
the oldest highlights that aren't favorites, undecided ones first, and never the newest highlight.

#### Scenario: Highlights reach their limit
- **WHEN** a new highlight brings the highlights over their limit
- **THEN** the oldest ones that aren't favorites are deleted, and no clip or session is

#### Scenario: No limit
- **WHEN** the player chooses no limit for highlights
- **THEN** no highlight is ever deleted to make room

#### Scenario: A smaller limit would delete something
- **WHEN** the player chooses a limit smaller than what the highlights take
- **THEN** openclip says how many would be deleted and asks first

### Requirement: The existing limit leaves highlights alone
The existing storage limit SHALL count only the clips and sessions that the player made, and SHALL never delete a
highlight.

#### Scenario: Clips and sessions reach their limit
- **WHEN** a new session brings the player's recordings over their limit
- **THEN** the oldest clips and sessions that aren't favorites are deleted, and no highlight is

#### Scenario: The newest of each kind is safe
- **WHEN** the player's newest clip is older than several highlights
- **THEN** saving a highlight never deletes that clip

### Requirement: Earlier libraries and settings still work
openclip SHALL load the library and settings of version 0.1.0 without losing anything.

#### Scenario: Updating
- **WHEN** openclip is updated from 0.1.0
- **THEN** every recording, title and favorite is still there, none is marked as a highlight, and the recorder's own settings are unchanged
