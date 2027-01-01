//! Names and checksums.

use crate::{random, Error, Result};
use md5::{Digest, Md5};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

/// What a file holds, as Google says it too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contents {
    pub bytes: u64,
    /// In hexadecimal, small letters.
    pub md5: String,
}

pub fn contents(path: &Path, stop: &AtomicBool) -> Result<Contents> {
    let mut file = File::open(path)?;
    let (mut md5, mut bytes, mut buffer) = (Md5::new(), 0, vec![0; 1 << 20]);
    loop {
        if stop.load(Relaxed) {
            return Err(Error::Stopped);
        }
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        md5.update(&buffer[..n]);
        bytes += n as u64;
    }
    Ok(Contents { bytes, md5: hex(&md5.finalize()) })
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A name for a clip that no other one gets, on any computer. Ten of these characters are 50 bits.
/// With six, one in twenty players with 10,000 clips would have the same one twice.
pub fn permanent_id() -> Result<String> {
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    Ok(random::<10>()?.iter().map(|b| LETTERS[usize::from(b % 32)] as char).collect())
}

/// A game's name as a folder. OneDrive refuses some characters, and the window title that the name
/// may come from can hold any.
pub fn folder_name(game: Option<&str>) -> String {
    let clean: String = game
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if "\"*:<>?/\\|".contains(c) { ' ' } else { c })
        .collect();
    let words: Vec<_> = clean.split_whitespace().collect();
    let short: String = words.join(" ").chars().take(60).collect();
    let name = short.trim_matches([' ', '.', '~']);
    if name.is_empty() {
        "Other".into()
    } else {
        name.into()
    }
}

/// Gives a finished download its name, or the next free one, and says which. Never replaces a file.
pub fn place(temporary: &Path, wanted: &Path) -> io::Result<PathBuf> {
    let stem = wanted.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ending =
        wanted.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for n in 1.. {
        let path = match n {
            1 => wanted.to_owned(),
            _ => wanted.with_file_name(format!("{stem} ({n}){ending}")),
        };
        // Takes the name first, which works on every drive. Only this empty file is replaced.
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {
                return fs::rename(temporary, &path).map(|()| path.clone()).inspect_err(|_| {
                    let _ = fs::remove_file(&path);
                })
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!("there is always a next number")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contents_are_what_md5_says() {
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), "abc").unwrap();
        let c = contents(file.path(), &AtomicBool::new(false)).unwrap();
        assert_eq!((c.bytes, c.md5.as_str()), (3, "900150983cd24fb0d6963f7d28e17f72"));
        let stopped = contents(file.path(), &AtomicBool::new(true));
        assert!(matches!(stopped, Err(Error::Stopped)));
    }

    #[test]
    fn games_become_folders_that_every_cloud_takes() {
        for (game, folder) in [
            (Some("Counter-Strike 2"), "Counter-Strike 2"),
            (Some("  Half-Life: Alyx\n"), "Half-Life Alyx"),
            (Some("a/b\\..\\c"), "a b .. c"),
            (Some("..."), "Other"),
            (Some(""), "Other"),
            (None, "Other"),
        ] {
            assert_eq!(folder_name(game), folder);
        }
        assert_eq!(folder_name(Some(&"ü".repeat(200))).chars().count(), 60);
    }

    #[test]
    fn ids_differ() {
        let ids: std::collections::HashSet<_> =
            (0..1000).map(|_| permanent_id().unwrap()).collect();
        assert!(ids.len() == 1000 && ids.iter().all(|id| id.len() == 10));
    }

    #[test]
    fn a_download_takes_the_next_free_name() {
        let dir = tempfile::tempdir().unwrap();
        let wanted = dir.path().join("Clip.mp4");
        for (n, name) in ["Clip.mp4", "Clip (2).mp4", "Clip (3).mp4"].iter().enumerate() {
            let temporary = dir.path().join("x.part");
            fs::write(&temporary, n.to_string()).unwrap();
            assert_eq!(place(&temporary, &wanted).unwrap(), dir.path().join(name));
        }
        assert_eq!(fs::read_to_string(wanted).unwrap(), "0");
    }

    #[test]
    fn a_name_is_free_again_when_the_download_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(place(&dir.path().join("none"), &dir.path().join("Clip.mp4")).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
