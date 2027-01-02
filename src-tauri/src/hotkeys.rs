use crate::app::{self, Action, AppState};
use std::sync::atomic::Ordering::SeqCst;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Wayland doesn't let programs listen for keys. There the desktop's own keyboard settings run
/// `openclip --save-clip` instead.
pub fn is_wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// Listens for the hotkeys in the settings, instead of any earlier ones. Not while the window
/// listens for a new one.
pub fn register(app: &AppHandle) {
    on_main_thread(app, |app| {
        if !app.state::<AppState>().hotkeys_paused.load(SeqCst) {
            register_now(app);
            app::changed(app); // the window says which ones another program has
        }
    });
}

/// Lets go of them until [`resume`].
pub fn pause(app: &AppHandle) {
    app.state::<AppState>().hotkeys_paused.store(true, SeqCst);
    on_main_thread(app, unregister);
}

pub fn resume(app: &AppHandle) {
    app.state::<AppState>().hotkeys_paused.store(false, SeqCst);
    register(app);
}

/// The plugin holds a lock while it waits for the main thread, which needs the same lock when a
/// hotkey is pressed. From another thread, the two could wait for each other forever.
fn on_main_thread(app: &AppHandle, f: fn(&AppHandle)) {
    let handle = app.clone();
    if let Err(e) = app.run_on_main_thread(move || f(&handle)) {
        log::warn!("the hotkeys stay as they are: {e}"); // openclip is closing
    }
}

fn register_now(app: &AppHandle) {
    unregister(app);
    if is_wayland() {
        return;
    }
    let state = app.state::<AppState>();
    let settings = state.controller.settings();
    let mut problems = Vec::new();
    let same = !settings.clip_hotkey.is_empty()
        && settings.clip_hotkey.eq_ignore_ascii_case(&settings.session_hotkey);
    for (keys, action) in
        [(settings.clip_hotkey, Action::SaveClip), (settings.session_hotkey, Action::ToggleSession)]
    {
        if keys.is_empty() || (same && action == Action::ToggleSession) {
            continue;
        }
        let result = app.global_shortcut().on_shortcut(keys.as_str(), move |app, _, event| {
            if event.state == ShortcutState::Pressed {
                app::perform(app, action);
            }
        });
        if let Err(e) = result {
            log::warn!("hotkey {keys}: {e}");
            problems.push(keys);
        }
    }
    let mut shown = state.problems.lock().unwrap();
    shown.hotkeys = problems;
    shown.same_hotkeys = same;
}

fn unregister(app: &AppHandle) {
    if let Err(e) = app.global_shortcut().unregister_all() {
        log::warn!("could not release the hotkeys: {e}");
    }
}
