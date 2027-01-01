use crate::{commands, hotkeys, media_server::MediaServer, tray, update};
use openclip_core::{controller::Controller, library::Recording, shrink::Cancel};
use openclip_engine::{ObsRecorder, RecorderConfig};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub struct AppState {
    pub controller: Arc<Controller>,
    pub media: MediaServer,
    /// Problems that last until fixed, such as a hotkey another program owns.
    pub problems: Mutex<Problems>,
    /// Stops the copy for Discord that is being made, if one is.
    pub shrinking: Mutex<Option<Arc<Cancel>>>,
    pub discord_copy: Mutex<Option<PathBuf>>,
    pub update: Mutex<Option<update::Update>>,
    pub moving: Mutex<Option<Moving>>,
    /// The window was closed during a copy for Discord, so it goes once that is done.
    pub close_later: AtomicBool,
}

/// Recordings on their way to another folder.
pub struct Moving {
    pub cancel: Arc<Cancel>,
    /// From 0 to 1.
    pub done: f64,
}

impl AppState {
    fn stop_jobs(&self) {
        if let Some(cancel) = &*self.shrinking.lock().unwrap() {
            cancel.cancel();
        }
        if let Some(moving) = &*self.moving.lock().unwrap() {
            moving.cancel.cancel();
        }
    }

    fn has_jobs(&self) -> bool {
        self.shrinking.lock().unwrap().is_some() || self.moving.lock().unwrap().is_some()
    }
}

#[derive(Default, Clone, Serialize)]
pub struct Problems {
    pub engine: Option<String>,
    pub hotkeys: Vec<String>,
    /// Both hotkeys are the same key, so it only saves clips.
    pub same_hotkeys: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    SaveClip,
    ToggleSession,
    ToggleRecorder,
}

pub fn run() {
    tauri::Builder::default()
        // Has to come first: a second launch hands its arguments over and exits.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| match action_from_args(&args) {
            Some(action) => perform(app, action),
            None => show_window(app),
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::snapshot,
            commands::save_clip,
            commands::toggle_session,
            commands::toggle_recorder,
            commands::change_settings,
            commands::rename,
            commands::set_favorite,
            commands::delete,
            commands::trim,
            commands::copy_for_discord,
            commands::cancel_discord_copy,
            commands::show_discord_copy,
            commands::show_recording,
            commands::microphones,
            commands::move_recordings,
            commands::cancel_move,
            commands::check_for_update,
            commands::open_update,
            commands::pause_hotkeys,
            commands::resume_hotkeys,
        ])
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let videos = app.path().video_dir().or_else(|_| app.path().home_dir())?;
            let controller = Arc::new(Controller::open(&data_dir, &videos.join("openclip"))?);
            app.manage(AppState {
                media: MediaServer::start(controller.clone())?,
                controller,
                problems: Mutex::default(),
                shrinking: Mutex::default(),
                discord_copy: Mutex::default(),
                update: Mutex::default(),
                moving: Mutex::default(),
                close_later: AtomicBool::default(),
            });
            if let Err(e) = tray::create(app.handle()) {
                log::warn!("no tray icon: {e}");
            }
            hotkeys::register(app.handle());
            if !std::env::args().any(|a| a == "--hidden") {
                show_window(app.handle());
            }
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                load_engine(&handle);
                watch_recorder(&handle);
            });
            update::watch(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            let app = window.app_handle();
            match event {
                // Closing the window leaves openclip recording in the tray, and frees everything
                // the window used. While it waits for a copy for Discord it is only hidden.
                WindowEvent::CloseRequested { api, .. } => {
                    let state = app.state::<AppState>();
                    let shrinking = state.shrinking.lock().unwrap();
                    if shrinking.is_some() {
                        api.prevent_close();
                        state.close_later.store(true, SeqCst);
                        let _ = window.hide();
                        if let Some(view) = app.get_webview_window("main") {
                            let _ = view.eval("document.querySelector('video')?.pause()");
                        }
                    }
                }
                // It may have paused the hotkeys to listen for a new one.
                WindowEvent::Destroyed => hotkeys::register(app),
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("openclip could not start")
        .run(|app, event| match event {
            // Clicking the Dock icon.
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { has_visible_windows: false, .. } => show_window(app),
            RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
            RunEvent::Exit => {
                let state = app.state::<AppState>();
                state.stop_jobs();
                // Gives them a moment to clean up after themselves.
                for _ in 0..30 {
                    if !state.has_jobs() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                if let Err(e) = state.controller.stop() {
                    log::warn!("while closing: {e}");
                }
            }
            _ => {}
        });
}

/// Loading OBS takes a moment, so the window doesn't wait for it.
fn load_engine(app: &AppHandle) {
    let state = app.state::<AppState>();
    let controller = &state.controller;
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let recorder = ObsRecorder::new(RecorderConfig {
            settings: controller.settings(),
            recordings_dir: controller.recordings_dir(),
            plugin_config_dir: app.path().app_data_dir()?.join("obs"),
        })?;
        controller.set_recorder(Box::new(recorder));
        if controller.settings().starts_by_itself() {
            controller.start()?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        log::error!("the recorder did not start: {e}");
        state.problems.lock().unwrap().engine = Some(e.to_string());
    }
    changed(app);
}

/// Starts the recorder again if it ever ends by itself, and says so.
fn watch_recorder(app: &AppHandle) {
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let Some(found) = app.state::<AppState>().controller.check_recorder() else { continue };
        // If it stays off, the window keeps saying why.
        if found.running {
            let _ = app.emit("restarted", found.session.is_some());
        }
        changed(app);
    }
}

/// Runs an action from a hotkey, the tray or another launch, and tells the window how it went.
pub fn perform(app: &AppHandle, action: Action) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = perform_now(&app, action) {
            log::warn!("{action:?}: {e}");
            let _ = app.emit("failed", e.to_string());
        }
    });
}

pub fn perform_now(app: &AppHandle, action: Action) -> openclip_core::Result<Option<Recording>> {
    let state = app.state::<AppState>();
    let controller = &state.controller;
    let result = match action {
        Action::SaveClip => controller.save_clip().map(Some),
        Action::ToggleSession => controller.toggle_session(),
        Action::ToggleRecorder if controller.status().buffering => controller.stop(),
        Action::ToggleRecorder => controller.start().map(|()| None),
    };
    if result.is_ok() {
        state.problems.lock().unwrap().engine = None;
    }
    if let Ok(Some(recording)) = &result {
        let _ = app.emit("saved", recording);
    }
    changed(app);
    result
}

/// Asks the window and the tray to catch up with the controller.
pub fn changed(app: &AppHandle) {
    let _ = app.emit("changed", ());
    tray::refresh(app);
}

/// Frees the window if it was closed during a copy for Discord and hasn't been opened since.
pub fn finish_closing(app: &AppHandle) {
    if app.state::<AppState>().close_later.swap(false, SeqCst) {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.destroy();
        }
    }
}

pub fn show_window(app: &AppHandle) {
    app.state::<AppState>().close_later.store(false, SeqCst);
    let window = match app.get_webview_window("main") {
        Some(window) => Ok(window),
        None => WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
            .title("openclip")
            .inner_size(1100.0, 720.0)
            .min_inner_size(720.0, 480.0)
            .background_color(tauri::window::Color(0x18, 0x17, 0x15, 0xff))
            .build(),
    };
    match window {
        Ok(window) => {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
        Err(e) => log::error!("could not open the window: {e}"),
    }
}

fn action_from_args(args: &[String]) -> Option<Action> {
    args.iter().find_map(|arg| match arg.as_str() {
        "--save-clip" => Some(Action::SaveClip),
        "--toggle-session" => Some(Action::ToggleSession),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_actions_from_a_second_launch() {
        let parse = |args: &[&str]| {
            action_from_args(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
        };
        assert_eq!(parse(&["openclip"]), None);
        assert_eq!(parse(&["openclip", "--save-clip"]), Some(Action::SaveClip));
        assert_eq!(parse(&["openclip", "--toggle-session"]), Some(Action::ToggleSession));
    }
}
