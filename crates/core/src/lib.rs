//! Everything openclip does that needs neither OBS nor a window.

pub mod controller;
pub mod library;
pub mod media;
pub mod settings;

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
    #[error("{0}")]
    Recorder(Box<dyn std::error::Error + Send + Sync>),
    #[error("the recorder is still starting")]
    NotReady,
}

pub type Result<T> = std::result::Result<T, Error>;
