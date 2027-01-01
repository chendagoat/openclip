//! Names and checksums.

use crate::{random, Error, Result};
use md5::{Digest, Md5};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::Duration,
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

const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";

/// A name for a clip that no other one gets, on any computer. Ten of these characters are 50 bits.
/// With six, one in twenty players with 10,000 clips would have the same one twice.
pub fn permanent_id() -> Result<String> {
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
///
/// A second name for the same file can't be made where there is one already, which is what makes this
/// safe. Drives that have no second names, such as memory cards, get [`reserve`].
pub fn place(temporary: &Path, wanted: &Path) -> io::Result<PathBuf> {
    let stem = wanted.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ending =
        wanted.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for n in 1.. {
        let path = match n {
            1 => wanted.to_owned(),
            _ => wanted.with_file_name(format!("{stem} ({n}){ending}")),
        };
        let result = match name(temporary, &path) {
            Err(e) if !matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::NotFound) => {
                reserve(temporary, &path)
            }
            result => result,
        };
        match result {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!("there is always a next number")
}

fn name(temporary: &Path, path: &Path) -> io::Result<()> {
    fs::hard_link(temporary, path)?;
    // If this fails, [`sweep`] gets it. The clip has its name already.
    let _ = fs::remove_file(temporary);
    Ok(())
}

/// Takes the name with an empty file, and then replaces only that.
fn reserve(temporary: &Path, path: &Path) -> io::Result<()> {
    OpenOptions::new().write(true).create_new(true).open(path)?;
    let mut tries = 0;
    loop {
        match fs::rename(temporary, path) {
            // On Windows, a virus scanner may be looking at it just now.
            Err(e) if e.kind() == ErrorKind::PermissionDenied && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => {
                let _ = fs::remove_file(path);
                return Err(e);
            }
            Ok(()) => return Ok(()),
        }
    }
}

/// Where a download goes until it's whole.
pub(crate) fn temporary(wanted: &Path) -> Result<PathBuf> {
    Ok(wanted.with_file_name(format!(".openclip-{}.part", permanent_id()?)))
}

/// Deletes what downloads left behind when openclip was ended in the middle. Only to be called while
/// none is running.
pub fn sweep(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)?.flatten() {
        let name = entry.file_name();
        let id = name.to_str().and_then(|n| n.strip_prefix(".openclip-")?.strip_suffix(".part"));
        let ours = id.is_some_and(|id| id.len() == 10 && id.bytes().all(|b| LETTERS.contains(&b)));
        if ours && entry.file_type()?.is_file() {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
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
        let (none, wanted) = (dir.path().join("none"), dir.path().join("Clip.mp4"));
        assert!(place(&none, &wanted).is_err() && reserve(&none, &wanted).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn drives_without_second_names_replace_nothing_either() {
        let dir = tempfile::tempdir().unwrap();
        let (temporary, wanted) = (dir.path().join("x.part"), dir.path().join("Clip.mp4"));
        fs::write(&temporary, "new").unwrap();
        reserve(&temporary, &wanted).unwrap();
        fs::write(&temporary, "newer").unwrap();
        let taken = reserve(&temporary, &wanted).unwrap_err();
        assert_eq!(taken.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(wanted).unwrap(), "new");
    }

    #[test]
    fn sweeps_up_only_its_own_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("Clip.mp4");
        let kept =
            [clip.clone(), dir.path().join(".openclip-mine.part"), dir.path().join("a.part")];
        kept.iter().chain([&temporary(&clip).unwrap()]).for_each(|f| fs::write(f, "x").unwrap());
        sweep(dir.path()).unwrap();
        assert!(kept.iter().all(|f| f.exists()));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    }
}
