//! The file next to each copy that says what it is. Later versions of openclip, and ones on other
//! computers, have to read it, so its format stays.

use super::{
    files::{self, Sums},
    Storage, Stored,
};
use crate::{library::Kind, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub format: u32,
    /// The clip's permanent ID.
    pub id: String,
    /// The highest one counts.
    pub number: u64,
    pub changed_at: DateTime<Utc>,
    pub title: String,
    pub favorite: bool,
    pub kind: Kind,
    pub highlight: bool,
    #[serde(default)]
    pub undecided: bool,
    pub game: Option<String>,
    pub recorded_at: DateTime<Utc>,
    pub duration_ms: u64,
    #[serde(flatten)]
    pub sums: Sums,
    /// What the clip was called on the computer.
    pub file: String,
    /// What a newer openclip has written there, kept as it is.
    #[serde(flatten)]
    pub more: serde_json::Map<String, serde_json::Value>,
}

/// A clip in the storage, by what is written about it there.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub info: Info,
    /// The copies that are as large as they should be. Nothing was read to be sure.
    pub videos: Vec<Stored>,
    /// Where the information is.
    pub folder: String,
}

/// "Clip 2027-01-01 18-07-00 [k7f3q9x2mp].2-abcd.json"
pub fn name(stem: &str, number: u64) -> Result<String> {
    Ok(format!("{stem}.{number}-{}.json", &files::permanent_id()?[..4]))
}

fn number(name: &str) -> Option<u64> {
    let (stem, _) = name.strip_suffix(".json")?.rsplit_once('-')?;
    stem.rsplit_once('.')?.1.parse().ok()
}

/// Everything in the storage. What can't be read is as if it weren't there.
pub fn gather(storage: &dyn Storage, files: Vec<Stored>) -> Result<Vec<Found>> {
    let mut clips: BTreeMap<String, Vec<Stored>> = BTreeMap::new();
    for file in files {
        if let Some(id) = files::id_in(file.name()) {
            clips.entry(id.to_owned()).or_default().push(file);
        }
    }
    let mut found = Vec::new();
    for (id, files) in clips {
        found.extend(newest(storage, &id, files)?);
    }
    Ok(found)
}

/// What is written about one clip, from all of its files.
pub fn newest(storage: &dyn Storage, id: &str, files: Vec<Stored>) -> Result<Option<Found>> {
    let mut numbered: Vec<_> =
        files.iter().filter_map(|f| Some((number(f.name())?, f.clone()))).collect();
    numbered.sort_by_key(|(number, _)| std::cmp::Reverse(*number));
    let mut best: Option<(Info, String)> = None;
    for (number, file) in numbered {
        if best.as_ref().is_some_and(|(info, _)| info.number > number) {
            break;
        }
        let read = storage.read(&file.place)?;
        // Half of it, as when a cloud's app is still fetching it, or somebody else's.
        let Ok(info) = serde_json::from_slice::<Info>(&read) else { continue };
        if info.id != id || info.number != number {
            continue;
        }
        best = Some(match best {
            None => (info, file.folder().to_owned()),
            // Two computers changed it without knowing of each other.
            Some((other, folder)) => {
                let favorite = info.favorite || other.favorite;
                let later = if info.changed_at > other.changed_at { info } else { other };
                (Info { favorite, ..later }, folder)
            }
        });
    }
    Ok(best.map(|(info, folder)| {
        let is_copy = |f: &Stored| f.name().ends_with(".mp4") && f.bytes == info.sums.bytes;
        Found { videos: files.into_iter().filter(is_copy).collect(), folder, info }
    }))
}
