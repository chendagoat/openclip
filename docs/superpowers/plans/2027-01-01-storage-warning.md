# Storage Warning Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Warn before the recordings drive is full, and never delete at a storage limit without a stored yes.

**Architecture:** The core holds the yes for each limit and the state of the drive. A thread in the app looks at
the drive every 5 seconds and opens the window when there is something to say and no game in the way. The window
shows it from the snapshot.

**Tech Stack:** Rust 2021, Tauri 2, Svelte 5, vitest.

**Spec:** `docs/superpowers/specs/2027-01-01-storage-warning-design.md`

## Global Constraints

- The line is 10 GB by default, with 5, 10, 25 and 50 to choose. It is armed again at the line plus a fifth.
- A limit without its yes deletes nothing. An unreadable yes is none.
- The alarm at about 1 GB stays as it is.
- Texts are plain and say the effect. No AI attribution in commits.

## Review Focus

- The drive hovers around the line: one warning, not one every few seconds.
- openclip restarts while the drive is still low: no second warning after the first was read.
- A yes to one limit while both are exceeded: the other kind stays.
- The system doesn't say how much is free: no warning, and the state stays.
- A new limit can't be saved: no yes is stored and nothing is deleted.

## Tasks

### Task 1: The yes for each limit

**Files:** `crates/core/src/settings.rs`, `crates/core/src/controller.rs`

**Produces:**
- `Settings::{storage_limit_deletes, highlight_limit_deletes, room_asked}: bool`, all false by default
- `Controller::asks_for_room(&self) -> RoomAsked { storage: Deletes, highlights: Deletes }`, where
  `Deletes { count: usize, bytes: u64 }` is zero if that limit has nothing to ask
- `Controller::make_room(&self, storage: bool, highlights: bool) -> Result<()>`
- `Controller::put_off_room(&self) -> Result<()>` sets `room_asked`
- `Controller::agree_to_limit(&self, limit_gb: u32, highlights: bool) -> Result<()>` saves limit and yes together

- [ ] Tests: `a_limit_deletes_nothing_before_a_yes`, `a_yes_counts_for_one_limit_only`,
  `a_lower_limit_that_was_confirmed_deletes`, `a_limit_that_cannot_be_saved_deletes_nothing`,
  `the_window_cannot_give_the_yes`, `nobody_is_asked_about_room_while_stars_may_be_missing`
- [ ] See them fail, implement, see them pass. Existing tests of a working limit give the yes first
- [ ] Commit

### Task 2: The drive and sessions

**Files:** `crates/core/src/settings.rs`, `crates/core/src/controller.rs`

**Produces:**
- `Settings::{space_warning: bool (true), space_warning_gb: u32 (10, 1 to 1000), space_warned: bool}`
- `Controller::check_drive(&self) -> bool`, whether anything changed. `look_at_drive(Option<u64>)` is the part
  the tests call
- `Controller::drive_low(&self) -> Option<u64>`, what is free, in steps of 100 MB
- `Controller::warns_of_drive(&self) -> bool`, low and not read yet
- `Controller::close_drive_warning(&self) -> Result<()>` sets `space_warned`
- `Controller::session_room(&self) -> Option<Duration>`, until the alarm at about 1 GB

- [ ] Tests: `warns_once_when_the_drive_gets_full`, `a_restart_does_not_warn_again`,
  `the_drive_warning_can_be_turned_off`, `an_unknown_drive_changes_nothing`, `says_how_long_a_session_can_run`
- [ ] See them fail, implement, see them pass
- [ ] Commit

### Task 3: The app

**Files:** `src-tauri/src/app.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/saved.rs`

**Produces:** commands `make_room`, `put_off_room`, `agree_to_limit`, `close_drive_warning`; snapshot fields
`room`, `drive_low`, `drive_warning`; the event `session` with the seconds there is room for, or null

- [ ] `watch_drive` runs on its own thread, every 5 seconds. What opens the window is decided by
  `to_announce(now: Pending, before: &mut Pending, busy: bool) -> bool`, with the test
  `waits_for_the_game_and_opens_once`
- [ ] The note over a game says "Session started" and the room, with a test of its words
- [ ] Commit

### Task 4: The window

**Files:** `ui/src/{api,effects,format}.ts`, `ui/src/{App,Limit,SettingsPage,GamesPage,AfterGame}.svelte`, new
`ui/src/RoomQuestion.svelte` and `ui/src/DriveWarning.svelte`, `README.md`, `docs/release-notes.md`

- [ ] Tests in `effects.test.ts` and `format.test.ts`: the words of both messages, one line instead of two when
  the drive is almost empty, and `largestFirst`
- [ ] See them fail, implement, see them pass, with `npm run check` clean
- [ ] Texts that promise the oldest go first now say that openclip asks before the first time
- [ ] Commit

### Task 5: Check

- [ ] `cargo fmt --check`, clippy, all tests, and the window in a browser with made-up data
- [ ] An independent review of the branch, and fixes for what it finds
