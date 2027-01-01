//! The games that openclip saves highlights of by itself.

use crate::{cs2, geometry_dash};
use serde::{Deserialize, Serialize};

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
}
