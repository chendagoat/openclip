//! `cloud.json`: which extension is on, and what openclip knows about each copy. Never a sign-in.

use super::{files::Sums, Extension};
use crate::{store, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

const FORMAT: u32 = 1;

/// The storage limits that the player has set. While an extension is on, the settings say 0, which
/// older versions of openclip read as "no limit".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    pub storage_gb: u32,
    pub highlight_gb: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// To be sent, or looked for if it was sent before.
    Waiting,
    /// It was whole at [`Clip::checked_at`].
    Copied,
    /// It was looked for where it should be, and isn't there.
    Gone,
    Unsure,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    /// The permanent ID, which the copy has in its name.
    pub id: String,
    /// Where the file is on this computer, as far as known. Names are used again, so this alone says
    /// nothing. Neither does the size with the time, unless the checksums were worked out for them.
    pub path: PathBuf,
    pub size: u64,
    /// When the file was last written, in milliseconds since 1970.
    pub modified_ms: i64,
    pub sums: Option<Sums>,
    /// The folder in the storage and the start of the name, decided on once.
    pub place: Option<String>,
    pub state: State,
    /// Why it couldn't be sent, if that was tried.
    pub problem: Option<String>,
    pub checked_at: Option<DateTime<Utc>>,
    /// Changed since it was sent.
    pub unsent: Option<Unsent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unsent {
    pub title: String,
    pub favorite: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Data {
    format: u32,
    /// The file was damaged. Until the player turns an extension on or off, nothing is deleted.
    lost: bool,
    extension: Option<Extension>,
    /// The folder that was picked.
    folder: Option<PathBuf>,
    /// Which one it is, so that another one isn't mistaken for it.
    account: Option<String>,
    limits: Option<Limits>,
    clips: Vec<Clip>,
}

#[derive(Debug)]
pub struct Record {
    file: PathBuf,
    data: Data,
    /// The file is from a newer openclip, or can't be read now. It stays as it is.
    locked: bool,
}

impl Record {
    /// Never fails, because openclip has to open without its copies too.
    pub fn open(file: &Path) -> Self {
        let damaged = |text: &str| Data {
            lost: true,
            limits: store::field(text, "limits").flatten(),
            ..Default::default()
        };
        let newer = fs::read(file).ok().and_then(|bytes| {
            let all: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
            Some(all.get("format")?.as_u64()? > FORMAT.into())
        });
        if newer == Some(true) {
            log::warn!("the record of copies is from a newer openclip");
            return Self { file: file.to_owned(), data: Data::default(), locked: true };
        }
        match store::load_or_recover(file, damaged) {
            Ok(data) => {
                let locked = data.extension == Some(Extension::Unknown);
                Self { file: file.to_owned(), data, locked }
            }
            Err(e) => {
                log::warn!("the record of copies can't be read: {e}");
                Self { file: file.to_owned(), data: Data::default(), locked: true }
            }
        }
    }

    pub fn extension(&self) -> Option<Extension> {
        self.data.extension.filter(|_| !self.locked)
    }

    /// Whether there is any sign that an extension is on, or might be.
    pub fn is_any(&self) -> bool {
        self.locked || self.data.lost || self.data.extension.is_some()
    }

    /// Nobody knows any more which extension it was.
    pub fn is_lost(&self) -> bool {
        self.data.lost
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn folder(&self) -> Option<(&Path, &str)> {
        Some((self.data.folder.as_deref()?, self.data.account.as_deref()?))
    }

    pub fn limits(&self) -> Option<Limits> {
        self.data.limits
    }

    pub fn clips(&self) -> &[Clip] {
        &self.data.clips
    }

    pub fn clip(&self, id: &str) -> Option<&Clip> {
        self.data.clips.iter().find(|c| c.id == id)
    }

    pub fn turn_on(&mut self, folder: &Path, account: &str, limits: Limits) -> Result<()> {
        self.edit(|d| {
            if d.account.as_deref() != Some(account) {
                d.clips.clear(); // those are somewhere else
            }
            d.lost = false;
            d.extension = Some(Extension::Folder);
            d.folder = Some(folder.to_owned());
            d.account = Some(account.to_owned());
            d.limits = Some(limits);
        })
    }

    /// Keeps the limits, so that the player can be told what they were.
    pub fn turn_off(&mut self) -> Result<()> {
        self.edit(|d| (d.lost, d.extension) = (false, None))
    }

    pub fn set_lost(&mut self) -> Result<()> {
        self.edit(|d| d.lost = true)
    }

    pub fn set_limits(&mut self, limits: Option<Limits>) -> Result<()> {
        if self.data.limits == limits {
            return Ok(());
        }
        self.edit(|d| d.limits = limits)
    }

    pub fn add(&mut self, clips: Vec<Clip>) -> Result<()> {
        if clips.is_empty() {
            return Ok(());
        }
        self.edit(|d| d.clips.extend(clips))
    }

    /// Changes one clip, if it is still there.
    pub fn change(&mut self, id: &str, change: impl FnOnce(&mut Clip)) -> Result<()> {
        if self.clip(id).is_none() {
            return Ok(());
        }
        self.edit(|d| {
            if let Some(clip) = d.clips.iter_mut().find(|c| c.id == id) {
                change(clip);
            }
        })
    }

    pub fn change_all(&mut self, change: impl FnMut(&mut Clip)) -> Result<()> {
        self.edit(|d| d.clips.iter_mut().for_each(change))
    }

    pub fn keep_only(&mut self, mut which: impl FnMut(&Clip) -> bool) -> Result<()> {
        if self.data.clips.iter().all(&mut which) {
            return Ok(());
        }
        self.edit(|d| d.clips.retain(which))
    }

    /// Everything stays as it was if it can't be saved.
    fn edit(&mut self, change: impl FnOnce(&mut Data)) -> Result<()> {
        if self.locked {
            return Err(crate::Error::NewerRecord);
        }
        let mut new = Data {
            clips: self.data.clips.clone(),
            folder: self.data.folder.clone(),
            account: self.data.account.clone(),
            ..self.data
        };
        change(&mut new);
        new.format = FORMAT;
        store::save(&self.file, &new)?;
        self.data = new;
        Ok(())
    }
}
