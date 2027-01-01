//! What the window can ask for.

use crate::{
    app::{self, Action, AppState, Moving, Problems},
    hotkeys,
    update::{self, Update},
};
use openclip_core::{
    controller::{Moved, Status},
    library::Recording,
    settings::{Microphone, Settings},
    shrink::Cancel,
};
use serde::Serialize;
use std::{path::PathBuf, sync::Arc};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

type Reply<T> = Result<T, String>;

#[derive(Serialize)]
pub struct Snapshot {
    status: Status,
    problems: Problems,
    settings: Settings,
    recordings: Vec<Recording>,
    recordings_dir: PathBuf,
    total_bytes: u64,
    media_url: String,
    has_ffmpeg: bool,
    /// Hotkeys have to be set up in the desktop's own settings.
    wayland: bool,
    windows: bool,
    version: &'static str,
    /// A newer openclip, if one was found.
    update: Option<Update>,
    /// How many recordings are in another folder than the one in the settings.
    elsewhere: usize,
    /// How far along moving them is, from 0 to 1, if they are being moved.
    moving: Option<f64>,
}

#[tauri::command(async)]
pub fn snapshot(state: State<AppState>) -> Snapshot {
    let c = &state.controller;
    let recordings = c.recordings();
    let status = c.status();
    let mut problems = state.problems.lock().unwrap().clone();
    problems.engine = problems.engine.or_else(|| status.problem.clone());
    Snapshot {
        status,
        problems,
        settings: c.settings(),
        recordings_dir: c.recordings_dir(),
        total_bytes: recordings.iter().map(|r| r.size_bytes).sum(),
        recordings,
        media_url: state.media.url().to_owned(),
        has_ffmpeg: c.has_ffmpeg(),
        wayland: hotkeys::is_wayland(),
        windows: cfg!(windows),
        version: env!("CARGO_PKG_VERSION"),
        update: state.update.lock().unwrap().clone(),
        elsewhere: c.outside(&c.recordings_dir()).len(),
        moving: state.moving.lock().unwrap().as_ref().map(|m| m.done),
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
    let result = state.controller.change_settings(changes);
    if result.is_ok() && state.controller.status().buffering {
        state.problems.lock().unwrap().engine = None;
    }
    hotkeys::register(&app);
    app::changed(&app);
    result.map_err(|e| e.to_string())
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
pub fn trim(app: AppHandle, id: u64, start_ms: u64, end_ms: u64) -> Reply<Recording> {
    edit(&app, |s| s.controller.trim(id, start_ms, end_ms))
}

#[derive(Serialize)]
pub struct DiscordCopy {
    size_bytes: u64,
    /// Whether it can be pasted right away.
    on_clipboard: bool,
}

/// Makes a copy that Discord takes and puts it on the clipboard. Sends "shrinking" with how far
/// along it is, from 0 to 1.
#[tauri::command(async)]
pub fn copy_for_discord(app: AppHandle, id: u64, start_ms: u64, end_ms: u64) -> Reply<DiscordCopy> {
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
    let result = state.controller.copy_for_discord(id, (start_ms, end_ms), &cancel, |done| {
        let _ = app.emit("shrinking", done);
    });
    *state.shrinking.lock().unwrap() = None;
    let copied = offer_copy(&state, result);
    app::finish_closing(&app);
    copied
}

fn offer_copy(state: &AppState, result: openclip_core::Result<PathBuf>) -> Reply<DiscordCopy> {
    let path = result.map_err(|e| {
        log::warn!("no copy for Discord: {e}");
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
    *state.discord_copy.lock().unwrap() = Some(path);
    Ok(DiscordCopy { size_bytes, on_clipboard })
}

fn put_on_clipboard(path: &PathBuf) -> Result<(), arboard::Error> {
    let mut clipboard = arboard::Clipboard::new()?;
    clipboard.set().file_list(&[path])?;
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
pub fn show_discord_copy(app: AppHandle) -> Reply<()> {
    let path = app.state::<AppState>().discord_copy.lock().unwrap().clone();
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

/// While the window listens for a new hotkey, the current ones must not fire.
#[tauri::command(async)]
pub fn pause_hotkeys(app: AppHandle) {
    hotkeys::unregister(&app);
}

#[tauri::command(async)]
pub fn resume_hotkeys(app: AppHandle) {
    hotkeys::register(&app);
}

fn edit<T>(app: &AppHandle, f: impl FnOnce(&AppState) -> openclip_core::Result<T>) -> Reply<T> {
    let result = f(&app.state::<AppState>()).map_err(|e| e.to_string());
    app::changed(app);
    result
}
