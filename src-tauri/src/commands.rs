//! What the window can ask for.

use crate::{
    app::{self, Action, AppState, Moving, Problems},
    game_reports::Connection,
    hotkeys, journal, presence,
    update::{self, Update},
};
use openclip_core::{
    controller::{
        keep_outside, ExtensionStatus, LookUp, Marked, Moved, RoomAsked, Status, StoredCopy,
    },
    games::Game,
    library::Recording,
    media::Levels,
    settings::{Microphone, Settings},
    shrink::Cancel,
};
use serde::Serialize;
use std::{path::PathBuf, sync::Arc};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

type Reply<T> = Result<T, String>;

#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    recording: Recording,
    highlight: bool,
    /// What is known about its copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    copy: Option<Marked>,
}

#[derive(Default, Serialize)]
pub struct Amount {
    count: usize,
    bytes: u64,
}

#[derive(Serialize)]
pub struct Snapshot {
    status: Status,
    problems: Problems,
    settings: Settings,
    /// Without the ones that wait for an answer.
    recordings: Vec<Listed>,
    recordings_dir: PathBuf,
    /// What counts towards the storage limit, which highlights don't.
    total_bytes: u64,
    /// The same for the highlights' own limit, with those that wait for an answer.
    highlight_bytes: u64,
    undecided: Amount,
    /// Favorites may have lost their star, and nothing is deleted until the player has read that.
    library_damaged: bool,
    /// Videos may still be missing from the library, because openclip just started.
    searching: bool,
    /// What each limit would delete, if it may not yet.
    room: RoomAsked,
    /// What is free on the drive, if that is little, and whether the player still has to be told.
    drive_low: Option<u64>,
    drive_warning: bool,
    /// The games that openclip knows and that run on this system.
    games: Vec<Connection>,
    extension: ExtensionStatus,
    media_url: String,
    /// The same for thumbnails.
    thumbnails_url: String,
    has_ffmpeg: bool,
    /// Hotkeys have to be set up in the desktop's own settings.
    wayland: bool,
    windows: bool,
    version: &'static str,
    /// A newer openclip, if one was found.
    update: Option<Update>,
    /// How much of it has arrived, from 0 to 1, while it is being installed.
    updating: Option<f64>,
    /// How many recordings are in another folder than the one in the settings.
    elsewhere: usize,
    /// How far along moving them is, from 0 to 1, if they are being moved.
    moving: Option<f64>,
    /// Whether openclip can show itself on Discord.
    discord: bool,
}

#[tauri::command(async)]
pub fn snapshot(state: State<AppState>) -> Snapshot {
    let c = &state.controller;
    let (mut recordings, mut undecided) = (Vec::new(), Amount::default());
    let (mut total_bytes, mut highlight_bytes) = (0, 0);
    let all = c.recordings();
    let room = c.asks_for_room_in(&all);
    let mut marks = c.copy_marks(&all);
    let mut elsewhere = all.clone();
    keep_outside(&mut elsewhere, &c.recordings_dir());
    for recording in all {
        let highlight = recording.is_highlight();
        *(if highlight { &mut highlight_bytes } else { &mut total_bytes }) += recording.size_bytes;
        if recording.undecided {
            undecided.count += 1;
            undecided.bytes += recording.size_bytes;
        } else {
            let copy = marks.remove(&recording.id);
            recordings.push(Listed { recording, highlight, copy });
        }
    }
    let status = c.status();
    let mut problems = state.problems.lock().unwrap().clone();
    problems.engine = problems.engine.or_else(|| status.problem.clone());
    Snapshot {
        status,
        problems,
        // The secret is between openclip and the game.
        settings: Settings { cs2_secret: None, ..c.shown_settings() },
        recordings_dir: c.recordings_dir(),
        total_bytes,
        highlight_bytes,
        undecided,
        library_damaged: c.library_damaged(),
        searching: c.is_searching(),
        room,
        drive_low: c.drive_low(),
        drive_warning: c.warns_of_drive(),
        games: state.games.connections(),
        recordings,
        extension: c.extension_status(),
        media_url: state.media.url().to_owned(),
        thumbnails_url: state.media.thumbnails_url().to_owned(),
        has_ffmpeg: c.has_ffmpeg(),
        wayland: hotkeys::is_wayland(),
        windows: cfg!(windows),
        version: env!("CARGO_PKG_VERSION"),
        update: state.update.lock().unwrap().clone(),
        updating: *state.updating.lock().unwrap(),
        elsewhere: elsewhere.len(),
        moving: state.moving.lock().unwrap().as_ref().map(|m| m.done),
        discord: presence::is_possible(),
    }
}

#[tauri::command(async)]
pub fn save_clip(app: AppHandle) -> Reply<()> {
    act(&app, Action::SaveClip)
}

#[tauri::command(async)]
pub fn toggle_session(app: AppHandle) -> Reply<()> {
    act(&app, Action::ToggleSession)
}

#[tauri::command(async)]
pub fn toggle_recorder(app: AppHandle) -> Reply<()> {
    act(&app, Action::ToggleRecorder)
}

fn act(app: &AppHandle, action: Action) -> Reply<()> {
    app::perform_now(app, action).map(drop).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn change_settings(
    app: AppHandle,
    changes: serde_json::Map<String, serde_json::Value>,
) -> Reply<()> {
    let state = app.state::<AppState>();
    // The window heard the new one, and is done listening.
    let chose_hotkey = ["clip_hotkey", "session_hotkey"].iter().any(|&k| changes.contains_key(k));
    let result = state.controller.change_settings(changes);
    if result.is_ok() && state.controller.status().buffering {
        state.problems.lock().unwrap().engine = None;
    }
    if chose_hotkey {
        hotkeys::resume(&app);
    }
    app::changed(&app);
    result.map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn switch_highlights(app: AppHandle, game: Game, on: bool) -> Reply<()> {
    let result = app.state::<AppState>().games.switch(game, on);
    app::changed(&app);
    result
}

/// Where the mod loader for Geometry Dash comes from. The window can't name a page of its own.
#[tauri::command(async)]
pub fn open_geode(app: AppHandle) -> Reply<()> {
    app.opener().open_url("https://geode-sdk.org/install", None::<&str>).map_err(|e| e.to_string())
}

/// The player has read that kills are saved and that the recorder turns on with the game.
#[tauri::command(async)]
pub fn close_game_notice(app: AppHandle) -> Reply<()> {
    edit(&app, |s| s.controller.set_cs2_told())
}

/// The player has seen their first highlights.
#[tauri::command(async)]
pub fn close_first_highlights(app: AppHandle) -> Reply<()> {
    edit(&app, |s| s.controller.set_cs2_shown())
}

/// The player has read that the library was damaged.
#[tauri::command(async)]
pub fn accept_library(app: AppHandle) -> Reply<()> {
    edit(&app, |s| s.controller.accept_library())
}

#[tauri::command(async)]
pub fn keep_undecided(app: AppHandle) -> Reply<()> {
    edit(&app, |s| s.controller.keep_undecided())
}

#[tauri::command(async)]
pub fn delete_undecided(app: AppHandle) -> Reply<()> {
    edit(&app, |s| s.controller.delete_undecided())
}

/// What a storage limit would delete right away.
#[tauri::command(async)]
pub fn would_delete(state: State<AppState>, limit_gb: u32, highlights: bool) -> Amount {
    let (count, bytes) = state.controller.would_delete(limit_gb, highlights);
    Amount { count, bytes }
}

/// The player lets one limit or both delete the oldest.
#[tauri::command(async)]
pub fn make_room(app: AppHandle, storage: bool, highlights: bool) -> Reply<()> {
    edit(&app, |s| s.controller.make_room(storage, highlights))
}

/// The player doesn't want to decide about that now.
#[tauri::command(async)]
pub fn put_off_room(app: AppHandle, storage: bool, highlights: bool) -> Reply<()> {
    edit(&app, |s| s.controller.put_off_room(storage, highlights))
}

/// Sets a limit after the player was shown what it deletes.
#[tauri::command(async)]
pub fn agree_to_limit(app: AppHandle, limit_gb: u32, highlights: bool) -> Reply<()> {
    edit(&app, |s| s.controller.agree_to_limit(limit_gb, highlights))
}

/// The player has read that the drive is almost full.
#[tauri::command(async)]
pub fn close_drive_warning(app: AppHandle) -> Reply<()> {
    edit(&app, |s| s.controller.close_drive_warning())
}

#[tauri::command(async)]
pub fn rename(app: AppHandle, id: u64, title: String) -> Reply<()> {
    edit(&app, |s| s.controller.rename(id, &title))
}

#[tauri::command(async)]
pub fn set_favorite(app: AppHandle, id: u64, favorite: bool) -> Reply<()> {
    edit(&app, |s| s.controller.set_favorite(id, favorite))
}

#[tauri::command(async)]
pub fn delete(app: AppHandle, id: u64) -> Reply<()> {
    edit(&app, |s| s.controller.delete(id))
}

#[tauri::command(async)]
pub fn trim(
    app: AppHandle,
    id: u64,
    start_ms: u64,
    end_ms: u64,
    levels: Levels,
) -> Reply<Recording> {
    edit(&app, |s| s.controller.trim(id, (start_ms, end_ms), levels))
}

#[derive(Serialize)]
pub struct Copied {
    size_bytes: u64,
    /// Whether it can be pasted right away.
    on_clipboard: bool,
}

/// Makes a copy that Discord takes and puts it on the clipboard. Sends "shrinking" with how far
/// along it is, from 0 to 1.
#[tauri::command(async)]
pub fn copy_for_discord(
    app: AppHandle,
    id: u64,
    start_ms: u64,
    end_ms: u64,
    levels: Levels,
) -> Reply<Copied> {
    let state = app.state::<AppState>();
    let cancel = Arc::new(Cancel::default());
    {
        // Both stay locked, so a move can't begin in between.
        let moving = state.moving.lock().unwrap();
        let mut running = state.shrinking.lock().unwrap();
        if moving.is_some() {
            return Err("your videos are still being moved".into());
        }
        if running.is_some() {
            return Err("another copy is still being made".into());
        }
        *running = Some(cancel.clone());
    }
    let result =
        state.controller.copy_for_discord(id, (start_ms, end_ms), levels, &cancel, |done| {
            let _ = app.emit("shrinking", done);
        });
    *state.shrinking.lock().unwrap() = None;
    let copied = offer_copy(&state, result);
    app::finish_closing(&app);
    copied
}

/// Puts a file of this part, in full quality, on the clipboard.
#[tauri::command(async)]
pub fn copy_file(
    state: State<AppState>,
    id: u64,
    start_ms: u64,
    end_ms: u64,
    levels: Levels,
) -> Reply<Copied> {
    offer_copy(&state, state.controller.copy_file(id, (start_ms, end_ms), levels))
}

/// Whether the game and the microphone can be changed apart from each other.
#[tauri::command(async)]
pub fn is_split(state: State<AppState>, id: u64) -> Reply<bool> {
    state.controller.is_split(id).map_err(|e| e.to_string())
}

fn offer_copy(state: &AppState, result: openclip_core::Result<PathBuf>) -> Reply<Copied> {
    let path = result.map_err(|e| {
        log::warn!("nothing to paste: {e}");
        e.to_string()
    })?;
    let size_bytes = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
    let on_clipboard = match put_on_clipboard(&path) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("could not put the copy on the clipboard: {e}");
            false
        }
    };
    *state.copied.lock().unwrap() = Some(path);
    Ok(Copied { size_bytes, on_clipboard })
}

fn put_on_clipboard(path: &PathBuf) -> Result<(), arboard::Error> {
    with_clipboard(|clipboard| clipboard.set().file_list(&[path]))
}

fn with_clipboard(
    put: impl FnOnce(&mut arboard::Clipboard) -> Result<(), arboard::Error>,
) -> Result<(), arboard::Error> {
    let mut clipboard = arboard::Clipboard::new()?;
    put(&mut clipboard)?;
    // On Linux what's on the clipboard is gone once the program lets go of it.
    #[cfg(target_os = "linux")]
    {
        static HELD: std::sync::Mutex<Option<arboard::Clipboard>> = std::sync::Mutex::new(None);
        *HELD.lock().unwrap() = Some(clipboard);
    }
    Ok(())
}

#[tauri::command(async)]
pub fn cancel_discord_copy(state: State<AppState>) {
    if let Some(cancel) = &*state.shrinking.lock().unwrap() {
        cancel.cancel();
    }
}

/// Shows the last copy in the file manager. The window can't name a file of its own.
#[tauri::command(async)]
pub fn show_copy(app: AppHandle) -> Reply<()> {
    let path = app.state::<AppState>().copied.lock().unwrap().clone();
    let path = path.ok_or("there is no copy to show")?;
    app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn show_recording(app: AppHandle, id: u64) -> Reply<()> {
    let recording = app.state::<AppState>().controller.recording(id).map_err(|e| e.to_string())?;
    app.opener().reveal_item_in_dir(recording.path).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn microphones(state: State<AppState>) -> Reply<Vec<Microphone>> {
    state.controller.microphones().map_err(|e| e.to_string())
}

/// Moves the recordings to `folder` and records there from now on. Sends "moving" with how far
/// along it is, from 0 to 1. It carries on if the window is closed.
#[tauri::command(async)]
pub fn move_recordings(app: AppHandle, folder: PathBuf) -> Reply<Moved> {
    let state = app.state::<AppState>();
    let cancel = Arc::new(Cancel::default());
    {
        let mut moving = state.moving.lock().unwrap();
        if state.shrinking.lock().unwrap().is_some() {
            return Err("a copy for Discord is still being made".into());
        }
        if moving.is_some() {
            return Err("your videos are already being moved".into());
        }
        *moving = Some(Moving { cancel: cancel.clone(), done: 0.0 });
    }
    app::changed(&app);
    let result = state.controller.move_recordings(&folder, &cancel, |done| {
        if done == 0.0 {
            app::changed(&app); // the recordings folder is the new one from here on
        }
        // Whole percents are all anyone can see.
        let moved_on = match &mut *state.moving.lock().unwrap() {
            Some(m) if done - m.done >= 0.01 || done >= 1.0 => {
                m.done = done;
                true
            }
            _ => false,
        };
        if moved_on {
            let _ = app.emit("moving", done);
        }
    });
    *state.moving.lock().unwrap() = None;
    app::changed(&app);
    result.map_err(|e| {
        log::warn!("could not move the recordings: {e}");
        e.to_string()
    })
}

#[tauri::command(async)]
pub fn cancel_move(state: State<AppState>) {
    if let Some(moving) = &*state.moving.lock().unwrap() {
        moving.cancel.cancel();
    }
}

/// Keeps copies in a folder from now on. The window says beforehand that no limit deletes then.
#[tauri::command(async)]
pub fn turn_on_folder(app: AppHandle, folder: PathBuf) -> Reply<()> {
    edit(&app, |s| s.controller.turn_on_folder(&folder))
}

#[tauri::command(async)]
pub fn turn_off_extension(app: AppHandle) -> Reply<()> {
    edit(&app, |s| s.controller.turn_off_extension())
}

#[tauri::command(async)]
pub fn back_up(app: AppHandle, ids: Vec<u64>) -> Reply<usize> {
    edit(&app, |s| s.controller.back_up(&ids))
}

#[tauri::command(async)]
pub fn cancel_back_up(app: AppHandle, id: Option<u64>) -> Reply<()> {
    edit(&app, |s| s.controller.cancel_back_up(id))
}

#[tauri::command(async)]
pub fn pause_copies(app: AppHandle, paused: bool) {
    app.state::<AppState>().controller.pause_copies(paused);
    app::changed(&app);
}

#[tauri::command(async)]
pub fn retry_copies(state: State<AppState>) {
    state.controller.retry_copies();
}

/// Whether a whole copy is there right now. Takes a few seconds at most.
#[tauri::command(async)]
pub fn look_up(app: AppHandle, id: u64) -> LookUp {
    let found = app.state::<AppState>().controller.look_up(id);
    app::changed(&app);
    found
}

#[tauri::command(async)]
pub fn copies(state: State<AppState>) -> Reply<Vec<StoredCopy>> {
    state.controller.copies().map_err(|e| e.to_string())
}

/// Puts a copy back among the recordings. Sends "fetching" with how far along it is, from 0 to 1.
#[tauri::command(async)]
pub fn get_back(app: AppHandle, id: String) -> Reply<Recording> {
    let state = app.state::<AppState>();
    let cancel = Arc::new(Cancel::default());
    {
        let mut fetching = state.fetching.lock().unwrap();
        if fetching.is_some() {
            return Err("another clip is still on its way back".into());
        }
        *fetching = Some(cancel.clone());
    }
    let whole = app::Steps::default();
    let result = state.controller.get_back(&id, &cancel, &|done| {
        if whole.is_new(done) {
            let _ = app.emit("fetching", done);
        }
    });
    *state.fetching.lock().unwrap() = None;
    app::changed(&app);
    result.map_err(|e| {
        log::warn!("a copy could not be brought back: {e}");
        e.to_string()
    })
}

#[tauri::command(async)]
pub fn cancel_get_back(state: State<AppState>) {
    if let Some(cancel) = &*state.fetching.lock().unwrap() {
        cancel.cancel();
    }
}

/// Returns whether there is a newer version.
#[tauri::command(async)]
pub fn check_for_update(app: AppHandle) -> Reply<bool> {
    update::check(&app).map_err(|e| {
        log::warn!("checking for updates: {e}");
        "openclip couldn't reach GitHub".to_owned()
    })
}

#[tauri::command(async)]
pub fn open_update(app: AppHandle) -> Reply<()> {
    let update = app.state::<AppState>().update.lock().unwrap().clone();
    let url = update.ok_or("there is no update")?.url;
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// Installs the newer version and opens it. If that works, openclip closes.
#[tauri::command(async)]
pub fn install_update(app: AppHandle) -> Reply<()> {
    update::install(&app)
}

/// Puts what openclip noted about itself on the clipboard, for the player to send to someone.
#[tauri::command(async)]
pub fn copy_report(state: State<AppState>) -> Reply<()> {
    let c = &state.controller;
    let report = journal::report(&c.status(), &c.settings(), &c.recordings(), c.library_damaged());
    with_clipboard(|clipboard| clipboard.set_text(report)).map_err(|e| {
        log::warn!("could not copy the report: {e}");
        "nothing could be copied".to_owned()
    })
}

/// While the window listens for a new hotkey, the current ones must not fire.
#[tauri::command(async)]
pub fn pause_hotkeys(app: AppHandle) {
    hotkeys::pause(&app);
}

#[tauri::command(async)]
pub fn resume_hotkeys(app: AppHandle) {
    hotkeys::resume(&app);
}

fn edit<T>(app: &AppHandle, f: impl FnOnce(&AppState) -> openclip_core::Result<T>) -> Reply<T> {
    let result = f(&app.state::<AppState>()).map_err(|e| e.to_string());
    app::changed(app);
    result
}
