//! A folder that the player picked: on another drive, or one that the app of a cloud sends on.
//! openclip can't tell whether it does.

use super::{
    files::{self, Sums},
    Storage, Stored,
};
use crate::{moving, shrink::Cancel, Error, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// In the picked folder.
pub const NAME: &str = "openclip";
/// Says which folder it is. Another drive may have taken its letter, and where a drive isn't plugged
/// in, there may be an empty folder.
const MARK: &str = "openclip.json";

#[derive(Serialize, Deserialize)]
struct Mark {
    format: u32,
    id: String,
}

pub struct Folder {
    root: PathBuf,
    account: String,
}

impl Folder {
    /// Gets a picked folder ready, and returns its ID. Somebody may have used it before.
    pub fn set_up(picked: &Path) -> Result<String> {
        let root = picked.join(NAME);
        fs::create_dir_all(&root)?;
        let mark = root.join(MARK);
        if !mark.exists() {
            let id = files::permanent_id()?;
            let temporary = root.join(files::temporary(&id));
            let written = serde_json::to_vec_pretty(&Mark { format: 1, id })?;
            write_out(&temporary, &written)?;
            let named = files::take_name(&temporary, &mark);
            let _ = fs::remove_file(&temporary);
            match named {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
                _ => {}
            }
        }
        read_mark(&root)
    }

    pub fn new(picked: &Path, account: &str) -> Self {
        Self { root: picked.join(NAME), account: account.to_owned() }
    }

    fn check(&self) -> Result<()> {
        match read_mark(&self.root) {
            Ok(id) if id == self.account => Ok(()),
            _ => Err(Error::NoStorage),
        }
    }

    fn path(&self, place: &str) -> PathBuf {
        place.split('/').fold(self.root.clone(), |path, part| path.join(part))
    }

    fn add_files(&self, folder: &str, files: &mut Vec<Stored>) -> Result<Vec<String>> {
        let entries = match fs::read_dir(self.path(folder)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut folders = Vec::new();
        for entry in entries {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else { continue };
            let place = if folder.is_empty() { name } else { format!("{folder}/{name}") };
            let about = entry.metadata()?;
            if about.is_dir() {
                folders.push(place);
            } else {
                files.push(Stored { place, bytes: about.len() });
            }
        }
        Ok(folders)
    }

    /// Fills a file that has no name yet, and then gives it one.
    fn put(&self, place: &str, fill: impl FnOnce(&Path) -> Result<()>) -> Result<String> {
        self.check()?;
        let wanted = self.path(place);
        let folder = wanted.parent().unwrap_or(&self.root);
        fs::create_dir_all(folder)?;
        // The same one each time, so that what a crash leaves is used up by the next try.
        let id = files::id_in(place).map_or_else(files::permanent_id, |id| Ok(id.to_owned()))?;
        let temporary = folder.join(files::temporary(&id));
        let placed = fill(&temporary).and_then(|()| Ok(files::place(&temporary, &wanted)?));
        let placed = placed.inspect_err(|_| drop(fs::remove_file(&temporary)))?;
        let name = placed.file_name().unwrap_or_default().to_string_lossy();
        Ok(match place.rsplit_once('/') {
            Some((folder, _)) => format!("{folder}/{name}"),
            None => name.into_owned(),
        })
    }
}

fn read_mark(root: &Path) -> Result<String> {
    Ok(serde_json::from_slice::<Mark>(&fs::read(root.join(MARK))?)?.id)
}

fn write_out(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    Ok(file.sync_all()?)
}

impl Storage for Folder {
    fn room(&self) -> Result<Option<u64>> {
        self.check()?;
        Ok(fs4::available_space(&self.root).ok())
    }

    fn list(&self) -> Result<Vec<Stored>> {
        self.check()?;
        let mut files = Vec::new();
        for game in self.add_files("", &mut files)? {
            for month in self.add_files(&game, &mut files)? {
                self.add_files(&month, &mut files)?;
            }
        }
        // It may have been unplugged in between, and what is missing then isn't gone.
        self.check()?;
        Ok(files)
    }

    fn find(&self, folder: &str, id: &str) -> Result<Vec<Stored>> {
        self.check()?;
        let mut files = Vec::new();
        self.add_files(folder, &mut files)?;
        self.check()?;
        files.retain(|f| files::id_in(f.name()) == Some(id));
        Ok(files)
    }

    fn send(
        &self,
        from: &Path,
        place: &str,
        sums: &Sums,
        cancel: &Cancel,
        progress: &mut dyn FnMut(u64),
    ) -> Result<String> {
        self.put(place, |temporary| {
            moving::copy(from, temporary, cancel, progress)?;
            // Read again, and only then does it get its name.
            if files::sums(temporary, cancel, |_| ())? != *sums {
                return Err(Error::NotWhole);
            }
            Ok(())
        })
    }

    fn write(&self, place: &str, bytes: &[u8]) -> Result<()> {
        self.put(place, |temporary| write_out(temporary, bytes)).map(drop)
    }

    fn tidy(&self, folder: &str, id: &str) -> Result<()> {
        self.check()?;
        match fs::remove_file(self.path(folder).join(files::temporary(id))) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    fn read(&self, place: &str) -> Result<Vec<u8>> {
        self.check()?;
        Ok(fs::read(self.path(place))?)
    }

    fn is_whole(&self, place: &str, sums: &Sums, cancel: &Cancel) -> Result<bool> {
        self.check()?;
        let path = self.path(place);
        match fs::metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
            Ok(about) if about.len() != sums.bytes => return Ok(false),
            Ok(_) => {}
        }
        Ok(files::sums(&path, cancel, |_| ())?.sha256 == sums.sha256)
    }

    fn fetch(
        &self,
        place: &str,
        to: &Path,
        cancel: &Cancel,
        progress: &mut dyn FnMut(u64),
    ) -> Result<()> {
        self.check()?;
        moving::copy(&self.path(place), to, cancel, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::{info, info::Info};

    fn folder() -> (tempfile::TempDir, Folder) {
        let dir = tempfile::tempdir().unwrap();
        let account = Folder::set_up(dir.path()).unwrap();
        let folder = Folder::new(dir.path(), &account);
        (dir, folder)
    }

    fn clip(dir: &Path, text: &str) -> (PathBuf, Sums) {
        let path = dir.join("clip");
        fs::write(&path, text).unwrap();
        let sums = files::sums(&path, &Cancel::default(), |_| ()).unwrap();
        (path, sums)
    }

    #[test]
    fn a_folder_keeps_its_id() {
        let (dir, folder) = folder();
        assert_eq!(Folder::set_up(dir.path()).unwrap(), folder.account);
        assert_eq!(fs::read_dir(dir.path().join(NAME)).unwrap().count(), 1);
    }

    #[test]
    fn another_drive_in_its_place_is_not_the_folder() {
        let (dir, folder) = folder();
        let (from, sums) = clip(dir.path(), "a");
        fs::remove_dir_all(dir.path().join(NAME)).unwrap();
        let fails = |folder: &Folder| {
            let send = folder.send(&from, "a/b/c.mp4", &sums, &Cancel::default(), &mut |_| ());
            matches!(send, Err(Error::NoStorage))
                && matches!(folder.list(), Err(Error::NoStorage))
                && matches!(folder.find("a", "b"), Err(Error::NoStorage))
                && matches!(folder.is_whole("a", &sums, &Cancel::default()), Err(Error::NoStorage))
        };
        assert!(fails(&folder), "unplugged");
        assert!(!dir.path().join(NAME).exists(), "and nothing was written there");
        Folder::set_up(dir.path()).unwrap();
        assert!(fails(&folder), "another one");
    }

    #[test]
    fn a_copy_never_replaces_another() {
        let (dir, folder) = folder();
        let (from, sums) = clip(dir.path(), "mine");
        let place = "Game/2027-01/Clip [k7f3q9x2mp].mp4";
        let send = || folder.send(&from, place, &sums, &Cancel::default(), &mut |_| ()).unwrap();
        assert_eq!(send(), place);
        assert_eq!(send(), "Game/2027-01/Clip [k7f3q9x2mp] 2.mp4");
        assert_eq!(folder.list().unwrap().len(), 3, "with the mark, and nothing unfinished");
        assert_eq!(folder.find("Game/2027-01", "k7f3q9x2mp").unwrap().len(), 2);
        assert!(folder.is_whole(place, &sums, &Cancel::default()).unwrap());
    }

    #[test]
    fn a_copy_that_came_out_wrong_gets_no_name() {
        let (dir, folder) = folder();
        let (from, sums) = clip(dir.path(), "before");
        fs::write(&from, "after!").unwrap();
        let sent = folder.send(&from, "g/m/c.mp4", &sums, &Cancel::default(), &mut |_| ());
        assert!(matches!(sent, Err(Error::NotWhole)));
        assert_eq!(folder.list().unwrap().len(), 1);
    }

    fn sample() -> Info {
        // Written by 0.3.1. Every later version has to read it, so it never changes.
        serde_json::from_str(include_str!("sample-0.3.1.json")).unwrap()
    }

    fn put(folder: &Folder, info: &Info, random: &str) {
        let place = format!("g/m/Clip [{}].{}-{random}.json", info.id, info.number);
        folder.write(&place, &serde_json::to_vec(info).unwrap()).unwrap();
    }

    fn read(folder: &Folder) -> Info {
        let mut all = info::gather(folder, folder.list().unwrap()).unwrap();
        assert_eq!(all.len(), 1);
        all.remove(0).info
    }

    #[test]
    fn what_was_written_once_can_always_be_read() {
        let info = sample();
        assert_eq!((info.title.as_str(), info.favorite, info.number), ("Ace on Mirage", true, 2));
        assert_eq!(info.sums.bytes, 77_000_000);
        assert!(!info.sums.quick_xor.is_empty() && !info.sums.dropbox.is_empty());
        assert_eq!(info.more.len(), 1, "what isn't known is kept");
        let again: serde_json::Value = serde_json::to_value(&info).unwrap();
        let old: serde_json::Value =
            serde_json::from_str(include_str!("sample-0.3.1.json")).unwrap();
        assert_eq!(again, old);
    }

    #[test]
    fn the_highest_number_counts() {
        let (_dir, folder) = folder();
        put(&folder, &Info { number: 10, title: "new".into(), ..sample() }, "aaaa");
        put(&folder, &Info { number: 9, title: "old".into(), ..sample() }, "bbbb");
        folder.write("g/m/Clip [k7f3q9x2mp].11-cccc.json", b"{\"format\": 1, \"id").unwrap();
        assert_eq!(read(&folder).title, "new", "and half a file doesn't");
    }

    #[test]
    fn two_computers_that_disagree_keep_the_star() {
        let (_dir, folder) = folder();
        let at = sample().changed_at;
        let later = at + chrono::Duration::hours(1);
        let (a, b) = ("first".to_owned(), "second".to_owned());
        put(&folder, &Info { title: a, favorite: true, changed_at: at, ..sample() }, "aaaa");
        put(&folder, &Info { title: b, favorite: false, changed_at: later, ..sample() }, "bbbb");
        let info = read(&folder);
        assert_eq!((info.title.as_str(), info.favorite), ("second", true));
    }

    #[test]
    fn only_a_copy_of_the_right_size_counts() {
        let (_dir, folder) = folder();
        let info = Info { sums: Sums { bytes: 4, ..sample().sums }, ..sample() };
        put(&folder, &info, "aaaa");
        folder.write("g/m/Clip [k7f3q9x2mp].mp4", b"abc").unwrap();
        folder.write("g/m/Clip [k7f3q9x2mp] 2.mp4", b"abcd").unwrap();
        folder.write("g/m/Clip [aaaaaaaaaa].mp4", b"abcd").unwrap();
        let found = info::gather(&folder, folder.list().unwrap()).unwrap();
        assert_eq!(found.len(), 1);
        let places: Vec<_> = found[0].videos.iter().map(Stored::name).collect();
        assert_eq!(places, ["Clip [k7f3q9x2mp] 2.mp4"]);
    }
}
