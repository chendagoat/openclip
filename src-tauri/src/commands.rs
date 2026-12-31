//! What the window can ask for.

use crate::{
    app::{self, Action, AppState, Problems},
    hotkeys,
};
use openclip_core::{controller::Status, library::Recording, settings::Settings};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State};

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
}

#[tauri::command(async)]
pub fn snapshot(state: State<AppState>) -> Snapshot {
    let c = &state.controller;
    Snapshot {
        status: c.status(),
        problems: state.problems.lock().unwrap().clone(),
        settings: c.settings(),
        recordings: c.recordings(),
        recordings_dir: c.recordings_dir(),
        total_bytes: c.total_bytes(),
        media_url: state.media.url().to_owned(),
        has_ffmpeg: c.has_ffmpeg(),
        wayland: hotkeys::is_wayland(),
        windows: cfg!(windows),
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
pub fn update_settings(app: AppHandle, settings: Settings) -> Reply<()> {
    let result = app.state::<AppState>().controller.update_settings(settings);
    hotkeys::register(&app);
    app::changed(&app);
    result.map(drop).map_err(|e| e.to_string())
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
