//! JSON files that survive a crash halfway through a write.

use crate::{stops, Result};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

/// Reads `path`. A file that can't be parsed is kept next to the original as `*.corrupt`, so
/// nothing is lost when what `recover` makes of it is written back. It also gets a file that isn't
/// all text, and one that was set aside without anything taking its place, as when the computer went
/// off right then.
pub fn load_or_recover<T: DeserializeOwned + Default>(
    path: &Path,
    recover: impl FnOnce(&str) -> T,
) -> Result<T> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let Some(old) = last_set_aside(path) else { return Ok(T::default()) };
            log::warn!("{} is missing, but {} is there", path.display(), old.display());
            return Ok(recover(&String::from_utf8_lossy(&fs::read(old).unwrap_or_default())));
        }
        Err(e) => return Err(e.into()),
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok(value),
        Err(e) => {
            log::warn!("{} is damaged: {e}", path.display());
            set_aside(path)?;
            Ok(recover(&String::from_utf8_lossy(&bytes)))
        }
    }
}

/// What a damaged file says about `name`, if that can still be read. Inside a text, the quotes around
/// such a name are escaped.
pub(crate) fn field<T: DeserializeOwned>(fields: &str, name: &str) -> Option<T> {
    first_value(fields.split_once(&format!("\"{name}\":"))?.1)
}

/// The JSON value that `text` begins with. One that goes up to the very end may have been cut off.
pub(crate) fn first_value<T: DeserializeOwned>(text: &str) -> Option<T> {
    let mut values = serde_json::Deserializer::from_str(text).into_iter();
    let value = values.next()?.ok()?;
    (values.byte_offset() < text.len()).then_some(value)
}

/// Where damaged files go: `*.corrupt`, `*.corrupt-2`, `*.corrupt-3` and so on.
fn asides(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    let name = |n| if n == 1 { "json.corrupt".into() } else { format!("json.corrupt-{n}") };
    (1..).map(move |n: u32| path.with_extension(name(n)))
}

fn last_set_aside(path: &Path) -> Option<PathBuf> {
    asides(path).take_while(|p| p.exists()).last()
}

/// Never replaces one that was set aside earlier: it may be all that is left of something.
fn set_aside(path: &Path) -> Result<()> {
    let free = asides(path).find(|p| !p.exists()).expect("there is always a next number");
    Ok(fs::rename(path, free)?)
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
    stops::here();
    fs::rename(&tmp, path)?;
    stops::here();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_every_file_it_sets_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        for text in ["{one", "{two", "{three"] {
            fs::write(&path, text).unwrap();
            assert_eq!(load_or_recover(&path, |_| 0).unwrap(), 0);
        }
        let read = |name| fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("a.json.corrupt"), "{one");
        assert_eq!(read("a.json.corrupt-2"), "{two");
        assert_eq!(read("a.json.corrupt-3"), "{three");
    }
}
