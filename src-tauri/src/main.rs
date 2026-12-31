// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod commands;
mod hotkeys;
mod media_server;
mod tray;
mod update;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,obs=warn"))
        .init();
    app::run();
}
