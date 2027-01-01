//! JSON files that survive a crash halfway through a write.

use crate::Result;
use serde::{de::DeserializeOwned, Serialize};
use std::{fs, io::Write, path::Path};

/// Reads `path`. A file that can't be parsed is kept next to the original as `*.corrupt`, so
/// nothing is lost when the defaults are written back.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => return set_aside(path),
        Err(e) => return Err(e.into()),
    };
    match serde_json::from_str(&text) {
        Ok(value) => Ok(value),
        Err(e) => {
            log::warn!("{} is damaged: {e}", path.display());
            set_aside(path)
        }
    }
}

fn set_aside<T: Default>(path: &Path) -> Result<T> {
    fs::rename(path, path.with_extension("json.corrupt"))?;
    Ok(T::default())
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)?;
    Ok(())
}
