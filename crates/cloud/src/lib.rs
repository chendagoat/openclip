//! A trial of sending clips to the player's own Google Drive. openclip doesn't use it yet.
//!
//! Nothing here deletes a file on this computer, and no file ever replaces another one.

pub mod drive;
pub mod files;
pub mod sign_in;

#[cfg(test)]
mod pretend;

use std::{
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant},
};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("stopped")]
    Stopped,
    #[error("sign in again: {0}")]
    SignIn(String),
    #[error("the cloud is full")]
    Full,
    /// It makes no sense to ask again.
    #[error("the cloud refused it ({0}): {1}")]
    Refused(u16, String),
    /// It may work later.
    #[error("the cloud can't be reached: {0}")]
    Unreachable(String),
    #[error("what the cloud has isn't this file: {0}")]
    Different(&'static str),
    /// The file changed on its way. What arrived is in the cloud's trash. To be prepared again.
    #[error("the file changed while it was sent")]
    Changed,
    /// This account can't say anything about a file of another one.
    #[error("it belongs to another account")]
    OtherAccount,
    #[error(transparent)]
    File(#[from] std::io::Error),
}

/// Waits, but not for longer than it takes to notice `stop`.
pub(crate) fn wait(time: Duration, stop: &AtomicBool) -> Result<()> {
    let until = Instant::now() + time;
    loop {
        if stop.load(Relaxed) {
            return Err(Error::Stopped);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

pub(crate) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(bytes)
}

/// How long a line may be silent before it counts as dead. It's also how long stopping can take then.
/// A transfer may take hours, as long as something moves.
const SILENCE: Duration = if cfg!(test) { Duration::from_secs(1) } else { Duration::from_secs(20) };

/// The system's own TLS. Answers that aren't a success come back as answers, and "308" isn't a
/// redirect here: Google says with it that an upload isn't complete.
pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build(),
        )
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_resolve(Some(SILENCE))
        .timeout_connect(Some(SILENCE))
        .timeout_per_read(Some(SILENCE))
        .timeout_per_write(Some(SILENCE))
        .timeout_recv_response(Some(3 * SILENCE))
        .build()
        .into()
}
