//! The games that openclip saves highlights of by itself.

use crate::{cs2, geometry_dash};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Game {
    Cs2,
    GeometryDash,
}

impl Game {
    pub const ALL: [Self; 2] = [Self::Cs2, Self::GeometryDash];

    /// What the library calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cs2 => cs2::NAME,
            Self::GeometryDash => geometry_dash::NAME,
        }
    }

    /// Whether it runs on this system, if need be through Steam's Proton.
    pub fn runs_here(self) -> bool {
        match self {
            Self::Cs2 => !cfg!(target_os = "macos"),
            Self::GeometryDash => true,
        }
    }

    /// How much is kept before a moment in it, by a recorder that remembers the last `buffer`.
    pub fn before(self, buffer: Duration) -> Duration {
        let shortest = Duration::from_secs(5);
        match self {
            Self::Cs2 => shortest,
            // The way there is what makes the end of a level worth watching. The other half of the
            // buffer is for saving it in time.
            Self::GeometryDash => (buffer / 2).clamp(shortest, Duration::from_secs(15)),
        }
    }
}
