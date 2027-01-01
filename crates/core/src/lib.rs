//! Everything openclip does that needs neither OBS nor a window.

pub mod controller;
pub mod cs2;
pub mod games;
pub mod geometry_dash;
pub mod highlights;
pub mod library;
pub mod media;
mod moving;
pub mod settings;
pub mod shrink;
pub mod steam;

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
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Recorder(Box<dyn std::error::Error + Send + Sync>),
    #[error("the recorder is still starting")]
    NotReady,
}

pub type Result<T> = std::result::Result<T, Error>;
