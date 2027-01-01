// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod alert;
mod app;
mod commands;
mod game_reports;
mod hotkeys;
mod install;
mod media_server;
mod presence;
mod saved;
mod tray;
mod update;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,obs=warn"))
        .init();
    // For the uninstaller, which can't look through Steam's folders itself.
    if std::env::args().any(|arg| arg == "--forget-games") {
        if let Err(e) = game_reports::forget_all(&game_reports::steam_folders()) {
            log::warn!("{e}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(target_os = "linux")]
    find_own_helpers();
    app::run();
}

/// OBS runs a small program to write each file, and looks for it on the PATH. The packages bring
/// their own, next to openclip.
#[cfg(target_os = "linux")]
fn find_own_helpers() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(folder) = exe.parent().filter(|f| f.join("obs-ffmpeg-mux").is_file()) else { return };
    let old = std::env::var_os("PATH").unwrap_or_default();
    let folders = std::iter::once(folder.to_owned()).chain(std::env::split_paths(&old));
    if let Ok(path) = std::env::join_paths(folders) {
        std::env::set_var("PATH", path); // nothing else is running yet
    }
}
