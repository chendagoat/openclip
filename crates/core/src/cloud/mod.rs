//! Copies of clips in storage that the player has: a folder, and later clouds.
//!
//! Nothing in here deletes a recording, and no copy is ever replaced or deleted.

pub mod files;
pub mod folder;
pub mod info;
pub mod record;

use crate::{shrink::Cancel, Result};
use files::Sums;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A connection to the player's own storage. At most one is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Extension {
    Folder,
    /// One that a newer openclip has.
    #[serde(other)]
    Unknown,
}

/// A file in the storage. Its place is relative to openclip's own folder there, with "/" between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub place: String,
    pub bytes: u64,
}

impl Stored {
    pub fn name(&self) -> &str {
        self.place.rsplit('/').next().unwrap_or_default()
    }

    pub fn folder(&self) -> &str {
        self.place.rsplit_once('/').map_or("", |(folder, _)| folder)
    }
}

/// What every extension can do. All of it fails if the storage isn't there, rather than finding
/// nothing.
pub trait Storage: Send + Sync {
    /// How much still fits. `None` if it doesn't say.
    fn room(&self) -> Result<Option<u64>>;
    fn list(&self) -> Result<Vec<Stored>>;
    /// What belongs to one clip, which is looked for in `folder` only.
    fn find(&self, folder: &str, id: &str) -> Result<Vec<Stored>>;
    /// Puts a clip at `place`, or next to it if something else is there, and says where. Only under
    /// that name once all of it has arrived and holds what `sums` say.
    fn send(
        &self,
        from: &Path,
        place: &str,
        sums: &Sums,
        cancel: &Cancel,
        progress: &mut dyn FnMut(u64),
    ) -> Result<String>;
    /// The same for a small file.
    fn write(&self, place: &str, bytes: &[u8]) -> Result<()>;
    /// Deletes what a send that was cut off has left of this clip. Never a finished file.
    fn tidy(&self, folder: &str, id: &str) -> Result<()>;
    fn read(&self, place: &str) -> Result<Vec<u8>>;
    /// Whether the file is there and holds just that.
    fn is_whole(&self, place: &str, sums: &Sums, cancel: &Cancel) -> Result<bool>;
    /// Writes a copy to `to`, which is a temporary file.
    fn fetch(
        &self,
        place: &str,
        to: &Path,
        cancel: &Cancel,
        progress: &mut dyn FnMut(u64),
    ) -> Result<()>;
}
