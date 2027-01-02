//! Moves recordings to another folder. At every moment each one is whole in the old place or the
//! new one, and the library knows which, so nothing is lost if it's interrupted.

use crate::{cloud::files, shrink::Cancel, stops, Error, Result};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// Moves `from` into `folder` and returns where it is now. `noted` writes the new place down; if
/// it can't, the file goes back. `progress` gets the bytes done since it was last called.
pub fn move_file(
    from: &Path,
    folder: &Path,
    cancel: &Cancel,
    mut progress: impl FnMut(u64),
    noted: impl FnOnce(&Path) -> Result<()>,
) -> Result<PathBuf> {
    cancel.check()?;
    let to = free_name(from, folder);
    let size = fs::metadata(from)?.len();
    // Instant on the same drive. Between drives this fails, and the file has to be copied.
    if fs::rename(from, &to).is_ok() {
        if let Err(e) = noted(&to) {
            fs::rename(&to, from)?;
            return Err(e);
        }
        progress(size);
        return Ok(to);
    }
    let part = unfinished(&to);
    let copied = copy(from, &part, cancel, &mut progress)
        .and_then(|()| Ok(files::take_name(&part, &to)?))
        .inspect_err(|_| drop(fs::remove_file(&part)));
    copied?;
    if let Err(e) = noted(&to) {
        let _ = fs::remove_file(&to);
        return Err(e);
    }
    // The copy is safely on the new drive by now, so the original can go.
    match fs::remove_file(from) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            log::warn!("{} was copied, but its original stays: {e}", from.display());
        }
        _ => {}
    }
    Ok(to)
}

/// What a copy is called until it's complete.
pub fn unfinished(to: &Path) -> PathBuf {
    to.with_extension("part.mp4")
}

pub(crate) fn copy(
    from: &Path,
    to: &Path,
    cancel: &Cancel,
    progress: &mut (impl FnMut(u64) + ?Sized),
) -> Result<()> {
    let mut source = File::open(from)?;
    let before = source.metadata()?;
    let mut target = File::create(to)?;
    stops::here();
    let mut buffer = vec![0; 1 << 20];
    let mut written = 0;
    loop {
        cancel.check()?;
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        target.write_all(&buffer[..n])?;
        written += n as u64;
        progress(n as u64);
    }
    if written != before.len() {
        return Err(Error::Io(std::io::Error::other("the copy came out incomplete")));
    }
    if let Ok(made) = before.modified() {
        let _ = target.set_modified(made);
    }
    // Only believe it once the drive says it has it.
    target.sync_all()?;
    Ok(())
}

/// The file's own name in `folder`, with a number if something else already has it.
pub(crate) fn free_name(file: &Path, folder: &Path) -> PathBuf {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let extension = file.extension().unwrap_or_default().to_string_lossy().into_owned();
    std::iter::once(folder.join(file.file_name().unwrap_or_default()))
        .chain((2..).map(|n| folder.join(format!("{stem} {n}.{extension}"))))
        .find(|p| !p.exists())
        .expect("there is always a next number")
}

/// Whether two paths are the same folder, however they are written.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Fails if files can't be made in `folder`, which is made first if it isn't there.
pub fn check_writable(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder)?;
    let test = folder.join(".openclip-test");
    File::create(&test)?.write_all(b"openclip")?;
    fs::remove_file(test)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_the_same_file() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a"), dir.path().join("b"));
        let bytes: Vec<u8> = (0..3_000_000u32).map(|n| (n % 251) as u8).collect();
        fs::write(&from, &bytes).unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        File::options().write(true).open(&from).unwrap().set_modified(old).unwrap();
        let mut done = 0;
        copy(&from, &to, &Cancel::default(), &mut |n| done += n).unwrap();
        assert!(fs::read(&to).unwrap() == bytes);
        assert_eq!(done, 3_000_000);
        assert_eq!(fs::metadata(&to).unwrap().modified().unwrap(), old);
    }

    #[test]
    fn never_replaces_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let new = dir.path().join("new");
        fs::create_dir(&new).unwrap();
        let from = dir.path().join("Clip a.mp4");
        fs::write(&from, "mine").unwrap();
        fs::write(new.join("Clip a.mp4"), "someone else's").unwrap();
        let to = move_file(&from, &new, &Cancel::default(), |_| (), |_| Ok(())).unwrap();
        assert_eq!(to, new.join("Clip a 2.mp4"));
        assert_eq!(fs::read_to_string(&to).unwrap(), "mine");
        assert_eq!(fs::read_to_string(new.join("Clip a.mp4")).unwrap(), "someone else's");
        assert!(!from.exists());
    }

    #[test]
    fn goes_back_when_the_library_cannot_note_it() {
        let dir = tempfile::tempdir().unwrap();
        let new = dir.path().join("new");
        fs::create_dir(&new).unwrap();
        let from = dir.path().join("Clip a.mp4");
        fs::write(&from, "mine").unwrap();
        let failed = move_file(&from, &new, &Cancel::default(), |_| (), |_| Err(Error::NotFound));
        assert!(failed.is_err());
        assert_eq!(fs::read_to_string(&from).unwrap(), "mine");
        assert_eq!(fs::read_dir(&new).unwrap().count(), 0);
    }

    /// Needs a second drive; `/dev/shm` is one on Linux.
    #[cfg(target_os = "linux")]
    #[test]
    fn between_drives_the_original_goes_last() {
        let here = tempfile::tempdir().unwrap();
        let Ok(there) = tempfile::tempdir_in("/dev/shm") else { return };
        let from = here.path().join("Clip a.mp4");
        fs::write(&from, vec![7; 2_500_000]).unwrap();

        // Stopped partway: nothing changed.
        let stop = Cancel::default();
        let stopped = move_file(&from, there.path(), &stop, |_| stop.cancel(), |_| Ok(()));
        assert!(matches!(stopped, Err(Error::Cancelled)));
        assert!(from.exists());
        assert_eq!(fs::read_dir(there.path()).unwrap().count(), 0);

        // Not noted down: nothing changed.
        let failed =
            move_file(&from, there.path(), &Cancel::default(), |_| (), |_| Err(Error::NotFound));
        assert!(failed.is_err() && from.exists());
        assert_eq!(fs::read_dir(there.path()).unwrap().count(), 0);

        let original = from.clone();
        let to = move_file(
            &from,
            there.path(),
            &Cancel::default(),
            |_| (),
            |to| {
                assert!(original.exists() && to.exists());
                Ok(())
            },
        )
        .unwrap();
        assert!(!from.exists());
        assert_eq!(fs::read(&to).unwrap(), vec![7; 2_500_000]);
    }
}
