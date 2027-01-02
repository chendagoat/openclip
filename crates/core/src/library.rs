use crate::{cloud::files, store, Error, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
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
    /// What was played, if openclip could tell.
    #[serde(default)]
    pub game: Option<String>,
    /// A highlight from Deathmatch that the player hasn't kept or deleted yet.
    #[serde(default)]
    pub undecided: bool,
}

impl Recording {
    /// Whether openclip made this by itself. The file's name says so, which a lost library or an
    /// older openclip can't undo.
    pub fn is_highlight(&self) -> bool {
        is_highlight(&self.path)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    next_id: u64,
    recordings: Vec<Recording>,
    /// The file was damaged, so favorites may be missing their star. Until the player has heard of
    /// that, no limit deletes anything.
    #[serde(default)]
    damaged: bool,
    /// The file was missing, and no recordings were in reach. If some turn up, they had one.
    #[serde(default)]
    lost: bool,
}

impl Index {
    /// What can be read of a damaged file. Goes by the names of the fields, so a part that is
    /// missing or odd costs only itself. Inside a title, the quotes around such a name are escaped.
    fn recovered(text: &str) -> Self {
        let mut recordings: Vec<Recording> = Vec::new();
        for fields in text.split("\"path\":").skip(1) {
            let Some(path) = store::first_value::<PathBuf>(fields) else { continue };
            if recordings.iter().any(|r| r.path == path) {
                continue;
            }
            let file = fs::metadata(&path).ok();
            let made = file.as_ref().and_then(|f| f.modified().ok()).map(DateTime::from);
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            recordings.push(Recording {
                // Numbers start over, and the thumbnails with them.
                id: recordings.len() as u64 + 1,
                title: store::field(fields, "title").unwrap_or(name),
                kind: store::field(fields, "kind").or_else(|| kind_of(&path)).unwrap_or(Kind::Clip),
                created_at: store::field(fields, "created_at").or(made).unwrap_or_else(Utc::now),
                duration_ms: store::field(fields, "duration_ms").unwrap_or(0),
                size_bytes: file
                    .map(|f| f.len())
                    .or_else(|| store::field(fields, "size_bytes"))
                    .unwrap_or(0),
                favorite: store::field(fields, "favorite").unwrap_or(false),
                game: store::field(fields, "game"),
                undecided: store::field(fields, "undecided").unwrap_or(false),
                path,
            });
        }
        log::warn!("recovered {} recordings from the damaged library", recordings.len());
        Self { next_id: 0, recordings, damaged: true, lost: false }
    }
}

/// The list of recordings, saved after every change.
#[derive(Debug)]
pub struct Library {
    file: PathBuf,
    index: Index,
}

impl Library {
    pub fn open(file: &Path) -> Result<Self> {
        let mut index = store::load_or_recover(file, Index::recovered)?;
        let after_last = index.recordings.iter().map(|r| r.id + 1).max().unwrap_or(1);
        index.next_id = index.next_id.max(after_last);
        let library = Self { file: file.to_owned(), index };
        if library.is_damaged() {
            // If this fails, the next start finds the file that was set aside.
            if let Err(e) = library.save() {
                log::warn!("could not save the recovered library: {e}");
            }
        }
        Ok(library)
    }

    pub fn is_empty(&self) -> bool {
        self.index.recordings.is_empty()
    }

    /// Whether stars may be missing because the file was damaged, and the player hasn't said yet
    /// that it may go on. Until then [`Self::enforce_limit`] deletes nothing.
    pub fn is_damaged(&self) -> bool {
        self.index.damaged
    }

    /// The file was missing or didn't have every recording, and their stars with it.
    pub fn set_damaged(&mut self) -> Result<()> {
        self.index.damaged = true;
        self.index.lost = false;
        self.save()
    }

    /// The file was missing, and nothing can tell yet whether it had anything in it.
    pub fn set_lost(&mut self) -> Result<()> {
        self.index.lost = true;
        self.save()
    }

    pub fn is_lost(&self) -> bool {
        self.index.lost
    }

    /// The player knows that stars may be missing, so limits apply again.
    pub fn accept(&mut self) -> Result<()> {
        let before = std::mem::replace(&mut self.index.damaged, false);
        let saved = self.save();
        if saved.is_err() {
            self.index.damaged = before;
        }
        saved
    }

    /// Recordings whose file is there, newest first. Missing files (an unplugged drive, say) keep
    /// their entry, so titles and favorites come back with them.
    pub fn list(&self) -> Vec<Recording> {
        // Reading a folder once is much faster than asking for every file in it.
        let mut folders: HashMap<&Path, Option<HashSet<OsString>>> = HashMap::new();
        let mut list = Vec::new();
        for r in &self.index.recordings {
            let (Some(folder), Some(name)) = (r.path.parent(), r.path.file_name()) else {
                continue;
            };
            let files = folders.entry(folder).or_insert_with(|| {
                let entries = fs::read_dir(folder).ok()?.flatten();
                let files = entries.filter(|e| e.file_type().is_ok_and(|t| t.is_file()));
                Some(files.map(|e| e.file_name()).collect())
            });
            // A network drive that is off takes long to say so, and would for every file.
            let Some(files) = files else { continue };
            if files.contains(name) || r.path.is_file() {
                list.push(r.clone());
            }
        }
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
        self.insert(path, kind, title, duration_ms, false, Utc::now())
    }

    /// Lists a highlight. One that is `undecided` waits for the player's answer.
    pub fn add_highlight(
        &mut self,
        path: &Path,
        title: &str,
        duration_ms: u64,
        undecided: bool,
    ) -> Result<Recording> {
        self.insert(path, Kind::Clip, title, duration_ms, undecided, Utc::now())
    }

    fn insert(
        &mut self,
        path: &Path,
        kind: Kind,
        title: &str,
        duration_ms: u64,
        undecided: bool,
        created_at: DateTime<Utc>,
    ) -> Result<Recording> {
        // A file has one entry, also if it was found in its folder just before this.
        self.index.recordings.retain(|r| r.path != path);
        let recording = Recording {
            id: self.index.next_id,
            path: path.to_owned(),
            title: title.to_owned(),
            kind,
            created_at,
            duration_ms,
            size_bytes: fs::metadata(path)?.len(),
            favorite: false,
            game: None,
            undecided,
        };
        self.index.next_id += 1;
        self.index.recordings.push(recording.clone());
        self.save()?;
        Ok(recording)
    }

    /// Lists a recording with everything that is known about it, under a number of its own. Its file
    /// may still have to arrive.
    pub fn restore(&mut self, recording: Recording) -> Result<Recording> {
        let recording = Recording { id: self.index.next_id, ..recording };
        self.index.recordings.retain(|r| r.path != recording.path);
        self.index.next_id += 1;
        self.index.recordings.push(recording.clone());
        self.save()?;
        Ok(recording)
    }

    /// Stops listing a recording and leaves its file alone.
    pub fn forget(&mut self, id: u64) -> Result<()> {
        self.index.recordings.retain(|r| r.id != id);
        self.save()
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

    /// Notes down what was played.
    pub fn set_game(&mut self, id: u64, game: Option<String>) -> Result<Recording> {
        if game.is_some() {
            self.get_mut(id)?.game = game;
            self.save()?;
        }
        self.get(id).cloned()
    }

    /// Keeps every highlight that was waiting for an answer.
    pub fn keep_undecided(&mut self) -> Result<()> {
        self.index.recordings.iter_mut().for_each(|r| r.undecided = false);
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

    /// What [`cleanup_plan`] says about this library.
    pub fn cleanup_plan(&self, limit: u64, highlights: bool) -> Vec<u64> {
        cleanup_plan(&self.list(), limit, highlights).iter().map(|r| r.id).collect()
    }

    /// Applies [`Self::cleanup_plan`] and returns what was deleted. That is nothing while
    /// [`Self::is_damaged`].
    pub fn enforce_limit(&mut self, limit: u64, highlights: bool) -> Vec<u64> {
        if self.is_damaged() {
            return Vec::new();
        }
        let mut plan = self.cleanup_plan(limit, highlights);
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
        // One without a length was listed, but that was lost with a damaged library.
        let listed: HashSet<PathBuf> = self
            .index
            .recordings
            .iter()
            .filter(|r| r.duration_ms > 0)
            .map(|r| r.path.clone())
            .collect();
        let mut strays = Vec::new();
        for path in entries.filter_map(|e| Some(e.ok()?.path())) {
            if kind_of(&path).is_none() || listed.contains(&path) {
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
        if let Some(known) = self.index.recordings.iter_mut().find(|r| r.path == path) {
            if known.duration_ms == 0 && duration_ms > 0 {
                known.duration_ms = duration_ms;
                self.save()?;
            }
            return Ok(());
        }
        let made = fs::metadata(path)?.modified()?;
        let title = path.file_stem().unwrap_or_default().to_string_lossy();
        self.insert(path, kind, &title, duration_ms, false, made.into())?;
        Ok(())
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

    /// Lets a test go over a limit without filling the drive.
    #[cfg(test)]
    pub(crate) fn pretend_size(&mut self, bytes: u64) {
        self.index.recordings.iter_mut().for_each(|r| r.size_bytes = bytes);
    }

    pub fn lists(&self, path: &Path) -> bool {
        self.index.recordings.iter().any(|r| r.path == path)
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

/// The month in a file's name, as in "2026-12".
pub(crate) fn month_of(path: &Path) -> Option<String> {
    read_name(path)?;
    Some(path.file_name()?.to_str()?.split_once(' ')?.1.get(..7)?.to_owned())
}

/// What kind of recording a file is, or `None` if openclip didn't make it. People have videos of
/// their own in the same folder, so only names that start the way openclip writes them count, such
/// as "Clip 2026-12-31 19-07-00 trim 1.mp4".
fn kind_of(path: &Path) -> Option<Kind> {
    Some(read_name(path)?.0)
}

/// "Clip 2026-12-31 19-07-00 highlight 1.mp4", perhaps with another number behind it from being
/// moved to where that name was taken. What is trimmed from one is the player's own clip.
pub(crate) fn is_highlight(path: &Path) -> bool {
    let Some((Kind::Clip, after)) = read_name(path) else { return false };
    after.strip_prefix(" highlight ").is_some_and(|number| {
        number.starts_with(|c: char| c.is_ascii_digit())
            && number.bytes().all(|b| b.is_ascii_digit() || b == b' ')
    })
}

/// Whether this is the name of a clip that was trimmed from another recording.
pub(crate) fn is_trim(path: &Path) -> bool {
    let Some((Kind::Clip, after)) = read_name(path) else { return false };
    after.rsplit_once(" trim ").is_some_and(|(_, n)| n.parse::<u32>().is_ok())
}

/// Whether openclip gives files names like this.
pub(crate) fn is_ours(path: &Path) -> bool {
    read_name(path).is_some()
}

/// The kind of recording that a file's name tells of, and what follows the time in it.
fn read_name(path: &Path) -> Option<(Kind, &str)> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(".mp4").filter(|s| !s.ends_with(".part"))?;
    // A copy, which someone may have laid into the folder by hand.
    if files::id_in(stem).is_some() {
        return None;
    }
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
    (is_time && (after.is_empty() || after.starts_with(' '))).then_some((kind, after))
}

/// What to delete from `list`, which is newest first, to get the highlights under `limit`, or
/// everything else: oldest first, never a favorite, and never the newest, so a save can't delete what
/// it just made. That is the last one listed too, because the clock may have been wrong. Highlights that nobody has said they want go before the others.
pub fn cleanup_plan(list: &[Recording], limit: u64, highlights: bool) -> Vec<&Recording> {
    let of_kind: Vec<_> = list.iter().filter(|r| r.is_highlight() == highlights).collect();
    let mut total: u64 = of_kind.iter().map(|r| r.size_bytes).sum();
    let last = of_kind.iter().map(|r| r.id).max();
    let may_go = |r: &&Recording| !r.favorite && Some(r.id) != last;
    let mut order: Vec<_> = of_kind.into_iter().skip(1).rev().filter(may_go).collect();
    order.sort_by_key(|r| !r.undecided);
    order.retain(|r| {
        let goes = total > limit;
        if goes {
            total -= r.size_bytes;
        }
        goes
    });
    order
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
    fn a_wrong_clock_does_not_cost_the_clip_that_was_just_saved() {
        let (dir, mut lib) = library();
        add(&dir, &mut lib, "a.mp4", 10);
        add(&dir, &mut lib, "b.mp4", 10);
        let new = add(&dir, &mut lib, "c.mp4", 10);
        lib.get_mut(new).unwrap().created_at = DateTime::UNIX_EPOCH;
        assert!(!lib.cleanup_plan(1, false).contains(&new));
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
        assert!(lib.cleanup_plan(400, false).is_empty());
        assert_eq!(lib.cleanup_plan(399, false), [old]);
        assert_eq!(lib.cleanup_plan(200, false), [old, mid]);
        assert_eq!(lib.enforce_limit(0, false), [old, mid]);
        assert_eq!(lib.list().iter().map(|r| r.id).collect::<Vec<_>>(), [new, fav]);
    }

    #[test]
    fn names_tell_highlights_from_clips() {
        for (after, expected) in [
            (" highlight 1", true),
            (" highlight 12", true),
            (" highlight 1 2", true),
            (" highlight 1 trim 1", false),
            (" highlight", false),
            (" highlight  ", false),
            (" highlights 1", false),
            (" trim 1", false),
            ("", false),
        ] {
            let name = format!("Clip 2026-12-31 19-07-00{after}.mp4");
            assert_eq!(is_highlight(Path::new(&name)), expected, "{name}");
        }
        assert!(!is_highlight(Path::new("Session 2026-12-31 19-07-00 highlight 1.mp4")));
        assert!(!is_highlight(Path::new("Clip 2026-12-31 19-07-00 highlight 1.part.mp4")));
    }

    fn highlight(dir: &TempDir, lib: &mut Library, n: u32, undecided: bool) -> u64 {
        let path = dir.path().join(format!("Clip 2026-12-31 19-07-00 highlight {n}.mp4"));
        fs::write(&path, [0; 100]).unwrap();
        lib.add_highlight(&path, "1 kill", 1000, undecided).unwrap().id
    }

    #[test]
    fn each_limit_is_for_its_own_kind() {
        let (dir, mut lib) = library();
        let clip = add(&dir, &mut lib, "Clip 2026-12-31 18-00-00.mp4", 100);
        let session = add(&dir, &mut lib, "Session 2026-12-31 18-30-00.mp4", 100);
        let first = highlight(&dir, &mut lib, 1, false);
        let second = highlight(&dir, &mut lib, 2, false);
        assert_eq!(lib.cleanup_plan(0, true), [first]);
        assert_eq!(lib.cleanup_plan(0, false), [clip]);
        assert!(lib.cleanup_plan(200, true).is_empty() && lib.cleanup_plan(200, false).is_empty());
        lib.enforce_limit(0, true);
        assert_eq!(lib.list().iter().map(|r| r.id).collect::<Vec<_>>(), [second, session, clip]);
    }

    #[test]
    fn undecided_highlights_go_first() {
        let (dir, mut lib) = library();
        let wanted = highlight(&dir, &mut lib, 1, false);
        let waiting = [2, 3].map(|n| highlight(&dir, &mut lib, n, true));
        highlight(&dir, &mut lib, 4, true);
        assert_eq!(lib.cleanup_plan(300, true), [waiting[0]]);
        assert_eq!(lib.cleanup_plan(0, true), [waiting[0], waiting[1], wanted]);
        lib.keep_undecided().unwrap();
        let lib = Library::open(&dir.path().join("library.json")).unwrap();
        assert_eq!(lib.cleanup_plan(300, true), [wanted]);
        assert!(lib.list().iter().all(|r| !r.undecided));
    }

    /// Three clips called "Title 0" to "Title 2", of which the first two are favorites, and the
    /// library's text.
    fn three() -> (TempDir, PathBuf, String) {
        let (dir, mut lib) = library();
        for n in 0..3 {
            let id = add(&dir, &mut lib, &format!("Clip 2026-12-31 19-07-0{n}.mp4"), 10);
            lib.rename(id, &format!("Title {n}")).unwrap();
            lib.set_favorite(id, n < 2).unwrap();
        }
        let file = dir.path().join("library.json");
        let text = fs::read_to_string(&file).unwrap();
        (dir, file, text)
    }

    fn stars(lib: &Library) -> Vec<(String, bool)> {
        let mut list: Vec<_> = lib.list().into_iter().map(|r| (r.title, r.favorite)).collect();
        list.sort();
        list
    }

    fn expected(stars: &[(&str, bool)]) -> Vec<(String, bool)> {
        stars.iter().map(|&(title, star)| (title.to_owned(), star)).collect()
    }

    #[test]
    fn recovers_what_can_be_read_of_a_damaged_library() {
        let all = expected(&[("Title 0", true), ("Title 1", true), ("Title 2", false)]);
        let (_dir, file, text) = three();
        let second = text.find("Title 1").unwrap();
        for (damaged, left) in [
            (text[..text.len() - 3].to_owned(), &all[..]),
            (format!("{text}}}"), &all[..]),
            (text.replace("next_id", "next?id"), &all[..]),
            (text.replace("\"clip\"", "\"from the future\""), &all[..]),
            (text.replacen("\"size_bytes\": 10", "\"size_bytes\": x", 1), &all[..]),
            (text[..second].to_owned(), &all[..1]),
            (format!("{}{}", &text[..second], "\0".repeat(400)), &all[..1]),
            (String::new(), &[]),
        ] {
            fs::write(&file, &damaged).unwrap();
            let lib = Library::open(&file).unwrap();
            assert!(lib.is_damaged(), "{damaged}");
            let mut found = stars(&lib);
            found.retain(|(title, _)| title.starts_with("Title"));
            assert_eq!(found, left, "{damaged}");
            let ids: HashSet<_> = lib.list().iter().map(|r| r.id).collect();
            assert_eq!(ids.len(), lib.list().len());
        }
    }

    #[test]
    fn recovers_a_library_that_is_no_longer_text() {
        let (_dir, file, text) = three();
        let mut bytes = text.into_bytes();
        let at = bytes.windows(7).position(|w| w == b"Title 2").unwrap();
        bytes[at] = 0xff;
        fs::write(&file, &bytes).unwrap();
        let lib = Library::open(&file).unwrap();
        let found = stars(&lib);
        assert_eq!(found[..2], expected(&[("Title 0", true), ("Title 1", true)]));
        assert_eq!(found.len(), 3);
        assert_eq!(fs::read(file.with_extension("json.corrupt")).unwrap(), bytes);
    }

    #[test]
    fn a_crash_right_after_setting_the_library_aside_loses_nothing() {
        let (_dir, file, text) = three();
        fs::write(file.with_extension("json.corrupt"), &text[..text.len() - 3]).unwrap();
        fs::remove_file(&file).unwrap();
        let lib = Library::open(&file).unwrap();
        assert!(lib.is_damaged());
        assert_eq!(stars(&lib).iter().filter(|(_, star)| *star).count(), 2);
    }

    #[test]
    fn a_library_from_0_1_0_keeps_everything() {
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("Clip 2026-12-31 19-07-00.mp4");
        fs::write(&clip, "x").unwrap();
        let (file, path) = (dir.path().join("library.json"), serde_json::to_string(&clip).unwrap());
        let text = format!(
            r#"{{"next_id":8,"recordings":[{{"id":7,"path":{path},"title":"My ace","kind":"clip",
            "created_at":"2026-12-31T19:07:00Z","duration_ms":30000,"size_bytes":1,"favorite":true}}]}}"#
        );
        fs::write(&file, text).unwrap();
        let mut library = Library::open(&file).unwrap();
        library.forget_foreign().unwrap();
        library.rename(7, "My ace!").unwrap();
        let list = Library::open(&file).unwrap().list();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].id, list[0].title.as_str(), list[0].favorite), (7, "My ace!", true));
        assert!(list[0].game.is_none() && !list[0].undecided && !list[0].is_highlight());
    }
}
