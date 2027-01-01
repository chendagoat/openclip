use crate::{store, Error, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Clip,
    Session,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recording {
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub kind: Kind,
    pub created_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub size_bytes: u64,
    #[serde(default)]
    pub favorite: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    next_id: u64,
    recordings: Vec<Recording>,
}

/// The list of recordings, saved after every change.
#[derive(Debug)]
pub struct Library {
    file: PathBuf,
    index: Index,
}

impl Library {
    pub fn open(file: &Path) -> Result<Self> {
        let mut index: Index = store::load(file)?;
        let after_last = index.recordings.iter().map(|r| r.id + 1).max().unwrap_or(1);
        index.next_id = index.next_id.max(after_last);
        Ok(Self { file: file.to_owned(), index })
    }

    /// Recordings whose file is there, newest first. Missing files (an unplugged drive, say) keep
    /// their entry, so titles and favorites come back with them.
    pub fn list(&self) -> Vec<Recording> {
        let mut list: Vec<_> =
            self.index.recordings.iter().filter(|r| r.path.is_file()).cloned().collect();
        list.sort_by_key(|r| std::cmp::Reverse((r.created_at, r.id)));
        list
    }

    pub fn get(&self, id: u64) -> Result<&Recording> {
        self.index.recordings.iter().find(|r| r.id == id).ok_or(Error::NotFound)
    }

    pub fn add(
        &mut self,
        path: &Path,
        kind: Kind,
        title: &str,
        duration_ms: u64,
    ) -> Result<Recording> {
        // A file has one entry, also if it was found in its folder just before this.
        self.index.recordings.retain(|r| r.path != path);
        let recording = Recording {
            id: self.index.next_id,
            path: path.to_owned(),
            title: title.to_owned(),
            kind,
            created_at: Utc::now(),
            duration_ms,
            size_bytes: fs::metadata(path)?.len(),
            favorite: false,
        };
        self.index.next_id += 1;
        self.index.recordings.push(recording.clone());
        self.save()?;
        Ok(recording)
    }

    /// Changes the title. A blank title is ignored.
    pub fn rename(&mut self, id: u64, title: &str) -> Result<()> {
        let title = title.trim();
        if !title.is_empty() {
            self.get_mut(id)?.title = title.to_owned();
            self.save()?;
        }
        Ok(())
    }

    pub fn set_favorite(&mut self, id: u64, favorite: bool) -> Result<()> {
        self.get_mut(id)?.favorite = favorite;
        self.save()
    }

    /// Notes down that the file is somewhere else now.
    pub fn relocate(&mut self, id: u64, path: &Path) -> Result<()> {
        let old = std::mem::replace(&mut self.get_mut(id)?.path, path.to_owned());
        let saved = self.save();
        if saved.is_err() {
            self.get_mut(id)?.path = old;
        }
        saved
    }

    /// Deletes the file and its entry. The entry stays if the file can't be deleted.
    pub fn delete(&mut self, id: u64) -> Result<()> {
        match fs::remove_file(&self.get(id)?.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        self.index.recordings.retain(|r| r.id != id);
        self.save()
    }

    pub fn total_bytes(&self) -> u64 {
        self.list().iter().map(|r| r.size_bytes).sum()
    }

    /// The recordings to delete to get under `limit`: oldest first, never a favorite, and never
    /// the newest recording, so a save can't delete what it just made.
    pub fn cleanup_plan(&self, limit: u64) -> Vec<u64> {
        let list = self.list();
        let mut total: u64 = list.iter().map(|r| r.size_bytes).sum();
        let mut plan = Vec::new();
        for r in list.iter().skip(1).rev().filter(|r| !r.favorite) {
            if total <= limit {
                break;
            }
            total -= r.size_bytes;
            plan.push(r.id);
        }
        plan
    }

    /// Applies [`Self::cleanup_plan`] and returns what was deleted.
    pub fn enforce_limit(&mut self, limit: u64) -> Vec<u64> {
        let mut plan = self.cleanup_plan(limit);
        plan.retain(|&id| match self.delete(id) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("could not delete recording {id} to free space: {e}");
                false
            }
        });
        plan
    }

    /// Finds the files in `dir` that openclip made but doesn't list, such as a session cut short by
    /// a crash. Ones it does list, but somewhere else where they no longer are, were moved here:
    /// that is noted down right away.
    pub fn strays(&mut self, dir: &Path) -> Result<Vec<PathBuf>> {
        let entries = match fs::read_dir(dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut strays = Vec::new();
        for path in entries.filter_map(|e| Some(e.ok()?.path())) {
            if kind_of(&path).is_none() || self.index.recordings.iter().any(|r| r.path == path) {
                continue;
            }
            let Ok(size) = fs::metadata(&path).map(|m| m.len()) else { continue };
            let moved = self.index.recordings.iter().find(|r| {
                r.path.file_name() == path.file_name() && r.size_bytes == size && !r.path.is_file()
            });
            match moved.map(|r| r.id) {
                Some(id) => self.relocate(id, &path)?,
                None => strays.push(path),
            }
        }
        Ok(strays)
    }

    /// Lists a file from [`Self::strays`], unless something else has in the meantime.
    pub fn adopt(&mut self, path: &Path, duration_ms: u64) -> Result<()> {
        let Some(kind) = kind_of(path) else { return Ok(()) };
        if self.index.recordings.iter().any(|r| r.path == path) {
            return Ok(());
        }
        let made = fs::metadata(path)?.modified()?;
        let title = path.file_stem().unwrap_or_default().to_string_lossy();
        let id = self.add(path, kind, &title, duration_ms)?.id;
        self.get_mut(id)?.created_at = made.into();
        self.save()
    }

    /// Stops listing files that openclip didn't make. Earlier versions took any video called
    /// "Clip something" for their own. The files stay.
    pub fn forget_foreign(&mut self) -> Result<()> {
        let before = self.index.recordings.len();
        self.index.recordings.retain(|r| kind_of(&r.path).is_some());
        if self.index.recordings.len() < before {
            self.save()?;
        }
        Ok(())
    }

    pub fn knows(&self, id: u64) -> bool {
        self.get(id).is_ok()
    }

    fn get_mut(&mut self, id: u64) -> Result<&mut Recording> {
        self.index.recordings.iter_mut().find(|r| r.id == id).ok_or(Error::NotFound)
    }

    fn save(&self) -> Result<()> {
        store::save(&self.file, &self.index)
    }
}

/// What kind of recording a file is, or `None` if openclip didn't make it. People have videos of
/// their own in the same folder, so only names that start the way openclip writes them count, such
/// as "Clip 2026-12-31 19-07-00 trim 1.mp4".
fn kind_of(path: &Path) -> Option<Kind> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(".mp4").filter(|s| !s.ends_with(".part"))?;
    let (word, rest) = stem.split_once(' ')?;
    let kind = match word {
        "Clip" => Kind::Clip,
        "Session" => Kind::Session,
        _ => return None,
    };
    let (time, after) = rest.split_at_checked(19)?;
    let is_time = time.bytes().zip("0000-00-00 00-00-00".bytes()).all(|(b, like)| match like {
        b'0' => b.is_ascii_digit(),
        _ => b == like,
    });
    (is_time && (after.is_empty() || after.starts_with(' '))).then_some(kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn library() -> (TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("library.json")).unwrap();
        (dir, lib)
    }

    fn add(dir: &TempDir, lib: &mut Library, name: &str, bytes: usize) -> u64 {
        let path = dir.path().join(name);
        fs::write(&path, vec![0; bytes]).unwrap();
        lib.add(&path, Kind::Clip, name, 1000).unwrap().id
    }

    #[test]
    fn survives_reopening() {
        let (dir, mut lib) = library();
        let id = add(&dir, &mut lib, "a.mp4", 10);
        lib.rename(id, "  Ace  ").unwrap();
        lib.set_favorite(id, true).unwrap();
        let lib = Library::open(&dir.path().join("library.json")).unwrap();
        let r = &lib.list()[0];
        assert_eq!((r.title.as_str(), r.favorite, r.size_bytes), ("Ace", true, 10));
    }

    #[test]
    fn blank_rename_keeps_the_title() {
        let (dir, mut lib) = library();
        let id = add(&dir, &mut lib, "a.mp4", 1);
        lib.rename(id, "   ").unwrap();
        assert_eq!(lib.get(id).unwrap().title, "a.mp4");
    }

    #[test]
    fn newest_first() {
        let (dir, mut lib) = library();
        let a = add(&dir, &mut lib, "a.mp4", 1);
        let b = add(&dir, &mut lib, "b.mp4", 1);
        assert_eq!(lib.list().iter().map(|r| r.id).collect::<Vec<_>>(), [b, a]);
    }

    #[test]
    fn delete_removes_the_file_and_ids_are_not_reused() {
        let (dir, mut lib) = library();
        let a = add(&dir, &mut lib, "a.mp4", 1);
        lib.delete(a).unwrap();
        assert!(!dir.path().join("a.mp4").exists());
        assert!(matches!(lib.delete(a), Err(Error::NotFound)));
        let mut lib = Library::open(&dir.path().join("library.json")).unwrap();
        assert_ne!(add(&dir, &mut lib, "b.mp4", 1), a);
    }

    #[test]
    fn missing_file_is_hidden_but_remembered() {
        let (dir, mut lib) = library();
        let id = add(&dir, &mut lib, "a.mp4", 1);
        lib.rename(id, "Keep me").unwrap();
        fs::rename(dir.path().join("a.mp4"), dir.path().join("away")).unwrap();
        assert!(lib.list().is_empty());
        fs::rename(dir.path().join("away"), dir.path().join("a.mp4")).unwrap();
        assert_eq!(lib.list()[0].title, "Keep me");
    }

    #[test]
    fn finds_only_recordings_that_openclip_made() {
        let (dir, mut lib) = library();
        let known = add(&dir, &mut lib, "Clip 2026-12-31 19-07-00.mp4", 1);
        lib.rename(known, "Mine").unwrap();
        for name in [
            "Session 2026-12-31 20-00-00.mp4",
            "Clip 2026-12-31 19-07-00 trim 1.mp4",
            "Clip 2026-12-31 19-07-01.part.mp4",
            "Clip 2026-12-31 19-07-000.mp4",
            "Clip 5.mp4",
            "Clip from the holiday é.mp4",
            "Session with the band.mp4",
            "holiday.mp4",
        ] {
            fs::write(dir.path().join(name), "x").unwrap();
        }
        let strays = lib.strays(dir.path()).unwrap();
        assert_eq!(strays.len(), 2);
        for path in strays.iter().chain(&strays) {
            lib.adopt(path, 5).unwrap();
        }
        let mut found: Vec<_> = lib.list().into_iter().map(|r| (r.title, r.kind)).collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            found,
            [
                ("Clip 2026-12-31 19-07-00 trim 1".into(), Kind::Clip),
                ("Mine".into(), Kind::Clip),
                ("Session 2026-12-31 20-00-00".into(), Kind::Session)
            ]
        );
        assert!(lib.strays(dir.path()).unwrap().is_empty());
        assert!(lib.strays(&dir.path().join("not there")).unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_file_does_not_hide_the_others() {
        let (dir, mut lib) = library();
        for n in 0..5 {
            let name = |kind| dir.path().join(format!("{kind} 2026-12-31 19-07-0{n}.mp4"));
            std::os::unix::fs::symlink("nowhere", name("Clip")).unwrap();
            fs::write(name("Session"), "x").unwrap();
        }
        assert_eq!(lib.strays(dir.path()).unwrap().len(), 5);
    }

    #[test]
    fn stops_listing_videos_it_did_not_make() {
        let (dir, mut lib) = library();
        add(&dir, &mut lib, "Clip 5.mp4", 1);
        let own = add(&dir, &mut lib, "Clip 2026-12-31 19-07-00.mp4", 1);
        lib.forget_foreign().unwrap();
        let lib = Library::open(&dir.path().join("library.json")).unwrap();
        assert_eq!(lib.list().iter().map(|r| r.id).collect::<Vec<_>>(), [own]);
        assert!(dir.path().join("Clip 5.mp4").is_file());
    }

    #[test]
    fn finds_a_recording_that_was_moved() {
        let (dir, mut lib) = library();
        let name = "Clip 2026-12-31 19-07-00.mp4";
        let id = add(&dir, &mut lib, name, 10);
        lib.rename(id, "Ace").unwrap();
        let new = dir.path().join("new");
        fs::create_dir(&new).unwrap();
        fs::rename(dir.path().join(name), new.join(name)).unwrap();
        assert!(lib.strays(&new).unwrap().is_empty());
        let list = lib.list();
        assert_eq!((list.len(), list[0].id, list[0].title.as_str()), (1, id, "Ace"));
        assert_eq!(list[0].path, new.join(name));
    }

    #[test]
    fn cleanup_takes_oldest_and_spares_favorites_and_newest() {
        let (dir, mut lib) = library();
        let fav = add(&dir, &mut lib, "fav.mp4", 100);
        lib.set_favorite(fav, true).unwrap();
        let old = add(&dir, &mut lib, "old.mp4", 100);
        let mid = add(&dir, &mut lib, "mid.mp4", 100);
        let new = add(&dir, &mut lib, "new.mp4", 100);
        assert!(lib.cleanup_plan(400).is_empty());
        assert_eq!(lib.cleanup_plan(399), [old]);
        assert_eq!(lib.cleanup_plan(200), [old, mid]);
        assert_eq!(lib.enforce_limit(0), [old, mid]);
        assert_eq!(lib.list().iter().map(|r| r.id).collect::<Vec<_>>(), [new, fav]);
        assert_eq!(lib.total_bytes(), 200);
    }
}
