//! Everything openclip does that needs neither OBS nor a window.

pub mod cloud;
pub mod controller;
pub mod cs2;
pub mod games;
pub mod geometry_dash;
pub mod highlights;
pub mod library;
pub mod media;
mod moving;
pub mod names;
pub mod settings;
pub mod shrink;
pub mod steam;

mod stops;
mod store;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("could not write data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("that recording is no longer in the library")]
    NotFound,
    #[error("the end of the trim must come after its start")]
    BadTrim,
    #[error("ffmpeg was not found, so openclip can't trim clips or make thumbnails")]
    NoFfmpeg,
    #[error("ffmpeg failed: {0}")]
    Ffmpeg(String),
    #[error("that's too long to fit; cut it shorter first")]
    TooLong,
    #[error("nothing could be written to the recordings folder; is the drive full?")]
    Empty,
    #[error("the recordings drive is full: a clip takes about {needed} MB and {free} MB is left")]
    Full { needed: u64, free: u64 },
    #[error("openclip is still saving or moving videos; try again in a moment")]
    Busy,
    #[error("openclip is still finding your videos; try again in a moment")]
    Searching,
    #[error("that folder isn't there now; is its drive plugged in?")]
    NoStorage,
    #[error("the copy didn't come out whole")]
    NotWhole,
    #[error("there isn't enough space: {needed} MB has to be free, and {free} MB is")]
    NoRoom { needed: u64, free: u64 },
    #[error("your recordings are in that folder, so copies can't go there too; pick another one")]
    SameFolder,
    #[error("no extension is turned on")]
    NoExtension,
    #[error("a newer openclip has set up your copies; get the newest version to go on")]
    NewerRecord,
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Recorder(Box<dyn std::error::Error + Send + Sync>),
    #[error("there's no game to record yet; fullscreen games are found by themselves")]
    NoGame,
    #[error("the recorder is still starting")]
    NotReady,
}

pub type Result<T> = std::result::Result<T, Error>;
