//! Keeps copies of clips in the player's own storage, and gets them back. While that is on, no limit
//! deletes anything.

use super::{lock, Controller};
use crate::{
    cloud::{
        files::{self, Sums},
        folder::{self, Folder},
        info::{self, Info},
        record::{Clip, Limits, Record, State, Unsent},
        Extension, Storage, Stored,
    },
    library::{self, Kind, Recording},
    moving,
    settings::Settings,
    shrink::Cancel,
    Error, Result,
};
use chrono::{DateTime, Local, Utc};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc, Arc, Mutex, MutexGuard, TryLockError,
    },
    time::{Duration, Instant, UNIX_EPOCH},
};

/// How long the question before deleting waits for the storage.
const LOOK_AT_MOST: Duration = Duration::from_secs(4);
/// After something went wrong, before it is tried again.
const TRY_AGAIN: Duration = Duration::from_secs(60);
/// Stays free wherever openclip puts a copy, so that it isn't what fills a drive up.
const LEAVE_FREE: u64 = 500_000_000;

/// A recording in a file as it is now: where, how large, and when it was written.
type Seen = (PathBuf, u64, i64);

#[derive(Debug)]
pub(super) struct Copies {
    pub record: Mutex<Record>,
    sending: Mutex<Option<Sending>>,
    /// Held while something is sent, and while the recordings are moved.
    turn: Mutex<()>,
    paused: AtomicBool,
    /// Which ones failed, and when.
    failed: Mutex<HashMap<String, Instant>>,
    /// Why nothing can be sent at all.
    problem: Mutex<Option<Problem>>,
    /// Files that are as large as a copy but were found to be something else.
    others: Mutex<HashSet<Seen>>,
    /// Somebody has seen a recording that may have a copy or not.
    unsure: AtomicBool,
}

#[derive(Debug, Clone)]
struct Sending {
    id: String,
    cancel: Arc<Cancel>,
    done: f64,
}

#[derive(Debug)]
struct Problem {
    text: String,
    /// Until it is time to try again.
    since: Option<Instant>,
}

/// What is known about the copy of a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Waiting,
    Sending,
    Copied,
    Gone,
    Unsure,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Marked {
    pub state: Mark,
    pub checked_at: Option<DateTime<Utc>>,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LookUp {
    /// No extension is on.
    Off,
    /// A whole copy was there just now.
    Whole,
    Unsure,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ExtensionStatus {
    pub on: Option<Extension>,
    /// openclip no longer knows which one was on. Nothing is deleted until the player says.
    pub lost: bool,
    /// A newer openclip has set it up.
    pub newer: bool,
    pub folder: Option<PathBuf>,
    /// The copies are on the same drive as the recordings, so both can be lost at once.
    pub same_drive: bool,
    pub limits: Option<Limits>,
    pub waiting: usize,
    pub copied: usize,
    /// How far along the one that is being sent is, from 0 to 1.
    pub sending: Option<f64>,
    pub paused: bool,
    pub problem: Option<String>,
}

/// A clip in the storage.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StoredCopy {
    pub id: String,
    pub title: String,
    pub favorite: bool,
    pub highlight: bool,
    pub game: Option<String>,
    pub recorded_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub size_bytes: u64,
    /// The recording on this computer, if it is known to be the same.
    pub here: Option<u64>,
    /// There is information about it, but no video of the right size.
    pub missing: bool,
}

impl Copies {
    pub fn open(data_dir: &Path) -> Self {
        Self {
            record: Mutex::new(Record::open(&data_dir.join("cloud.json"))),
            sending: Mutex::default(),
            turn: Mutex::default(),
            paused: AtomicBool::default(),
            failed: Mutex::default(),
            problem: Mutex::default(),
            others: Mutex::default(),
            unsure: AtomicBool::new(true),
        }
    }

    /// Keeps anything from being sent until what it returns is dropped. Whatever is on its way now
    /// starts over later.
    fn hold(&self) -> MutexGuard<'_, ()> {
        loop {
            match self.turn.try_lock() {
                Ok(turn) => return turn,
                Err(TryLockError::Poisoned(e)) => return e.into_inner(),
                Err(TryLockError::WouldBlock) => {}
            }
            // Each time, because the next one may have begun.
            self.stop_sending();
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Returns whether there was something to stop.
    fn stop_sending(&self) -> bool {
        let sending = lock(&self.sending);
        sending.as_ref().inspect(|s| s.cancel.cancel()).is_some()
    }

    fn forget_failures(&self) {
        lock(&self.failed).clear();
        if let Some(problem) = &mut *lock(&self.problem) {
            problem.since = None;
        }
    }
}

/// How a recording and the record go together.
enum Match {
    Sure(Box<Clip>),
    /// Only its checksum can tell.
    Maybe,
    No,
}

impl Controller {
    /// Whether there is any sign of an extension. Then no limit may delete anything.
    pub(super) fn has_extension(&self) -> bool {
        self.settings().extension.is_some() || lock(&self.copies.record).is_any()
    }

    /// Brings the two places that say so together, after a crash or an older openclip.
    pub(super) fn settle_extension(&self) -> Result<()> {
        let settings = self.settings();
        let on = {
            let mut record = lock(&self.copies.record);
            if record.extension().is_none() {
                if settings.extension.is_some() && !record.is_any() {
                    log::warn!("the record of copies is missing");
                    record.set_lost()?;
                }
                return Ok(());
            }
            let kept = record.limits().unwrap_or_default();
            // Somebody may have set one in an older openclip, which only knows those.
            let or_kept = |now, kept| if now > 0 { now } else { kept };
            record.set_limits(Some(Limits {
                storage_gb: or_kept(settings.storage_limit_gb, kept.storage_gb),
                highlight_gb: or_kept(settings.highlight_limit_gb, kept.highlight_gb),
            }))?;
            record.extension()
        };
        let limits = (settings.storage_limit_gb, settings.highlight_limit_gb);
        if settings.extension != on || limits != (0, 0) {
            self.note(|s| set_aside_limits(s, on))?;
        }
        Ok(())
    }

    /// Fails if recordings and copies would end up in each other's folder.
    pub(super) fn check_recordings_dir(&self, dir: &Path) -> Result<()> {
        let record = lock(&self.copies.record);
        match record.folder().filter(|_| record.extension().is_some()) {
            Some((picked, _)) if overlap(&picked.join(folder::NAME), dir) => Err(Error::SameFolder),
            _ => Ok(()),
        }
    }

    /// Keeps copies in a folder from now on. What is in it already is found again.
    pub fn turn_on_folder(&self, picked: &Path) -> Result<()> {
        if lock(&self.copies.record).is_locked() {
            return Err(Error::NewerRecord);
        }
        if overlap(&picked.join(folder::NAME), &self.recordings_dir()) {
            return Err(Error::SameFolder);
        }
        let _turn = self.copies.hold();
        let account = Folder::set_up(picked)?;
        let storage = Folder::new(picked, &account);
        let found = info::gather(&storage, storage.list()?)?;
        let settings = self.settings();
        let limits = {
            let mut record = lock(&self.copies.record);
            let kept = record.limits().unwrap_or_default();
            let or_kept = |now, kept| if now > 0 { now } else { kept };
            let limits = Limits {
                storage_gb: or_kept(settings.storage_limit_gb, kept.storage_gb),
                highlight_gb: or_kept(settings.highlight_limit_gb, kept.highlight_gb),
            };
            record.turn_on(picked, &account, limits)?;
            limits
        };
        log::info!("an extension is on");
        self.note(|s| set_aside_limits(s, Some(Extension::Folder)))?;
        debug_assert_eq!(lock(&self.copies.record).limits(), Some(limits));
        self.copies.forget_failures();
        *lock(&self.copies.problem) = None;
        lock(&self.copies.others).clear();
        self.recognize(found)
    }

    /// Notes down the copies that may be of recordings here. Whether they are is looked at later.
    fn recognize(&self, found: Vec<info::Found>) -> Result<()> {
        let sizes: HashSet<u64> = self.recordings().iter().map(|r| r.size_bytes).collect();
        let mut record = lock(&self.copies.record);
        let new = found.into_iter().filter(|f| {
            !f.videos.is_empty()
                && sizes.contains(&f.info.sums.bytes)
                && record.clip(&f.info.id).is_none()
        });
        let new: Vec<_> = new
            .map(|f| Clip {
                place: Some(place_of(&f)),
                path: PathBuf::new(),
                size: f.info.sums.bytes,
                modified_ms: NEVER,
                sums: Some(f.info.sums),
                id: f.info.id,
                state: State::Waiting,
                problem: None,
                checked_at: None,
                unsent: None,
            })
            .collect();
        record.add(new)
    }

    /// The copies stay where they are. The limits stay off until the player sets one again.
    pub fn turn_off_extension(&self) -> Result<()> {
        let _turn = self.copies.hold();
        if lock(&self.copies.record).is_locked() {
            return Err(Error::NewerRecord);
        }
        // In this order, so that after a crash in between it is still on.
        self.note(|s| {
            s.extension = None;
            (s.storage_limit_deletes, s.highlight_limit_deletes) = (false, false);
        })?;
        lock(&self.copies.record).turn_off()?;
        *lock(&self.copies.problem) = None;
        log::info!("the extension is off");
        Ok(())
    }

    /// The settings with the limits that the player has set, even while they are set aside.
    pub fn shown_settings(&self) -> Settings {
        self.with_shown_limits(self.settings())
    }

    pub(super) fn with_shown_limits(&self, mut settings: Settings) -> Settings {
        let record = lock(&self.copies.record);
        if let Some(limits) = record.limits().filter(|_| record.extension().is_some()) {
            settings.storage_limit_gb = limits.storage_gb;
            settings.highlight_limit_gb = limits.highlight_gb;
        }
        settings
    }

    /// Takes the limits out of settings that are about to be saved, if they have to be set aside.
    pub(super) fn set_limits_aside(&self, new: &mut Settings, old: &Settings) -> Result<()> {
        let mut record = lock(&self.copies.record);
        let (storage_gb, highlight_gb) = (new.storage_limit_gb, new.highlight_limit_gb);
        if record.extension().is_some() {
            set_aside_limits(new, old.extension);
            return record.set_limits(Some(Limits { storage_gb, highlight_gb }));
        }
        // Once the player has set one again, nobody has to be told what it was.
        if let Some(kept) = record.limits().filter(|_| !record.is_any()) {
            let left = Limits {
                storage_gb: if storage_gb > 0 { 0 } else { kept.storage_gb },
                highlight_gb: if highlight_gb > 0 { 0 } else { kept.highlight_gb },
            };
            return record.set_limits(Some(left).filter(|l| *l != Limits::default()));
        }
        Ok(())
    }

    pub fn extension_status(&self) -> ExtensionStatus {
        let sending = lock(&self.copies.sending).as_ref().map(|s| s.done);
        let problem = lock(&self.copies.problem).as_ref().map(|p| p.text.clone());
        let recordings_dir = self.recordings_dir();
        let record = lock(&self.copies.record);
        let on = record.extension();
        let count = |state| record.clips().iter().filter(|c| c.state == state).count();
        let folder = on.and(record.folder()).map(|(picked, _)| picked.to_owned());
        ExtensionStatus {
            on,
            lost: record.is_lost(),
            newer: record.is_locked(),
            same_drive: folder.as_ref().is_some_and(|f| same_drive(f, &recordings_dir)),
            folder,
            limits: record.limits(),
            waiting: on.map_or(0, |_| count(State::Waiting)),
            copied: on.map_or(0, |_| count(State::Copied)),
            sending,
            paused: self.copies.paused.load(SeqCst),
            problem: on
                .and(problem.or_else(|| record.clips().iter().find_map(|c| c.problem.clone()))),
        }
    }

    /// What to say about the copy of each recording. Nothing if it has none.
    pub fn copy_marks(&self, list: &[Recording]) -> HashMap<u64, Marked> {
        let sending = lock(&self.copies.sending).as_ref().map(|s| s.id.clone());
        let clips = {
            let record = lock(&self.copies.record);
            if record.extension().is_none() || record.clips().is_empty() {
                return HashMap::new();
            }
            record.clips().to_vec()
        };
        let by_size = by_size(&clips);
        let marked = list.iter().filter_map(|r| {
            let mark = match self.match_among(by_size.get(&r.size_bytes)?, r) {
                Match::No => return None,
                Match::Maybe => {
                    self.copies.unsure.store(true, SeqCst);
                    Marked { state: Mark::Unsure, checked_at: None, problem: None }
                }
                Match::Sure(clip) => Marked {
                    state: match clip.state {
                        _ if sending.as_ref() == Some(&clip.id) => Mark::Sending,
                        State::Waiting => Mark::Waiting,
                        State::Copied => Mark::Copied,
                        State::Gone => Mark::Gone,
                        State::Unsure => Mark::Unsure,
                    },
                    checked_at: clip.checked_at,
                    problem: clip.problem,
                },
            };
            Some((r.id, mark))
        });
        marked.collect()
    }

    fn match_clip(&self, r: &Recording) -> Match {
        let record = lock(&self.copies.record);
        let as_large = record.clips().iter().filter(|c| c.size == r.size_bytes);
        let as_large: Vec<Clip> = as_large.cloned().collect();
        drop(record);
        self.match_among(&as_large.iter().collect::<Vec<_>>(), r)
    }

    /// The clip of the record that a recording surely is, before the recording is moved.
    pub(super) fn clip_before_move(&self, r: &Recording) -> Option<String> {
        match self.match_clip(r) {
            Match::Sure(clip) => Some(clip.id),
            _ => None,
        }
    }

    /// Keeps the two together. The name can be another one now, and some drives round the time.
    pub(super) fn clip_was_moved(&self, id: &str, to: &Path) {
        let Some(seen) = see(to) else { return };
        let noted =
            lock(&self.copies.record).change(id, |c| (c.path, c.size, c.modified_ms) = seen);
        if let Err(e) = noted {
            log::warn!("could not note down where a clip with a copy went: {e}");
        }
    }

    fn match_among(&self, as_large: &[&Clip], r: &Recording) -> Match {
        if as_large.is_empty() {
            return Match::No;
        }
        let Some(seen) = see(&r.path) else { return Match::No };
        let same = as_large.iter().find(|c| {
            (c.size, c.modified_ms) == (seen.1, seen.2) && c.path.file_name() == r.path.file_name()
        });
        match same {
            Some(clip) => Match::Sure(Box::new((*clip).clone())),
            None if lock(&self.copies.others).contains(&seen) => Match::No,
            None => Match::Maybe,
        }
    }

    /// The same, but sure. Reads the whole file if it has to.
    fn settle(&self, r: &Recording, cancel: &Cancel) -> Result<Option<Clip>> {
        match self.match_clip(r) {
            Match::Sure(clip) => return Ok(Some(*clip)),
            Match::No => return Ok(None),
            Match::Maybe => {}
        }
        let seen = see(&r.path).ok_or(Error::NotFound)?;
        let sums = files::sums(&r.path, cancel, |_| ())?;
        let mut record = lock(&self.copies.record);
        let same = record.clips().iter().find(|c| match &c.sums {
            Some(known) => *known == sums,
            // It was still waiting when the file's time changed.
            None => c.path == r.path && c.size == seen.1,
        });
        // One that another file here has already stays with that file.
        let taken = |c: &Clip| {
            c.path != r.path && see(&c.path).is_some_and(|s| (s.1, s.2) == (c.size, c.modified_ms))
        };
        let Some(id) = same.filter(|c| !taken(c)).map(|c| c.id.clone()) else {
            lock(&self.copies.others).insert(seen);
            return Ok(None);
        };
        record.change(&id, |c| {
            (c.path, c.size, c.modified_ms) = seen;
            c.sums = Some(sums);
        })?;
        Ok(record.clip(&id).cloned())
    }

    /// Chooses clips to be copied, or to be looked at again. Returns how many that is now.
    pub fn back_up(&self, ids: &[u64]) -> Result<usize> {
        if lock(&self.copies.record).extension().is_none() {
            return Err(Error::NoExtension);
        }
        let (mut new, mut again) = (Vec::new(), HashSet::new());
        for &id in ids {
            let r = self.recording(id)?;
            // Hours of video. Those need to go on after a restart first.
            if r.kind == Kind::Session {
                continue;
            }
            if let Some(clip) = self.settle(&r, &Cancel::default())? {
                again.insert(clip.id);
                continue;
            }
            let Some((path, size, modified_ms)) = see(&r.path) else { continue };
            new.push(Clip {
                // Written down before anything is sent, so that no try can make a second copy.
                id: files::permanent_id()?,
                path,
                size,
                modified_ms,
                sums: None,
                place: None,
                state: State::Waiting,
                problem: None,
                checked_at: None,
                unsent: None,
            });
        }
        let count = new.len() + again.len();
        let mut record = lock(&self.copies.record);
        if !new.is_empty() {
            record.add(new)?;
        }
        if !again.is_empty() {
            record.change_all(|c| {
                if again.contains(&c.id) {
                    (c.state, c.problem) = (State::Waiting, None);
                }
            })?;
        }
        drop(record);
        self.copies.forget_failures();
        Ok(count)
    }

    /// Takes one clip, or all of them, out of what waits to be copied.
    pub fn cancel_back_up(&self, id: Option<u64>) -> Result<()> {
        let only = match id {
            Some(id) => match self.match_clip(&self.recording(id)?) {
                Match::Sure(clip) => Some(clip.id),
                _ => return Ok(()),
            },
            None => None,
        };
        let waits = {
            let mut record = lock(&self.copies.record);
            let waits = |c: &Clip| {
                c.state == State::Waiting && only.as_ref().is_none_or(|only| *only == c.id)
            };
            let dropped: Vec<_> = record.clips().iter().filter(|c| waits(c)).cloned().collect();
            record.keep_only(|c| !waits(c) || c.checked_at.is_some())?;
            if !dropped.iter().all(|c| c.checked_at.is_none()) {
                record.change_all(|c| {
                    if waits(c) {
                        (c.state, c.problem) = (State::Unsure, None);
                    }
                })?;
            }
            dropped
        };
        for clip in waits {
            self.stop_sending(&clip);
        }
        Ok(())
    }

    fn stop_sending(&self, clip: &Clip) {
        match &*lock(&self.copies.sending) {
            Some(sending) if sending.id == clip.id => return sending.cancel.cancel(),
            _ => {}
        }
        if let (Some(place), Ok(storage)) = (&clip.place, self.storage()) {
            let _ = storage.tidy(folder_of(place), &clip.id);
        }
    }

    pub fn pause_copies(&self, paused: bool) {
        self.copies.paused.store(paused, SeqCst);
    }

    /// For good, because openclip closes. Waits for a moment until the one on its way is tidied up.
    pub fn stop_copies(&self, at_most: Duration) {
        self.pause_copies(true);
        let since = Instant::now();
        while self.copies.stop_sending() && since.elapsed() < at_most {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The player doesn't want to wait for the next try.
    pub fn retry_copies(&self) {
        self.copies.forget_failures();
    }

    /// Called with what the library says about a recording since its title or star changed.
    pub(super) fn note_change(&self, id: u64) {
        let noted = (|| {
            if lock(&self.copies.record).clips().is_empty() {
                return Ok(());
            }
            let r = self.recording(id)?;
            let Some(clip) = self.settle(&r, &Cancel::default())? else { return Ok(()) };
            let unsent = Some(Unsent { title: r.title, favorite: r.favorite });
            lock(&self.copies.record).change(&clip.id, |c| c.unsent = unsent)
        })();
        if let Err(e) = noted {
            log::warn!("a change was not noted for the copy: {e}");
        }
    }

    /// What is known about a recording's copy, to be given to [`Self::note_deleted`] afterwards.
    pub(super) fn copy_of(&self, id: u64) -> Option<Clip> {
        match self.match_clip(&self.recording(id).ok()?) {
            Match::Sure(clip) => Some(*clip),
            _ => None,
        }
    }

    /// The copy of a deleted recording stays, and the record of it. One that was never finished goes.
    pub(super) fn note_deleted(&self, clip: Option<Clip>) {
        let Some(clip) = clip else { return };
        self.stop_sending(&clip);
        let mut record = lock(&self.copies.record);
        let noted = if clip.checked_at.is_none() && clip.state == State::Waiting {
            record.keep_only(|c| c.id != clip.id)
        } else {
            // Whatever gets this name next is something else.
            record.change(&clip.id, |c| {
                c.modified_ms = NEVER;
                if c.state == State::Waiting {
                    c.state = State::Unsure;
                }
            })
        };
        if let Err(e) = noted {
            log::warn!("it was not noted that a copied clip is gone here: {e}");
        }
    }

    /// Keeps anything from being sent for as long as what it returns is there.
    pub(super) fn hold_copies(&self) -> MutexGuard<'_, ()> {
        self.copies.hold()
    }

    fn storage(&self) -> Result<Arc<dyn Storage>> {
        let record = lock(&self.copies.record);
        match (record.extension(), record.folder()) {
            (Some(Extension::Folder), Some((picked, account))) => {
                Ok(Arc::new(Folder::new(picked, account)))
            }
            _ => Err(Error::NoExtension),
        }
    }

    /// Does one thing that waits, and returns whether there was any. To be called again and again.
    /// While `hold` says so, it stands still. `progress` gets how far the one clip is, from 0 to 1.
    pub fn work_on_copies(&self, hold: &dyn Fn() -> bool, progress: &dyn Fn(f64)) -> bool {
        let Ok(_turn) = self.copies.turn.try_lock() else { return false };
        // Before asking whether to hold, which takes longer. Most players have none.
        if lock(&self.copies.record).extension().is_none() {
            return false;
        }
        if self.copies.paused.load(SeqCst) || hold() {
            return false;
        }
        let waits = |since: Option<Instant>| since.is_some_and(|s| s.elapsed() < TRY_AGAIN);
        if waits(lock(&self.copies.problem).as_ref().and_then(|p| p.since)) {
            return false;
        }
        let cancel = Arc::new(Cancel::default());
        let next = {
            let record = lock(&self.copies.record);
            if record.extension().is_none() {
                return false;
            }
            let failed = lock(&self.copies.failed);
            let ready = |c: &&Clip| {
                (c.state == State::Waiting || c.unsent.is_some())
                    && !waits(failed.get(&c.id).copied())
            };
            let next = record.clips().iter().find(ready).cloned();
            if let Some(clip) = &next {
                // Together with the record, so that nobody can take it out in between.
                let (id, cancel) = (clip.id.clone(), cancel.clone());
                *lock(&self.copies.sending) = Some(Sending { id, cancel, done: 0.0 });
            }
            next
        };
        let Some(clip) = next else { return self.settle_next() };
        let hold = || self.copies.paused.load(SeqCst) || hold();
        let done = match clip.state {
            State::Waiting => self.copy_out(&clip, &cancel, &hold, progress),
            _ => self.send_change(&clip),
        };
        *lock(&self.copies.sending) = None;
        match done {
            Ok(()) => *lock(&self.copies.problem) = None,
            Err(Error::Cancelled) => {}
            Err(e) => {
                log::warn!("a copy was not made: {e}");
                let (text, now) = (e.to_string(), Instant::now());
                if matches!(e, Error::NoStorage) {
                    *lock(&self.copies.problem) = Some(Problem { text, since: Some(now) });
                } else {
                    lock(&self.copies.failed).insert(clip.id.clone(), now);
                    let noted =
                        lock(&self.copies.record).change(&clip.id, |c| c.problem = Some(text));
                    if let Err(e) = noted {
                        log::warn!("nor could that be noted: {e}");
                    }
                }
            }
        }
        true
    }

    /// Finds out whether one recording is the one that a copy is of.
    fn settle_next(&self) -> bool {
        if !self.copies.unsure.swap(false, SeqCst) {
            return false;
        }
        let maybe = |r: &Recording| matches!(self.match_clip(r), Match::Maybe);
        let Some(r) = self.recordings().into_iter().find(maybe) else { return false };
        if let Err(e) = self.settle(&r, &Cancel::default()) {
            log::warn!("a recording could not be compared with its copy: {e}");
            return false;
        }
        self.copies.unsure.store(true, SeqCst);
        true
    }

    /// The recording that a clip of the record is, if it is still there.
    fn recording_of(&self, clip: &Clip, cancel: &Cancel) -> Result<Option<Recording>> {
        for r in self.recordings() {
            if r.size_bytes == clip.size
                && self.settle(&r, cancel)?.is_some_and(|found| found.id == clip.id)
            {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }

    fn copy_out(
        &self,
        clip: &Clip,
        cancel: &Cancel,
        hold: &dyn Fn() -> bool,
        progress: &dyn Fn(f64),
    ) -> Result<()> {
        let id = &clip.id;
        let change = |f: &dyn Fn(&mut Clip)| lock(&self.copies.record).change(id, f);
        let storage = self.storage()?;
        let Some(r) = self.recording_of(clip, cancel)? else {
            // There is nothing to copy any more.
            if clip.checked_at.is_none() {
                return lock(&self.copies.record).keep_only(|c| c.id != *id);
            }
            return change(&|c| (c.state, c.problem) = (State::Unsure, None));
        };
        let sums = match &clip.sums {
            Some(sums) => sums.clone(),
            None => files::sums(&r.path, cancel, |_| wait_while(hold, cancel))?,
        };
        let place = match &clip.place {
            Some(place) => place.clone(),
            None => place_for(&r, id),
        };
        change(&|c| (c.sums, c.place) = (Some(sums.clone()), Some(place.clone())))?;

        let folder = folder_of(&place);
        storage.tidy(folder, id)?;
        let files = storage.find(folder, id)?;
        // Not once more if an earlier try got that far, or if it was only to be checked.
        if !has_whole(&*storage, &files, &sums, cancel)? {
            check_room(storage.room()?, sums.bytes)?;
            let mut done = 0;
            let mut report = |bytes| {
                wait_while(hold, cancel);
                done += bytes;
                let part = (done as f64 / sums.bytes.max(1) as f64).min(1.0);
                if let Some(sending) = &mut *lock(&self.copies.sending) {
                    sending.done = part;
                }
                progress(part);
            };
            storage.send(&r.path, &format!("{place}.mp4"), &sums, cancel, &mut report)?;
        }
        cancel.check()?;
        if !files.iter().any(|f| f.name().ends_with(".jpg")) {
            // Only for looks, so the clip doesn't wait for it.
            let sent = self
                .thumbnail(r.id)
                .and_then(|image| storage.write(&format!("{place}.jpg"), &fs::read(image)?));
            if let Err(e) = sent {
                log::info!("a copy has no thumbnail: {e}");
            }
        }
        cancel.check()?;
        // Last, because only with this the copy counts.
        let now = self.recording(r.id).unwrap_or(r);
        if info::newest(&*storage, id, files)?.is_none() {
            let info = Info {
                format: info::FORMAT,
                id: id.clone(),
                number: 1,
                changed_at: Utc::now(),
                title: now.title.clone(),
                favorite: now.favorite,
                kind: now.kind,
                highlight: now.is_highlight(),
                undecided: now.undecided,
                game: now.game.clone(),
                recorded_at: now.created_at,
                duration_ms: now.duration_ms,
                sums,
                file: now.path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                more: Default::default(),
            };
            write_info(&*storage, &place, &info)?;
        }
        log::info!("a clip was copied");
        change(&|c| {
            (c.state, c.problem, c.checked_at) = (State::Copied, None, Some(Utc::now()));
        })
    }

    /// Writes another title or star next to a copy.
    fn send_change(&self, clip: &Clip) -> Result<()> {
        let (Some(unsent), Some(place)) = (&clip.unsent, &clip.place) else { return Ok(()) };
        let storage = self.storage()?;
        let files = storage.find(folder_of(place), &clip.id)?;
        let newest = info::newest(&*storage, &clip.id, files)?.map(|found| found.info);
        let same = |i: &Info| i.title == unsent.title && i.favorite == unsent.favorite;
        match newest {
            // What a newer openclip has written isn't for this one to change.
            Some(info) if info.format <= info::FORMAT && !same(&info) => {
                let changed = Info {
                    number: info.number + 1,
                    changed_at: Utc::now(),
                    title: unsent.title.clone(),
                    favorite: unsent.favorite,
                    ..info
                };
                write_info(&*storage, place, &changed)?;
            }
            _ => {}
        }
        lock(&self.copies.record).change(&clip.id, |c| {
            if c.unsent.as_ref() == Some(unsent) {
                c.unsent = None; // it may have changed again in the meantime
            }
        })
    }

    /// Asks the storage itself whether there is a whole copy of a recording, for the question before
    /// it is deleted. What is written down isn't enough. Takes a few seconds at most.
    pub fn look_up(&self, id: u64) -> LookUp {
        if lock(&self.copies.record).extension().is_none() {
            return LookUp::Off;
        }
        let since = Instant::now();
        let cancel = Arc::new(Cancel::default());
        let (Ok(r), Ok(storage)) = (self.recording(id), self.storage()) else {
            return LookUp::Unsure;
        };
        let Ok(Some(clip)) = self.settle(&r, &cancel) else { return LookUp::Unsure };
        let (Some(place), Some(sums)) = (clip.place, clip.sums) else { return LookUp::Unsure };
        let (answer, answered) = mpsc::channel();
        let (stop, permanent) = (cancel.clone(), clip.id.clone());
        // By itself, because a drive that doesn't answer can't be interrupted.
        std::thread::spawn(move || {
            let _ = answer.send((|| {
                let files = storage.find(folder_of(&place), &permanent)?;
                let whole = has_whole(&*storage, &files, &sums, &stop)?;
                let found = info::newest(&*storage, &permanent, files)?;
                Ok::<_, Error>(match found {
                    Some(_) if whole => State::Copied,
                    Some(found) if found.videos.is_empty() => State::Gone,
                    _ => State::Unsure,
                })
            })());
        });
        let found = answered.recv_timeout(LOOK_AT_MOST.saturating_sub(since.elapsed()));
        cancel.cancel();
        let Ok(Ok(state)) = found else { return LookUp::Unsure };
        let noted = lock(&self.copies.record).change(&clip.id, |c| {
            if c.state == State::Waiting {
                return; // it is on its way again
            }
            c.state = state;
            if state == State::Copied {
                c.checked_at = Some(Utc::now());
            }
        });
        if let Err(e) = noted {
            log::warn!("what was found of a copy could not be noted: {e}");
        }
        if state == State::Copied {
            LookUp::Whole
        } else {
            LookUp::Unsure
        }
    }

    /// Everything in the storage, newest first.
    pub fn copies(&self) -> Result<Vec<StoredCopy>> {
        let (storage, began) = (self.storage()?, Utc::now());
        let found = info::gather(&*storage, storage.list()?)?;
        self.note_missing(&found, began)?;
        let (clips, recordings) = (lock(&self.copies.record).clips().to_vec(), self.recordings());
        let by_size = by_size(&clips);
        let here: HashMap<String, u64> = recordings
            .iter()
            .filter_map(|r| match self.match_among(by_size.get(&r.size_bytes)?, r) {
                Match::Sure(clip) => Some((clip.id, r.id)),
                _ => None,
            })
            .collect();
        let unsent: HashMap<&str, &Unsent> =
            clips.iter().filter_map(|c| Some((c.id.as_str(), c.unsent.as_ref()?))).collect();
        let mut list: Vec<_> = found
            .into_iter()
            .map(|f| {
                let info = with_unsent(
                    f.info,
                    unsent
                        .get(
                            f.videos
                                .first()
                                .map_or("", |v| files::id_in(v.name()).unwrap_or_default()),
                        )
                        .copied(),
                );
                StoredCopy {
                    here: here.get(&info.id).copied(),
                    missing: f.videos.is_empty(),
                    title: shown_title(&info),
                    id: info.id,
                    favorite: info.favorite,
                    highlight: info.highlight,
                    game: info.game,
                    recorded_at: info.recorded_at,
                    duration_ms: info.duration_ms,
                    size_bytes: info.sums.bytes,
                }
            })
            .collect();
        list.sort_by_key(|c| std::cmp::Reverse(c.recorded_at));
        Ok(list)
    }

    /// Corrects the record by what was found in the whole storage since `began`.
    fn note_missing(&self, found: &[info::Found], began: DateTime<Utc>) -> Result<()> {
        let there: HashSet<&str> =
            found.iter().filter(|f| !f.videos.is_empty()).map(|f| f.info.id.as_str()).collect();
        let corrected = |c: &Clip| match c.state {
            // One that arrived while it was being looked for isn't missing.
            State::Copied if c.checked_at.is_some_and(|at| at > began) => None,
            State::Copied if !there.contains(c.id.as_str()) => Some(State::Gone),
            State::Gone if there.contains(c.id.as_str()) => Some(State::Waiting), // to be checked
            _ => None,
        };
        let mut record = lock(&self.copies.record);
        if record.clips().iter().all(|c| corrected(c).is_none()) {
            return Ok(());
        }
        record.change_all(|c| c.state = corrected(c).unwrap_or(c.state))
    }

    /// Puts a copy back among the recordings, as it was. One that is here already is only returned.
    pub fn get_back(&self, id: &str, cancel: &Cancel, progress: &dyn Fn(f64)) -> Result<Recording> {
        let _alone = self.export()?;
        let storage = self.storage()?;
        let mut files = storage.list()?;
        files.retain(|f| files::id_in(f.name()) == Some(id));
        let found = info::newest(&*storage, id, files)?.ok_or(Error::NotFound)?;
        let known = lock(&self.copies.record).clip(id).cloned();
        let info = with_unsent(found.info.clone(), known.as_ref().and_then(|c| c.unsent.as_ref()));
        for r in self.recordings().into_iter().filter(|r| r.size_bytes == info.sums.bytes) {
            let same = match self.match_clip(&r) {
                Match::Sure(clip) => clip.id == id,
                _ => files::sums(&r.path, cancel, |_| ())?.sha256 == info.sums.sha256,
            };
            if same {
                return Ok(r);
            }
        }
        check_room(self.free_space(), info.sums.bytes)?;
        let dir = self.recordings_dir();
        fs::create_dir_all(&dir)?;
        let temporary = dir.join(files::temporary(id));
        let fetched = fetch_whole(&*storage, &found, &temporary, cancel, progress)
            .and_then(|()| self.take_in(&temporary, &dir, &info));
        let r = fetched.inspect_err(|_| drop(fs::remove_file(&temporary)))?;
        let (path, size, modified_ms) = see(&r.path).ok_or(Error::NotFound)?;
        let mut record = lock(&self.copies.record);
        let clip = Clip {
            id: id.to_owned(),
            path,
            size,
            modified_ms,
            place: Some(known.as_ref().and_then(|c| c.place.clone()).unwrap_or(place_of(&found))),
            sums: Some(info.sums),
            state: State::Copied, // all of it was just read
            problem: None,
            checked_at: Some(Utc::now()),
            unsent: known.and_then(|c| c.unsent),
        };
        if record.clip(id).is_some() {
            record.change(id, |c| *c = clip)?;
        } else {
            record.add(vec![clip])?;
        }
        log::info!("a copy was brought back");
        Ok(r)
    }

    /// Lists a fetched clip and gives it its name, in that order: a crash in between leaves an entry
    /// without a file, which nobody sees, and not a file without its title and star.
    fn take_in(&self, temporary: &Path, dir: &Path, info: &Info) -> Result<Recording> {
        let name = Path::new(&info.file);
        let wanted = if files::is_safe_name(&info.file) && library::is_ours(name) {
            dir.join(name)
        } else {
            let at = info.recorded_at.with_timezone(&Local);
            dir.join(at.format("Clip %Y-%m-%d %H-%M-%S.mp4").to_string())
        };
        loop {
            let path = moving::free_name(&wanted, dir);
            let r = lock(&self.library).restore(Recording {
                id: 0, // it gets a new one
                path: path.clone(),
                title: shown_title(info),
                kind: info.kind,
                created_at: info.recorded_at,
                duration_ms: info.duration_ms,
                size_bytes: info.sums.bytes,
                favorite: info.favorite,
                game: info.game.clone(),
                undecided: false, // or the player wouldn't have asked for it
            })?;
            match files::take_name(temporary, &path) {
                Ok(()) => return Ok(r),
                Err(e) => {
                    lock(&self.library).forget(r.id)?;
                    if e.kind() != std::io::ErrorKind::AlreadyExists {
                        return Err(e.into());
                    }
                }
            }
        }
    }
}

/// When a file was last written, if nobody knows that it ever was.
const NEVER: i64 = -1;

fn set_aside_limits(s: &mut Settings, extension: Option<Extension>) {
    s.extension = extension;
    (s.storage_limit_gb, s.highlight_limit_gb) = (0, 0);
    (s.storage_limit_deletes, s.highlight_limit_deletes) = (false, false);
    (s.storage_room_asked, s.highlight_room_asked) = (false, false);
}

fn see(path: &Path) -> Option<Seen> {
    let about = fs::metadata(path).ok()?;
    let modified = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((path.to_owned(), about.len(), i64::try_from(modified.as_millis()).ok()?))
}

fn by_size(clips: &[Clip]) -> HashMap<u64, Vec<&Clip>> {
    let mut all: HashMap<u64, Vec<&Clip>> = HashMap::new();
    clips.iter().for_each(|c| all.entry(c.size).or_default().push(c));
    all
}

/// Where a clip goes, without an ending: "Counter-Strike 2/2027-01/Clip 2027-01-01 18-07-00 [ID]".
fn place_for(r: &Recording, id: &str) -> String {
    let month = library::month_of(&r.path)
        .unwrap_or_else(|| r.created_at.with_timezone(&Local).format("%Y-%m").to_string());
    let stem = r.path.file_stem().unwrap_or_default().to_string_lossy();
    format!("{}/{month}/{stem} [{id}]", files::folder_name(r.game.as_deref()))
}

/// The same for one that is there already.
fn place_of(found: &info::Found) -> String {
    let stem =
        found.info.file.strip_suffix(".mp4").filter(|_| files::is_safe_name(&found.info.file));
    let name = format!("{} [{}]", stem.unwrap_or("Clip"), found.info.id);
    if found.folder.is_empty() {
        name
    } else {
        format!("{}/{name}", found.folder)
    }
}

fn folder_of(place: &str) -> &str {
    place.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn write_info(storage: &dyn Storage, place: &str, info: &Info) -> Result<()> {
    storage.write(&info::name(place, info.number)?, &serde_json::to_vec_pretty(info)?)
}

fn has_whole(
    storage: &dyn Storage,
    files: &[Stored],
    sums: &Sums,
    cancel: &Cancel,
) -> Result<bool> {
    for file in files.iter().filter(|f| f.name().ends_with(".mp4") && f.bytes == sums.bytes) {
        if storage.is_whole(&file.place, sums, cancel)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn fetch_whole(
    storage: &dyn Storage,
    found: &info::Found,
    temporary: &Path,
    cancel: &Cancel,
    progress: &dyn Fn(f64),
) -> Result<()> {
    let total = found.info.sums.bytes.max(1) as f64;
    for video in &found.videos {
        let mut done = 0;
        let mut report = |bytes| {
            done += bytes;
            progress((done as f64 / total).min(1.0));
        };
        storage.fetch(&video.place, temporary, cancel, &mut report)?;
        if files::sums(temporary, cancel, |_| ())?.sha256 == found.info.sums.sha256 {
            return Ok(());
        }
    }
    Err(Error::NotWhole)
}

fn with_unsent(info: Info, unsent: Option<&Unsent>) -> Info {
    match unsent {
        Some(u) => Info { title: u.title.clone(), favorite: u.favorite, ..info },
        None => info,
    }
}

/// Somebody else may have written it.
fn shown_title(info: &Info) -> String {
    info.title.chars().filter(|c| !c.is_control()).take(500).collect()
}

fn check_room(free: Option<u64>, bytes: u64) -> Result<()> {
    let needed = bytes + LEAVE_FREE;
    match free {
        Some(free) if free < needed => {
            Err(Error::NoRoom { needed: needed.div_ceil(1_000_000), free: free / 1_000_000 })
        }
        _ => Ok(()),
    }
}

fn wait_while(hold: &dyn Fn() -> bool, cancel: &Cancel) {
    while hold() && cancel.check().is_ok() {
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Whether one of them is the other, or in it. They don't have to exist.
fn overlap(a: &Path, b: &Path) -> bool {
    let (a, b) = (real(a), real(b));
    a.starts_with(&b) || b.starts_with(&a)
}

fn real(path: &Path) -> PathBuf {
    let there = path.ancestors().find_map(|p| Some((p, p.canonicalize().ok()?)));
    match there {
        Some((there, real)) => match path.strip_prefix(there) {
            Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
            _ => real,
        },
        None => path.to_owned(),
    }
}

#[cfg(windows)]
fn same_drive(a: &Path, b: &Path) -> bool {
    real(a).components().next() == real(b).components().next()
}

#[cfg(unix)]
fn same_drive(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let drive = |p: &Path| p.ancestors().find_map(|p| Some(fs::metadata(p).ok()?.dev()));
    drive(a).is_some_and(|a| Some(a) == drive(b))
}
