use crate::{
    app::{self, Action, AppState},
    commands,
};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Wry,
};

struct Items {
    save: MenuItem<Wry>,
    session: MenuItem<Wry>,
    recorder: MenuItem<Wry>,
    menu: Menu<Wry>,
    update: MenuItem<Wry>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let item = |id, text| MenuItem::with_id(app, id, text, true, None::<&str>);
    let open = item("open", "Open openclip")?;
    let save = item("save", "Save clip")?;
    let session = item("session", "Record session")?;
    let recorder = item("recorder", "Turn recorder on")?;
    let update = item("update", "Get the new version")?;
    let quit = item("quit", "Quit")?;
    let line = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &line, &save, &session, &recorder, &line, &quit])?;
    let items = Items { save, session, recorder, update, menu: menu.clone() };
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("openclip")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => app::show_window(app),
            "save" => app::perform(app, Action::SaveClip),
            "session" => app::perform(app, Action::ToggleSession),
            "recorder" => app::perform(app, Action::ToggleRecorder),
            "update" => {
                if let Err(e) = commands::open_update(app.clone()) {
                    log::warn!("could not open the update: {e}");
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            let TrayIconEvent::Click { button, button_state, .. } = event else { return };
            let released = button_state == MouseButtonState::Up;
            if !cfg!(target_os = "macos") && button == MouseButton::Left && released {
                app::show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    app.manage(items);
    refresh(app);
    Ok(())
}

/// Makes the menu match what the recorder is doing.
pub fn refresh(app: &AppHandle) {
    let Some(items) = app.try_state::<Items>() else { return };
    let state = app.state::<AppState>();
    let status = state.controller.status();
    let session = if status.session { "Stop session" } else { "Record session" };
    let recorder = if status.buffering { "Turn recorder off" } else { "Turn recorder on" };
    let doing = match (&status.problem, status.buffering) {
        (Some(_), false) => "openclip can't record",
        (_, true) => "openclip is recording",
        _ => "openclip, recorder off",
    };
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(doing));
    }
    let _ = items.save.set_enabled(status.buffering);
    let _ = items.session.set_text(session);
    let _ = items.session.set_enabled(status.ready);
    let _ = items.recorder.set_text(recorder);
    let _ = items.recorder.set_enabled(status.ready);
    let update = state.update.lock().unwrap().clone();
    if let Some(update) = update {
        if items.menu.get("update").is_none() {
            let _ = items.update.set_text(format!("Get openclip {}", update.version));
            let _ = items.menu.insert(&items.update, 1);
        }
    }
}
