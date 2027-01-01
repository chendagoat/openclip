//! The only part of openclip that talks to OBS.

mod capture;
mod recorder;
mod turns;

pub use recorder::{ObsRecorder, RecorderConfig};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the recorder is off")]
    NotRunning,
    #[error("a session is already recording")]
    SessionRunning,
    #[error("no session is recording")]
    NoSession,
    #[error("OBS's {0} plugin is missing, so openclip can't record")]
    MissingPlugin(&'static str),
    #[error("no video encoder worked on this computer: {0}")]
    NoEncoder(String),
    #[error("recording engine: {0}")]
    Obs(#[from] libobs_wrapper::utils::ObsError),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
