use crate::app::{self, Action, AppState};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Wayland doesn't let programs listen for keys. There the desktop's own keyboard settings run
/// `openclip --save-clip` instead.
pub fn is_wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// Listens for the hotkeys in the settings, instead of any earlier ones.
pub fn register(app: &AppHandle) {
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

pub fn unregister(app: &AppHandle) {
    if let Err(e) = app.global_shortcut().unregister_all() {
        log::warn!("could not release the hotkeys: {e}");
    }
}
