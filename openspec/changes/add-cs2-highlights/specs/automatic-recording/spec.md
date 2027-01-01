# Spec Delta

## Purpose

Runs the recorder while CS2 is open, so highlights don't depend on the player remembering to turn it
on, without recording anything the player hasn't been told about.

## ADDED Requirements

### Requirement: The recorder turns on with the game
While CS2 highlights are on, openclip SHALL turn the recorder on when CS2 starts reporting.

#### Scenario: The recorder is off
- **WHEN** CS2 opens and sends its first report while the recorder is off
- **THEN** the recorder turns on, with the same settings as if the player had done it

#### Scenario: The recorder is already on
- **WHEN** CS2 opens while the recorder is on
- **THEN** it goes on recording without a gap

#### Scenario: CS2 was open first
- **WHEN** CS2 already reports while openclip is still loading
- **THEN** the recorder turns on as soon as openclip has loaded

#### Scenario: The recorder can't start
- **WHEN** turning the recorder on fails
- **THEN** openclip says why in its window, as it does when the player turns it on, and tries again only when CS2 is next opened

### Requirement: The recorder never starts for a game before the player is told
openclip SHALL NOT turn the recorder on for a game until the player has closed the notice that says so, or has turned
on CS2 highlights by hand.

#### Scenario: openclip started hidden
- **WHEN** openclip has only run hidden since it turned CS2 highlights on, and CS2 opens
- **THEN** the recorder stays off

#### Scenario: The notice is closed while CS2 is open
- **WHEN** the player closes the notice while CS2 is open
- **THEN** the recorder turns on then

### Requirement: The recorder turns off with the game
openclip SHALL turn the recorder off when CS2 closes, if openclip turned it on. CS2 counts as closed when no report
has come for 60 seconds.

#### Scenario: openclip turned it on
- **WHEN** CS2 closes, and openclip had turned the recorder on for it
- **THEN** pending highlights are saved and the recorder turns off

#### Scenario: The player turned it on
- **WHEN** CS2 closes, and the recorder was on before CS2 opened
- **THEN** the recorder stays on

#### Scenario: A session is being recorded
- **WHEN** CS2 closes while a session is being recorded
- **THEN** the session goes on, and the recorder turns off when it ends if openclip had turned it on and CS2 is still closed

### Requirement: The player's choice wins
When the player turns the recorder off while CS2 is open, openclip SHALL leave it off until CS2 is closed and
opened again.

#### Scenario: Turned off mid-match
- **WHEN** the player turns the recorder off during a match, and reports keep coming
- **THEN** the recorder stays off for the rest of that run of the game

### Requirement: Recording for a game doesn't change the start setting
Turning the recorder on for a game SHALL NOT make it turn on when openclip opens.

#### Scenario: Someone who never turned the recorder on
- **WHEN** the recorder has only ever been turned on for CS2, it saved highlights and an F8 clip, and openclip is opened again without CS2
- **THEN** the recorder is off

### Requirement: No system dialog during a game
openclip SHALL NOT turn the recorder on for a game if the system would ask the player to pick a screen.

#### Scenario: Wayland without a remembered screen
- **WHEN** CS2 opens on Wayland and no screen was picked before
- **THEN** the recorder stays off, and the Games page says to turn it on once by hand
