use crate::{
    alert, commands,
    game_reports::{self, Event, GameReports},
    hotkeys, install, journal,
    media_server::MediaServer,
    presence, saved, tray, update,
};
use openclip_core::{controller::Controller, library::Recording, shrink::Cancel};
use openclip_engine::{ObsRecorder, RecorderConfig};
use serde::Serialize;
use std::{
    cell::Cell,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::{Duration, SystemTime},
};
use tauri::{
    AppHandle, Emitter, Manager, RunEvent, UserAttentionType, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
};

pub struct AppState {
    pub controller: Arc<Controller>,
    pub media: MediaServer,
    pub games: Arc<GameReports>,
    /// Problems that last until fixed, such as a hotkey another program owns.
    pub problems: Mutex<Problems>,
    /// Stops the copy for Discord that is being made, if one is.
    pub shrinking: Mutex<Option<Arc<Cancel>>>,
    /// The file that was last put on the clipboard.
    pub copied: Mutex<Option<PathBuf>>,
    pub update: Mutex<Option<update::Update>>,
    /// How much of the update has arrived, from 0 to 1, while it is being installed.
    pub updating: Mutex<Option<f64>>,
    /// An update to put in place as openclip closes.
    pub ready: Mutex<Option<install::Ready>>,
    pub moving: Mutex<Option<Moving>>,
    /// Stops the copy that is being brought back, if one is.
    pub fetching: Mutex<Option<Arc<Cancel>>>,
    /// The window was closed during a copy for Discord, so it goes once that is done.
    pub close_later: AtomicBool,
    /// The window listens for a new hotkey.
    pub hotkeys_paused: AtomicBool,
}

/// Recordings on their way to another folder.
pub struct Moving {
    pub cancel: Arc<Cancel>,
    /// From 0 to 1.
    pub done: f64,
}

/// Lets through only as many steps as anyone can see: whole percents.
#[derive(Default)]
pub struct Steps(Cell<Option<u8>>);

impl Steps {
    pub fn is_new(&self, done: f64) -> bool {
        let step = Some((done.clamp(0.0, 1.0) * 100.0) as u8);
        self.0.replace(step) != step
    }
}

impl AppState {
    fn stop_jobs(&self) {
        if let Some(cancel) = &*self.shrinking.lock().unwrap() {
            cancel.cancel();
        }
        if let Some(moving) = &*self.moving.lock().unwrap() {
            moving.cancel.cancel();
        }
        if let Some(cancel) = &*self.fetching.lock().unwrap() {
            cancel.cancel();
        }
    }

    pub fn has_jobs(&self) -> bool {
        self.shrinking.lock().unwrap().is_some()
            || self.moving.lock().unwrap().is_some()
            || self.controller.is_exporting()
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
            commands::switch_highlights,
            commands::open_geode,
            commands::close_game_notice,
            commands::close_first_highlights,
            commands::accept_library,
            commands::keep_undecided,
            commands::delete_undecided,
            commands::would_delete,
            commands::make_room,
            commands::put_off_room,
            commands::agree_to_limit,
            commands::close_drive_warning,
            commands::rename,
            commands::set_favorite,
            commands::delete,
            commands::trim,
            commands::copy_for_discord,
            commands::cancel_discord_copy,
            commands::show_copy,
            commands::copy_file,
            commands::is_split,
            commands::show_recording,
            commands::microphones,
            commands::move_recordings,
            commands::cancel_move,
            commands::check_for_update,
            commands::open_update,
            commands::install_update,
            commands::copy_report,
            commands::turn_on_folder,
            commands::turn_off_extension,
            commands::back_up,
            commands::cancel_back_up,
            commands::pause_copies,
            commands::retry_copies,
            commands::look_up,
            commands::copies,
            commands::get_back,
            commands::cancel_get_back,
            commands::pause_hotkeys,
            commands::resume_hotkeys,
        ])
        .setup(|app| {
            // Before anything that could go wrong.
            if let Ok(dir) = app.path().app_log_dir() {
                journal::keep_in(&dir);
            }
            let data_dir = app.path().app_data_dir()?;
            let videos = app.path().video_dir().or_else(|_| app.path().home_dir())?;
            let controller = Arc::new(Controller::open(&data_dir, &videos.join("openclip"))?);
            let handle = app.handle().clone();
            let games = Arc::new(GameReports::new(
                controller.clone(),
                game_reports::steam_folders(),
                game_reports::PORT,
                move |event| game_changed(&handle, event),
            ));
            app.manage(AppState {
                media: MediaServer::start(controller.clone())?,
                controller,
                games: games.clone(),
                problems: Mutex::default(),
                shrinking: Mutex::default(),
                copied: Mutex::default(),
                update: Mutex::default(),
                updating: Mutex::default(),
                ready: Mutex::default(),
                moving: Mutex::default(),
                fetching: Mutex::default(),
                close_later: AtomicBool::default(),
                hotkeys_paused: AtomicBool::default(),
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
                // Before anything records, so that no unfinished file is among them.
                let unlisted = handle.state::<AppState>().controller.unlisted();
                let app = handle.clone();
                std::thread::spawn(move || {
                    app.state::<AppState>().controller.search_first(unlisted);
                    changed(&app);
                });
                load_engine(&handle);
                watch_recorder(&handle);
            });
            // Looking through Steam's files must not hold up the window.
            std::thread::spawn(move || games.set_up());
            update::watch(app.handle().clone());
            let handle = app.handle().clone();
            std::thread::spawn(move || watch_drive(&handle));
            let handle = app.handle().clone();
            std::thread::spawn(move || keep_copying(&handle));
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                presence::keep(|| presence::now(&handle.state::<AppState>().controller));
            });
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
                WindowEvent::Destroyed => hotkeys::resume(app),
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
                // What still waits goes on when openclip opens again.
                state.controller.stop_copies(Duration::from_secs(3));
                // Gives them a moment to clean up after themselves.
                for _ in 0..30 {
                    if !state.has_jobs() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                let recording = state.controller.is_on_by_hand();
                state.games.close();
                if let Err(e) = state.controller.stop() {
                    log::warn!("while closing: {e}");
                }
                let ready = state.ready.lock().unwrap().take();
                if let Some(ready) = ready {
                    update::finish(ready, recording);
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
        let was_on = std::env::args().any(|arg| arg == install::RECORDING);
        if was_on || controller.settings().starts_by_itself() {
            controller.start()?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        log::error!("the recorder did not start: {e}");
        // Just after the computer started, the graphics driver may not be ready yet.
        if controller.status().ready {
            controller.try_later(e.to_string());
        } else {
            state.problems.lock().unwrap().engine = Some(e.to_string());
        }
    }
    changed(app);
}

/// Starts the recorder again if it ever ends by itself, and says so. Also looks for what would
/// spoil the next clip, while there is still time to do something about it.
fn watch_recorder(app: &AppHandle) {
    let state = app.state::<AppState>();
    loop {
        // While it rests, it should be back soon after a game opens.
        let pause = Duration::from_secs(if state.controller.status().waiting { 1 } else { 5 });
        let before = SystemTime::now();
        std::thread::sleep(pause);
        if slept(before.elapsed().unwrap_or_default(), pause) {
            state.controller.woke_up();
            changed(app);
        }
        let Some(found) = state.controller.check_recorder() else {
            let checked = state.controller.check_condition();
            if checked.alarm {
                alert::sound();
            }
            if checked.changed {
                changed(app);
            }
            continue;
        };
        alert::sound();
        // If it stays off, the window keeps saying why.
        if found.running {
            state.problems.lock().unwrap().engine = None;
            let _ = app.emit("restarted", found.session.is_some());
        }
        changed(app);
    }
}

/// Whether so much more time went by than was meant to that the computer must have been asleep.
fn slept(passed: Duration, meant: Duration) -> bool {
    passed > meant + Duration::from_secs(60)
}

/// What the window has to say by itself about space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Waiting {
    /// The drive is almost full.
    drive: bool,
    /// A limit is exceeded, and the player hasn't said whether it may delete.
    room: bool,
}

/// Whether to open the window now. Once for each of them, and not while `busy` with a game. What is
/// over is forgotten, so that it can come again.
fn opens_for(now: Waiting, told: &mut Waiting, busy: bool) -> bool {
    told.drive &= now.drive;
    told.room &= now.room;
    if busy || *told == now {
        return false;
    }
    *told = now;
    true
}

/// Looks at the space on the drive and at the limits, with the recorder on or off.
fn watch_drive(app: &AppHandle) {
    let state = app.state::<AppState>();
    let controller = &state.controller;
    let (mut now, mut told) = (Waiting::default(), Waiting::default());
    let mut look = 0_u32;
    loop {
        if controller.check_drive() {
            changed(app);
        }
        let busy = is_something_fullscreen() || state.games.is_playing();
        now.drive = controller.warns_of_drive();
        // This one looks at every recording, and nothing would come of it during a game.
        look = look.wrapping_add(1);
        if !busy && look % 6 == 1 {
            now.room = controller.asks_by_itself();
        }
        if opens_for(now, &mut told, busy) {
            changed(app);
            open_window(app, false);
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.request_user_attention(Some(UserAttentionType::Informational));
            }
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Sends the clips that the player has chosen to their own storage, but never next to a game.
fn keep_copying(app: &AppHandle) {
    let state = app.state::<AppState>();
    let playing = || is_in_the_way(notifications()) || state.games.is_playing();
    loop {
        let steps = Steps::default();
        let did = state.controller.work_on_copies(&playing, &|done| {
            if steps.0.get().is_none() {
                changed(app); // the window hears which one it is
            }
            if steps.is_new(done) {
                let _ = app.emit("copying", done);
            }
        });
        if did {
            changed(app);
        } else {
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}

/// Runs an action from a hotkey, the tray or another launch, and tells the window how it went.
pub fn perform(app: &AppHandle, action: Action) {
    let app = app.clone();
    std::thread::spawn(move || {
        let result = perform_now(&app, action);
        let blind = app.state::<AppState>().controller.status().condition.blind;
        if result.is_err() || (action == Action::SaveClip && blind) {
            alert::sound(); // the player would only find out after the game
        }
        if let Err(e) = result {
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
    // The window says so itself, if the player is looking at it.
    let note = || {
        let main = app.get_webview_window("main");
        let seen = main.is_some_and(|window| saved::is_in_front(&window));
        controller.settings().saved_popup && !seen
    };
    match &result {
        Ok(Some(recording)) => {
            let _ = app.emit("saved", recording);
            if note() {
                saved::show(recording, controller.status().condition.blind);
            }
        }
        Ok(None) if action == Action::ToggleSession => {
            let room = saved::room(controller.session_room());
            let _ = app.emit("session", &room);
            if note() {
                saved::show_started(room);
            }
        }
        _ => {}
    }
    changed(app);
    result
}

/// Something happened because of a game. The window stays where it is until the game is closed.
fn game_changed(app: &AppHandle, event: Event) {
    let state = app.state::<AppState>();
    match event {
        Event::Failed(e) => {
            log::error!("the recorder did not start for the game: {e}");
            state.problems.lock().unwrap().engine = Some(e);
            alert::sound(); // the game covers the window
        }
        Event::Ask => ask_when_free(app),
        Event::Changed if state.controller.status().buffering => {
            state.problems.lock().unwrap().engine = None;
        }
        Event::Changed => {}
    }
    changed(app);
}

/// Opens the window for a question, but never over another game or film, and without taking the
/// keyboard from whatever is being typed.
fn ask_when_free(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        while is_something_fullscreen() {
            std::thread::sleep(Duration::from_secs(3));
        }
        let state = app.state::<AppState>();
        if state.games.is_playing() || !state.controller.has_something_to_show() {
            return; // it comes again after this match, or has been answered
        }
        open_window(&app, false);
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.request_user_attention(Some(UserAttentionType::Informational));
        }
    });
}

/// Whether Windows would hold back notifications now: a game, a film, a presentation or the lock
/// screen. Borderless games count too.
fn is_something_fullscreen() -> bool {
    (NOT_PRESENT..=PRESENTATION_MODE).contains(&notifications())
}

/// The same without the lock screen, where nobody is playing.
fn is_in_the_way(state: i32) -> bool {
    state > NOT_PRESENT && state <= PRESENTATION_MODE
}

const NOT_PRESENT: i32 = 1;
const PRESENTATION_MODE: i32 = 4;

/// What Windows says about showing notifications now. 0 if it says nothing, or elsewhere.
fn notifications() -> i32 {
    #[cfg(windows)]
    {
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn SHQueryUserNotificationState(state: *mut i32) -> i32;
        }
        let mut state = 0;
        // SAFETY: a documented call that writes one number.
        let ok = unsafe { SHQueryUserNotificationState(&mut state) } >= 0;
        if ok {
            state
        } else {
            0
        }
    }
    #[cfg(not(windows))]
    0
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
    open_window(app, true);
}

fn open_window(app: &AppHandle, focus: bool) {
    app.state::<AppState>().close_later.store(false, SeqCst);
    let window = match app.get_webview_window("main") {
        Some(window) => Ok(window),
        None => WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
            .title("openclip")
            .inner_size(1100.0, 720.0)
            .min_inner_size(720.0, 480.0)
            .focused(focus)
            .background_color(tauri::window::Color(0x18, 0x17, 0x15, 0xff))
            .build(),
    };
    match window {
        Ok(window) => {
            let _ = window.show();
            if focus {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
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
    fn notices_that_the_computer_slept() {
        let pause = Duration::from_secs(5);
        assert!(!slept(pause, pause) && !slept(Duration::ZERO, pause));
        assert!(!slept(Duration::from_secs(20), pause), "only busy");
        assert!(slept(Duration::from_secs(600), pause));
    }

    #[test]
    fn waits_for_the_game_and_opens_once() {
        let (none, drive) = (Waiting::default(), Waiting { drive: true, room: false });
        let both = Waiting { drive: true, room: true };
        let mut told = none;
        assert!(!opens_for(none, &mut told, false));
        assert!(!opens_for(drive, &mut told, true), "never over a game");
        assert!(!opens_for(both, &mut told, true));
        assert!(opens_for(both, &mut told, false), "one window for both");
        assert!(!opens_for(both, &mut told, false));
        assert!(!opens_for(drive, &mut told, false), "nothing new");
        assert!(!opens_for(none, &mut told, true), "over while a game is open");
        assert!(opens_for(drive, &mut told, false), "and then again");
        assert!(opens_for(both, &mut told, false));
    }

    #[test]
    fn copies_wait_for_a_game_and_not_for_the_lock_screen() {
        // Nothing known, locked, a borderless game, a game, a presentation, all clear.
        assert_eq!([0, 1, 2, 3, 4, 5].map(is_in_the_way), [false, false, true, true, true, false]);
    }

    #[test]
    fn shows_whole_percents() {
        let steps = Steps::default();
        let new = [0.0, 0.001, 0.0101, 0.5, 0.501, 1.0, 1.0].map(|done| steps.is_new(done));
        assert_eq!(new, [true, false, true, true, false, true, false]);
    }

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
