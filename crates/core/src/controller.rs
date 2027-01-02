//! Joins the recorder, the library and the settings. The window, tray and hotkeys all go through
//! here, from any thread.

mod copies;
#[cfg(test)]
mod copies_tests;

pub use copies::{ExtensionStatus, LookUp, Mark, Marked, StoredCopy};

use crate::{
    cloud::files,
    games::Game,
    highlights::{Moment, Play, Plays},
    library::{self, Kind, Library, Recording},
    media::{Ffmpeg, Levels, Sound},
    moving, names,
    settings::{self, CaptureMode, Microphone, Settings},
    shrink::Cancel,
    Error, Result,
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Mutex, MutexGuard, PoisonError, TryLockError,
    },
    time::{Duration, Instant},
};

pub type RecorderResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// What the controller needs from the recording engine.
pub trait Recorder: Send {
    /// Used from the next start on.
    fn configure(&mut self, settings: &Settings, recordings_dir: &Path);
    fn start(&mut self) -> RecorderResult<()>;
    /// Stops recording, but goes on looking for a game. Asked again, it makes sure that it is ready
    /// for the screen as it is now.
    fn rest(&mut self) -> RecorderResult<()> {
        Ok(())
    }
    /// Records again after [`Self::rest`].
    fn wake(&mut self) -> RecorderResult<()> {
        Ok(())
    }
    /// Returns the session's file if stopping ended one.
    fn stop(&mut self) -> RecorderResult<Option<PathBuf>>;
    /// Returns the file, and the moment at which it ends.
    fn save_clip(&mut self) -> RecorderResult<(PathBuf, Instant)>;
    fn start_session(&mut self) -> RecorderResult<()>;
    fn stop_session(&mut self) -> RecorderResult<PathBuf>;
    /// False if recording ended without being asked to, as when the graphics driver restarts or
    /// the drive is full.
    fn is_healthy(&self) -> bool;
    /// Whether there is anything to record: a fullscreen game, or the screen. Without one, the
    /// picture is black.
    fn sees_picture(&self) -> bool;
    /// The share of frames that were too late to be recorded since this was last asked, 0 to 1.
    fn missed_frames(&mut self) -> f32;
    /// The game in the picture, by the name on its window.
    fn game(&self) -> Option<String> {
        None
    }
    fn encoder(&self) -> Option<String>;
    /// The one that the next start will try first.
    fn likely_encoder(&self) -> Option<String> {
        None
    }
    fn wayland_token(&self) -> Option<String>;
    /// The microphones that are plugged in now, without the system's default.
    fn microphones(&self) -> RecorderResult<Vec<Microphone>>;
}

/// How moving the recordings went. The ones that stayed are where they were.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Moved {
    pub moved: usize,
    pub stayed: usize,
    /// Why the first one that stayed did.
    pub problem: Option<String>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Status {
    /// False until the engine has loaded.
    pub ready: bool,
    pub buffering: bool,
    /// It is on, but rests until there is a game to record.
    pub waiting: bool,
    pub session: bool,
    /// When each began, in milliseconds since 1970, so the window can show how long ago that was.
    pub buffering_since_ms: Option<u64>,
    pub session_since_ms: Option<u64>,
    pub encoder: Option<String>,
    /// The settings on screen differ from the ones being recorded with.
    pub restart_needed: bool,
    /// Why the recorder is off, if nobody turned it off.
    pub problem: Option<String>,
    /// openclip goes on trying to turn it back on.
    pub retrying: bool,
    pub condition: Condition,
}

/// What keeps recordings from turning out well while the recorder runs.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Condition {
    /// There is nothing to record right now, so the picture is black. Normal without a game.
    pub blind: bool,
    /// The same, though a game is open or the whole screen should be recorded.
    pub misses_game: bool,
    /// The computer can't keep up, so recordings stutter.
    pub slow: bool,
    /// The chosen microphone isn't plugged in.
    pub no_microphone: bool,
    /// What is left on the drive, if that is little.
    pub little_space: Option<u64>,
}

/// What [`Controller::check_condition`] found.
#[derive(Debug, Default, PartialEq)]
pub struct Checked {
    pub changed: bool,
    /// Something began that would spoil the next clip.
    pub alarm: bool,
}

/// What [`Controller::check_condition`] has to remember.
#[derive(Debug, Default)]
struct Watch {
    looks: u32,
    unseen: u32,
    /// Since when the picture is black.
    blind_since: Option<Instant>,
    /// Looks in a row with too many missed frames, and since the last of those.
    late: u32,
    on_time: u32,
}

/// Turning the recorder back on after it ended by itself. A new graphics driver takes a while.
#[derive(Debug, Default)]
struct Retry {
    at: Option<Instant>,
    tries: u32,
}

/// What [`Controller::check_recorder`] found and did.
#[derive(Debug)]
pub struct Recovery {
    /// The session that was cut short, if one was.
    pub session: Option<Recording>,
    /// Whether the recorder runs again.
    pub running: bool,
}

/// How many recordings would go, and their size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Deletes {
    pub count: usize,
    pub bytes: u64,
}

/// What each limit would delete if the player allowed it. Nothing for one that already may.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct RoomAsked {
    pub storage: Deletes,
    pub highlights: Deletes,
}

/// From when to when, in milliseconds.
pub type Range = (u64, u64);

pub struct Controller {
    data_dir: PathBuf,
    default_recordings_dir: PathBuf,
    ffmpeg: Option<Ffmpeg>,
    // Held for as long as the engine is busy; everything else stays quick to lock.
    recorder: Mutex<Option<Box<dyn Recorder>>>,
    status: Mutex<Status>,
    settings: Mutex<Settings>,
    library: Mutex<Library>,
    /// How many searches for videos that are not listed still run. See [`Self::search_first`].
    searches: AtomicUsize,
    /// The settings the recorder was last started with.
    recording_with: Mutex<Settings>,
    /// What the recorder remembers begins here at the earliest.
    recording_since: Mutex<Option<Instant>>,
    last_recovery: Mutex<Option<Instant>>,
    retry: Mutex<Retry>,
    watch: Mutex<Watch>,
    /// What is free on the drive, if that is less than the player wants to be warned of.
    drive_low: Mutex<Option<u64>>,
    /// The game that is open now, if highlights of it are on.
    open_game: Mutex<Option<Game>>,
    /// What is played during the session. It may be closed by the time the session ends.
    session_game: Mutex<Option<String>>,
    /// Thumbnails are made one at a time, so opening a long library doesn't take over the computer.
    making_thumbnail: Mutex<()>,
    /// The same for sounds that the editor plays by themselves.
    taking_sound: Mutex<()>,
    /// Held while a clip or a copy is written, and while recordings are moved. Two that are written
    /// at once could pick the same name, and a file that is being read can't be moved.
    exporting: Mutex<()>,
    /// Moments that are still to be saved.
    plays: Mutex<Plays>,
    /// Held while highlights are saved and cut, so whoever waits for it loses none. Never to be
    /// waited for while holding the recorder, because saving takes that second.
    cutting: Mutex<()>,
    /// Why the last highlight couldn't be saved, until one can be again.
    highlight_problem: Mutex<Option<String>>,
    game: Mutex<GameRun>,
    copies: copies::Copies,
}

/// What the recorder has to do with the game that is open. Decided on while holding the recorder, so
/// the player and the game can't both decide at once.
#[derive(Debug, Default)]
struct GameRun {
    /// The recorder was turned on for the game, and goes off with it.
    owns_recorder: bool,
    /// The player turned the recorder off, or it failed to start. It stays off until the game is
    /// opened again.
    leave_off: bool,
}

/// A search for videos that aren't listed. There can be two: the one at the start, and another in a
/// folder that was chosen meanwhile.
struct Search<'a>(&'a AtomicUsize);

impl Drop for Search<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

/// Everything the recorder remembered, and which parts of it to keep.
struct Uncut {
    path: PathBuf,
    ends: Instant,
    plays: Vec<Play>,
}

impl Controller {
    /// What is in the folder but not in the library is left to [`Self::unlisted`], because looking at
    /// many files would hold up the window.
    pub fn open(data_dir: &Path, default_recordings_dir: &Path) -> Result<Self> {
        let (settings_file, library_file) =
            (data_dir.join("settings.json"), data_dir.join("library.json"));
        let had_settings = settings_file.exists();
        let mut settings = Settings::load(&settings_file)?;
        let mut library = Library::open(&library_file)?;
        let dir = settings.recordings_dir.as_deref().unwrap_or(default_recordings_dir);
        let has_videos = files_in(dir).any(|p| library::is_ours(&p));
        // Nobody starts out with recordings, so a file that isn't there was lost.
        if has_videos && !library_file.exists() && !library.is_damaged() {
            log::warn!("the list of recordings is missing");
            // If it can't be saved, the next start finds it missing again.
            if let Err(e) = library.set_damaged() {
                log::warn!("could not note that down: {e}");
            }
        }
        let used = settings.started
            || settings.cs2_highlights.is_some()
            || settings.geometry_dash_highlights.is_some();
        if used && !library_file.exists() && fs::read_dir(dir).is_err() {
            // There may have been recordings, which will turn up once their drive is back.
            if let Err(e) = library.set_lost() {
                log::warn!("could not note down that the list is missing: {e}");
            }
        }
        if !had_settings && (has_videos || !library.is_empty()) {
            log::warn!("the settings are missing");
            // An older file that was set aside may still have a yes.
            settings.lose_limits();
        }
        if (had_settings || settings.limits_lost) && !settings_file.exists() {
            // If this fails, the next start finds them missing.
            if let Err(e) = settings.save(&settings_file) {
                log::warn!("could not save the recovered settings: {e}");
            }
        }
        let this = Self {
            data_dir: data_dir.to_owned(),
            default_recordings_dir: default_recordings_dir.to_owned(),
            ffmpeg: Ffmpeg::find().ok(),
            recorder: Mutex::new(None),
            status: Mutex::default(),
            recording_with: Mutex::new(settings.clone()),
            recording_since: Mutex::default(),
            last_recovery: Mutex::default(),
            retry: Mutex::default(),
            watch: Mutex::default(),
            drive_low: Mutex::default(),
            open_game: Mutex::default(),
            session_game: Mutex::default(),
            settings: Mutex::new(settings),
            library: Mutex::new(library),
            searches: AtomicUsize::new(1),
            making_thumbnail: Mutex::default(),
            taking_sound: Mutex::default(),
            exporting: Mutex::default(),
            plays: Mutex::default(),
            cutting: Mutex::default(),
            highlight_problem: Mutex::default(),
            game: Mutex::default(),
            copies: copies::Copies::open(data_dir),
        };
        // Before anything could delete something.
        if let Err(e) = this.settle_extension() {
            log::warn!("could not note down that an extension is on: {e}");
        }
        lock(&this.library).forget_foreign()?;
        this.drop_old_thumbnails();
        let _ = fs::remove_dir_all(this.data_dir.join("sounds"));
        this.drop_old_copies();
        this.drop_unfinished();
        // A move that was cut off leaves the originals where they were, and part of a copy here.
        let dir = this.recordings_dir();
        for r in this.outside(&dir) {
            if let Some(name) = r.path.file_name() {
                let _ = fs::remove_file(moving::unfinished(&dir.join(name)));
            }
        }
        names::claim_left(&dir);
        Ok(this)
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    pub fn recordings_dir(&self) -> PathBuf {
        let chosen = lock(&self.settings).recordings_dir.clone();
        chosen.unwrap_or_else(|| self.default_recordings_dir.clone())
    }

    pub fn has_ffmpeg(&self) -> bool {
        self.ffmpeg.is_some()
    }

    /// Hands over the engine once it has loaded.
    pub fn set_recorder(&self, recorder: Box<dyn Recorder>) {
        *lock(&self.recorder) = Some(recorder);
        lock(&self.status).ready = true;
    }

    pub fn start(&self) -> Result<()> {
        self.with_recorder(|r| {
            self.launch(r)?; // if this fails, openclip goes on trying as before
            *lock(&self.retry) = Retry::default();
            lock(&self.game).owns_recorder = false; // the player wants it on, game or not
            Ok(())
        })?;
        let mut settings = lock(&self.settings);
        if !settings.started {
            settings.started = true;
            settings.save(&self.data_dir.join("settings.json"))?;
        }
        Ok(())
    }

    fn launch(&self, r: &mut Box<dyn Recorder>) -> Result<()> {
        if lock(&self.status).buffering {
            return Ok(());
        }
        let mut settings = self.settings();
        // Known beforehand, it takes one start. A second one can take many seconds.
        if let Some(lighter) = self.lighter_at_first(r.likely_encoder().as_deref()) {
            settings = lighter;
        }
        r.configure(&settings, &self.recordings_dir());
        // A moment can come in while the recorder stops. What it remembers from now on isn't of it.
        self.forget_plays();
        r.start().map_err(Error::Recorder)?;
        if let Some(lighter) = self.lighter_at_first(r.encoder().as_deref()) {
            r.stop().map_err(Error::Recorder)?;
            r.configure(&lighter, &self.recordings_dir());
            r.start().map_err(Error::Recorder)?;
            settings = lighter;
        }
        lock(&self.retry).at = None;
        *lock(&self.watch) = Watch::default();
        *lock(&self.recording_since) = Some(Instant::now());
        *lock(&self.recording_with) = settings;
        *lock(&self.status) = Status {
            ready: true,
            buffering: true,
            buffering_since_ms: Some(now_ms()),
            encoder: r.encoder(),
            ..Default::default()
        };
        Ok(())
    }

    /// Without a graphics card that can record, the processor has to, which the game needs too. So the
    /// first time the recorder is on, such a computer gets a picture it can keep up with, unless
    /// someone has chosen another.
    fn lighter_at_first(&self, encoder: Option<&str>) -> Option<Settings> {
        let mut settings = lock(&self.settings);
        if settings.picture() != Settings::default().picture() {
            return None; // chosen before openclip kept note of that
        }
        if !encoder.is_some_and(is_processor) || settings.started || settings.picture_chosen {
            return None;
        }
        log::info!("the processor has to record, so the picture is lighter from the start");
        settings.lighten();
        if let Err(e) = settings.save(&self.data_dir.join("settings.json")) {
            log::warn!("could not note down the lighter picture: {e}");
        }
        Some(settings.clone())
    }

    /// Returns the session's file if stopping ended one. Whatever happens, the recorder is off.
    fn halt(&self, r: &mut Box<dyn Recorder>) -> Result<Option<PathBuf>> {
        self.remember_wayland_token(r.as_ref());
        let result = r.stop().map_err(Error::Recorder);
        *lock(&self.status) = Status { ready: true, ..Default::default() };
        result
    }

    /// Stops recording. A running session is kept and returned.
    pub fn stop(&self) -> Result<Option<Recording>> {
        self.turn_off(|| {
            *lock(&self.game) = GameRun { owns_recorder: false, leave_off: true };
            true
        })
    }

    /// Stops recording if `allowed` still says so once nobody else uses the recorder.
    fn turn_off(&self, allowed: impl FnOnce() -> bool) -> Result<Option<Recording>> {
        let mut uncut = None;
        let ended = self.with_recorder(|r| {
            if !allowed() {
                return Ok(None);
            }
            *lock(&self.retry) = Retry::default();
            uncut = self.save_last_plays(r);
            self.halt(r)
        });
        let session = match ended {
            Ok(session) => session.map(|path| self.keep(&path, Kind::Session)).transpose(),
            Err(e) => {
                self.find_recordings(); // what there is of the session
                Err(e)
            }
        };
        self.finish(uncut);
        drop(self.wait_for_cuts()); // or they would be lost if the app is closing
        session
    }

    /// Turns the recorder on or off with the game, and returns whether it did. To be called about
    /// twice a second, so that nothing depends on a moment when openclip was still loading.
    ///
    /// `asks_for_screen` is for systems that ask which screen to record, unless they remember it.
    /// That question would cover the game.
    pub fn follow_game(&self, open: Option<Game>, asks_for_screen: bool) -> Result<bool> {
        let now = self.with_highlights(open);
        let before = std::mem::replace(&mut *lock(&self.open_game), now);
        if now.is_some() && before.is_some() && now != before {
            // What the player decided about one game isn't meant for the next.
            lock(&self.game).leave_off = false;
        }
        let wanted = || self.wanted_by_game(open, asks_for_screen);
        match wanted() {
            Some(true) => self.start_for_game(wanted),
            Some(false) => self.stop_for_game(wanted),
            None => {
                if self.with_highlights(open).is_none() {
                    lock(&self.game).leave_off = false;
                }
                Ok(false)
            }
        }
    }

    /// Unlike [`Self::start`], this doesn't make the recorder start whenever openclip opens.
    fn start_for_game(&self, wanted: impl Fn() -> Option<bool>) -> Result<bool> {
        self.with_recorder(|r| {
            if wanted() != Some(true) {
                return Ok(false);
            }
            let result = self.launch(r);
            let mut game = lock(&self.game);
            game.owns_recorder = result.is_ok();
            game.leave_off = result.is_err();
            result.map(|()| true)
        })
    }

    fn stop_for_game(&self, wanted: impl Fn() -> Option<bool>) -> Result<bool> {
        let mut stopped = false;
        self.turn_off(|| {
            stopped = wanted() == Some(false);
            if stopped {
                *lock(&self.game) = GameRun::default();
                *lock(&self.retry) = Retry::default();
                lock(&self.status).retrying = false;
            }
            // If it has ended by itself, the window still has to say why.
            stopped && self.status().buffering
        })?;
        Ok(stopped)
    }

    /// Whether the recorder is on, and not only because of a game.
    pub fn is_on_by_hand(&self) -> bool {
        self.status().buffering && !lock(&self.game).owns_recorder
    }

    fn with_highlights(&self, open: Option<Game>) -> Option<Game> {
        open.filter(|&game| lock(&self.settings).highlights(game) == Some(true))
    }

    /// Whether the recorder should go on or off because of the game. `None` leaves it as it is.
    fn wanted_by_game(&self, open: Option<Game>, asks_for_screen: bool) -> Option<bool> {
        let status = self.status();
        let settings = self.settings();
        let open = self.with_highlights(open);
        let game = lock(&self.game);
        let Some(open) = open else {
            // A session goes on to its end, and then this is asked again.
            return (game.owns_recorder && !status.session).then_some(false);
        };
        // CS2 turns itself on, so the player has to have heard of it. The others are their choice.
        let told = open != Game::Cs2 || settings.cs2_told;
        let may_start = told
            && status.ready
            && !status.buffering
            && !status.retrying // for whoever turned it on
            && !game.owns_recorder
            && !game.leave_off
            && (!asks_for_screen || settings.wayland_token.is_some());
        may_start.then_some(true)
    }

    /// Restarts the recorder if it records with other settings than the current ones. A session
    /// carries on first.
    fn apply_settings(&self) -> Result<()> {
        // Waits for the recorder even if it is off. It may be just starting, with the old settings.
        let mut uncut = None;
        let result = self.with_recorder(|r| {
            let changed = records_differently(&lock(&self.recording_with), &self.settings());
            {
                let mut status = lock(&self.status);
                status.restart_needed = changed && status.buffering && status.session;
                if !changed || !status.buffering || status.session {
                    return Ok(());
                }
            }
            uncut = self.save_last_plays(r);
            if let Err(e) = self.halt(r) {
                log::warn!("while restarting the recorder: {e}");
            }
            self.launch(r).inspect_err(|e| self.try_later(e.to_string()))
        });
        self.finish(uncut);
        match result {
            Err(Error::NotReady) => Ok(()), // the first start uses them
            result => result,
        }
    }

    /// Notices a recorder that ended by itself and starts it again. Returns `None` if all is well.
    /// To be called every few seconds.
    pub fn check_recorder(&self) -> Option<Recovery> {
        if !self.status().buffering {
            return self.try_again();
        }
        let mut recorder = self.idle_recorder()?;
        let r = recorder.as_mut()?;
        if !self.status().buffering || r.is_healthy() {
            return None;
        }
        log::warn!("recording ended by itself");
        self.forget_plays();
        let had_session = self.status().session;
        let session = self.halt(r).unwrap_or_else(|e| {
            log::warn!("while cleaning up: {e}");
            None
        });
        // Right away only once. Something that keeps breaking gets more and more time.
        let again = lock(&self.last_recovery).replace(Instant::now());
        if again.is_none_or(|t| t.elapsed() > FORGIVEN_AFTER) {
            lock(&self.retry).tries = 0;
        }
        let result = if again.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            Err("Recording keeps ending by itself. A full drive or the graphics driver can cause that.".to_owned())
        } else {
            self.launch(r).map_err(|e| e.to_string())
        };
        drop(recorder);
        let running = result.is_ok();
        if let Err(e) = result {
            self.try_later(e);
        }
        let session = match session {
            Some(path) => self.keep(&path, Kind::Session).ok(),
            None => {
                if had_session {
                    self.find_recordings();
                }
                None
            }
        };
        Some(Recovery { session, running })
    }

    /// The recorder, unless someone is using it. They will hear of any trouble.
    fn idle_recorder(&self) -> Option<MutexGuard<'_, Option<Box<dyn Recorder>>>> {
        match self.recorder.try_lock() {
            Ok(recorder) => Some(recorder),
            Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// Notes why the recorder is off although it should be on. [`Self::check_recorder`] turns it on
    /// later if it can, and gives up after a while.
    pub fn try_later(&self, problem: String) {
        let mut retry = lock(&self.retry);
        retry.tries += 1;
        let wait = Duration::from_secs(30) * retry.tries.min(4);
        retry.at = (retry.tries <= TRIES).then(|| Instant::now() + wait);
        let mut status = lock(&self.status);
        status.problem = Some(problem);
        status.retrying = retry.at.is_some();
    }

    fn try_again(&self) -> Option<Recovery> {
        let due = || lock(&self.retry).at.is_some_and(|at| Instant::now() >= at);
        if !due() {
            return None;
        }
        let mut recorder = self.idle_recorder()?;
        let r = recorder.as_mut()?;
        if !due() || self.status().buffering {
            return None; // the player was faster
        }
        match self.launch(r) {
            Ok(()) => {
                log::info!("the recorder is back on");
                *lock(&self.last_recovery) = Some(Instant::now());
                Some(Recovery { session: None, running: true })
            }
            Err(e) => {
                log::warn!("the recorder still doesn't start: {e}");
                self.try_later(e.to_string());
                None
            }
        }
    }

    /// Looks for what would spoil a recording without ending it. To be called every few seconds.
    pub fn check_condition(&self) -> Checked {
        if !self.status().buffering {
            return Checked::default();
        }
        let Some(mut recorder) = self.idle_recorder() else { return Checked::default() };
        let Some(r) = recorder.as_mut() else { return Checked::default() };
        if self.status().waiting {
            return self.look_for_game(r);
        }
        let settings = lock(&self.recording_with).clone();
        let Status { condition: before, session: before_session, .. } = self.status();
        let mut now = before.clone();
        let mut watch = lock(&self.watch);
        watch.looks += 1;

        if before_session {
            if let Some(game) = self.game_in(r.as_ref()) {
                *lock(&self.session_game) = Some(game);
            }
        }
        now.blind = !r.sees_picture();
        let expected = settings.capture == CaptureMode::Screen || lock(&self.open_game).is_some();
        // A game takes a while to show its first picture.
        watch.unseen = if now.blind && expected { watch.unseen + 1 } else { 0 };
        now.misses_game = watch.unseen >= 4;

        watch.blind_since = now.blind.then(|| watch.blind_since.unwrap_or_else(Instant::now));
        let black = watch.blind_since.is_some_and(|since| since.elapsed() >= self.buffer());
        // By then it remembers nothing but black, so nothing is lost.
        if black && !expected && !before_session && self.rest(r) {
            return Checked { changed: true, alarm: false };
        }

        // One hitch is nothing. Loading a map can cause it.
        if r.missed_frames() > 0.05 {
            (watch.late, watch.on_time) = (watch.late + 1, 0);
        } else {
            (watch.late, watch.on_time) = (0, watch.on_time + 1);
        }
        now.slow = watch.late >= 2 || (before.slow && watch.on_time < 12);

        // Asking for the microphones takes longer than the rest.
        if watch.looks % 6 == 1 {
            now.no_microphone = match &settings.microphone_device {
                Some(chosen) if settings.microphone => {
                    r.microphones().is_ok_and(|all| !all.iter().any(|m| m.id == chosen.id))
                }
                _ => false,
            };
        }
        drop((watch, recorder));

        let enough = settings.last_space();
        // In steps, or the window would hear of every byte.
        let free = self.free_space().filter(|&free| free < enough);
        now.little_space = free.map(|free| free / 50_000_000 * 50_000_000);

        // A screen that has gone to sleep can't be seen either, and nobody wants a noise for that.
        let in_game = lock(&self.open_game).is_some();
        let alarm = (in_game && now.misses_game && !before.misses_game)
            || (now.no_microphone && !before.no_microphone)
            || (now.little_space.is_some() && before.little_space.is_none());
        let changed = now != before;
        if changed {
            log::info!("how the recording is going: {now:?}");
            let mut status = lock(&self.status);
            if status.buffering {
                status.condition = now;
            }
        }
        Checked { changed, alarm }
    }

    /// Stops recording until there is a game. A graphics card works as hard on a black picture as on
    /// any other.
    fn rest(&self, r: &mut Box<dyn Recorder>) -> bool {
        if let Err(e) = r.rest() {
            log::warn!("the recorder goes on without a game: {e}");
            return false;
        }
        log::info!("no game is open, so the recorder rests");
        self.forget_plays();
        let mut status = lock(&self.status);
        status.waiting = true;
        status.condition = Condition { blind: true, ..Default::default() };
        true
    }

    /// Records again once there is a game.
    fn look_for_game(&self, r: &mut Box<dyn Recorder>) -> Checked {
        if r.sees_picture() || lock(&self.open_game).is_some() {
            let woke = self.wake(r);
            if let Err(e) = &woke {
                log::warn!("the recorder did not start for the game: {e}");
            }
            return Checked { changed: true, alarm: woke.is_err() };
        }
        // The screen may be another one by the time a game opens.
        let look = {
            let mut watch = lock(&self.watch);
            watch.looks = watch.looks.wrapping_add(1);
            watch.looks % 30 == 0
        };
        if look {
            if let Err(e) = r.rest() {
                log::warn!("while waiting for a game: {e}");
            }
        }
        Checked::default()
    }

    fn wake(&self, r: &mut Box<dyn Recorder>) -> Result<()> {
        if !self.status().waiting {
            return Ok(());
        }
        if let Err(e) = r.wake() {
            let _ = self.halt(r);
            self.try_later(e.to_string());
            return Err(Error::Recorder(e));
        }
        log::info!("the recorder goes on");
        *lock(&self.watch) = Watch::default();
        *lock(&self.recording_since) = Some(Instant::now());
        let mut status = lock(&self.status);
        status.waiting = false;
        status.condition = Condition::default();
        status.buffering_since_ms = Some(now_ms());
        status.encoder = r.encoder();
        Ok(())
    }

    /// Where the recorder writes to now. After another folder was chosen during a session, that is
    /// still the old one.
    fn recording_dir(&self) -> PathBuf {
        if !self.status().buffering {
            return self.recordings_dir();
        }
        let chosen = lock(&self.recording_with).recordings_dir.clone();
        chosen.unwrap_or_else(|| self.default_recordings_dir.clone())
    }

    /// On the drive that is recorded to. `None` if the system doesn't say.
    fn free_space(&self) -> Option<u64> {
        space_on(&self.recording_dir())
    }

    /// Starts over after the computer has slept. OBS would first make up for every picture it
    /// missed, and clips would have to wait for that. What came before it is hours old.
    pub fn woke_up(&self) {
        let result = self.with_recorder(|r| {
            let status = self.status();
            if !status.buffering || status.session {
                return Ok(());
            }
            log::info!("the computer was asleep, so the recorder starts over");
            if let Err(e) = self.halt(r) {
                log::warn!("while restarting the recorder: {e}");
            }
            self.launch(r).inspect_err(|e| self.try_later(e.to_string()))
        });
        if let Err(e) = result {
            log::warn!("the recorder did not start after sleep: {e}");
        }
    }

    /// Looks at the drive, with the recorder on or off, and returns whether there is something new to
    /// show. To be called every few seconds.
    pub fn check_drive(&self) -> bool {
        self.look_at_drive(space_on(&self.recordings_dir()))
    }

    fn look_at_drive(&self, free: Option<u64>) -> bool {
        // An unplugged drive isn't full.
        let Some(free) = free else { return false };
        let settings = self.settings();
        let changed = {
            let mut low = lock(&self.drive_low);
            let enough = settings.enough_space(low.is_some() || settings.space_warned);
            // In steps, or the window would hear of every byte.
            let now = (settings.space_warning && free < enough)
                .then_some(free / 100_000_000 * 100_000_000);
            std::mem::replace(&mut *low, now) != now
        };
        if settings.space_warned && free >= settings.enough_space(true) {
            if let Err(e) = self.note(|s| s.space_warned = false) {
                log::warn!("could not note down that the drive has space again: {e}");
            }
        }
        changed
    }

    /// What is free on the drive, if that is little.
    pub fn drive_low(&self) -> Option<u64> {
        lock(&self.drive_low).filter(|_| self.settings().space_warning)
    }

    /// Whether the player still has to be told.
    pub fn warns_of_drive(&self) -> bool {
        self.drive_low().is_some() && !self.settings().space_warned
    }

    /// The player has read it. It comes again once there was enough space in between.
    pub fn close_drive_warning(&self) -> Result<()> {
        self.note(|s| s.space_warned = true)
    }

    /// For how long a session can run until the last warning about space.
    pub fn session_room(&self) -> Option<Duration> {
        self.free_space().map(|free| self.session_room_in(free))
    }

    fn session_room_in(&self, free: u64) -> Duration {
        let settings = lock(&self.recording_with);
        let left = free.saturating_sub(settings.last_space());
        Duration::from_secs(left / settings.bytes_per_second())
    }

    /// OBS would write half a clip and call it saved.
    fn check_space(&self) -> Result<()> {
        let needed = lock(&self.recording_with).clip_bytes();
        match self.free_space() {
            Some(free) if free < needed => {
                Err(Error::Full { needed: needed / 1_000_000, free: free / 1_000_000 })
            }
            _ => Ok(()),
        }
    }

    pub fn save_clip(&self) -> Result<Recording> {
        let (path, game) = self.with_recorder(|r| {
            self.remember_wayland_token(r.as_ref());
            if self.status().waiting {
                return Err(Error::NoGame);
            }
            if self.status().buffering {
                self.check_space()?;
                lock(&self.status).condition.blind = !r.sees_picture();
            }
            let game = self.game_in(r.as_ref());
            Ok((r.save_clip().map_err(Error::Recorder)?.0, game))
        })?;
        let clip = self.keep(&path, Kind::Clip)?;
        lock(&self.library).set_game(clip.id, game)
    }

    /// A game that openclip hears from is known even if the whole screen is recorded.
    fn game_in(&self, r: &dyn Recorder) -> Option<String> {
        r.game().or_else(|| lock(&self.open_game).map(|game| game.name().to_owned()))
    }

    /// The game that is open now, if highlights of it are on.
    pub fn open_game(&self) -> Option<Game> {
        *lock(&self.open_game)
    }

    /// Notes down moments, to be saved a little later together with what comes after them. They are
    /// lost if they weren't recorded.
    pub fn add_moments(&self, mut moments: Vec<Moment>) {
        let status = self.status();
        if status.buffering && !status.waiting && self.has_ffmpeg() {
            // Reports wait while the recorder starts, so a moment can be older than the recording.
            let since = *lock(&self.recording_since);
            moments.retain(|m| since.is_some_and(|since| m.at >= since));
            lock(&self.plays).add(moments);
        }
    }

    /// Saves highlights if it's time to. To be called about twice a second. Trouble goes into the
    /// log and [`Self::highlight_problem`], because the player is in the middle of a game.
    pub fn save_highlights(&self) -> Vec<Recording> {
        lock(&self.plays).forget_short(Instant::now(), self.buffer());
        if !self.highlights_are_due() {
            return Vec::new();
        }
        let _one_at_a_time = lock(&self.cutting);
        let mut uncut = None;
        let result = self.with_recorder(|r| {
            // Waiting for the recorder takes a while, and it may have been turned off since.
            if self.highlights_are_due() {
                uncut = self.save_plays(r, |plays, ends| plays.take(ends, self.buffer()));
            }
            Ok(())
        });
        if let Err(e) = result {
            log::warn!("could not save highlights: {e}");
        }
        uncut.map(|uncut| self.cut_all(&uncut)).unwrap_or_default()
    }

    pub fn highlight_problem(&self) -> Option<String> {
        lock(&self.highlight_problem).clone()
    }

    fn highlights_are_due(&self) -> bool {
        let due = lock(&self.plays).due(self.buffer());
        due.is_some_and(|due| Instant::now() >= due)
    }

    /// How far back the recorder remembers, which the settings may be ahead of during a session.
    fn buffer(&self) -> Duration {
        Duration::from_secs(lock(&self.recording_with).buffer_seconds.into())
    }

    /// Saves every play there is, because the recorder is about to stop.
    fn save_last_plays(&self, r: &mut Box<dyn Recorder>) -> Option<Uncut> {
        let buffer = self.buffer();
        lock(&self.plays).forget_all_short(buffer);
        if lock(&self.plays).is_empty() {
            return None;
        }
        if !self.status().buffering || !r.is_healthy() {
            self.forget_plays();
            return None;
        }
        self.save_plays(r, |plays, ends| plays.take_all(ends, buffer))
    }

    fn forget_plays(&self) {
        let lost = lock(&self.plays).clear();
        if lost > 0 {
            log::warn!("{lost} moments were not saved, because recording had ended");
        }
    }

    /// Has the recorder write down everything it remembers, for `take` to choose from.
    fn save_plays(
        &self,
        r: &mut Box<dyn Recorder>,
        take: impl FnOnce(&mut Plays, Instant) -> Vec<Play>,
    ) -> Option<Uncut> {
        self.remember_wayland_token(r.as_ref());
        let saved = self.check_space().and_then(|()| r.save_clip().map_err(Error::Recorder));
        if saved.is_err() {
            // The footage of the one that was due is gone before another try. The others get one.
            let lost = lock(&self.plays).drop_oldest(self.buffer());
            log::warn!("{lost} moments were not saved");
        }
        let uncut = saved.and_then(|(path, ends)| {
            let plays = take(&mut lock(&self.plays), ends);
            // Right away, or it would be listed as a clip.
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let hidden = path.with_file_name(format!("{stem}{UNCUT}"));
            if let Err(e) = fs::rename(&path, &hidden) {
                let _ = fs::remove_file(&path);
                return Err(e.into());
            }
            Ok(Uncut { path: hidden, ends, plays })
        });
        uncut.map_err(|e| self.note_highlight_problem(&e)).ok()
    }

    /// Cuts what was saved as the recorder stopped. Waits for other cuts only if there is something
    /// to cut, so starting a session never does.
    fn finish(&self, uncut: Option<Uncut>) {
        if let Some(uncut) = uncut {
            let _one_at_a_time = self.wait_for_cuts();
            self.cut_all(&uncut);
        }
    }

    /// Gives up after a while, because closing openclip must not hang on an ffmpeg that does.
    fn wait_for_cuts(&self) -> Option<MutexGuard<'_, ()>> {
        let since = Instant::now();
        loop {
            match self.cutting.try_lock() {
                Ok(guard) => return Some(guard),
                Err(TryLockError::Poisoned(e)) => return Some(e.into_inner()),
                Err(TryLockError::WouldBlock) if since.elapsed() > CUTS_TAKE_AT_MOST => {
                    log::warn!("a highlight is still being cut");
                    return None;
                }
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }

    /// Cuts the plays out of what was saved. Nothing of it stays but the highlights.
    fn cut_all(&self, uncut: &Uncut) -> Vec<Recording> {
        let mut made = Vec::new();
        let mut problem = None;
        match self.length(&uncut.path) {
            Ok(length) => {
                for (n, play) in uncut.plays.iter().enumerate() {
                    match self.cut(uncut, length, n + 1, play) {
                        Ok(highlight) => made.push(highlight),
                        Err(e) => problem = Some(e),
                    }
                }
            }
            Err(e) => problem = Some(e),
        }
        if let Err(e) = fs::remove_file(&uncut.path) {
            log::warn!("{} is no longer needed but stays: {e}", uncut.path.display());
        }
        match problem {
            Some(e) => self.note_highlight_problem(&e),
            None => *lock(&self.highlight_problem) = None,
        }
        self.enforce_limit();
        made
    }

    fn length(&self, path: &Path) -> Result<u64> {
        if fs::metadata(path)?.len() == 0 {
            return Err(Error::Empty);
        }
        self.ffmpeg.as_ref().ok_or(Error::NoFfmpeg)?.duration_ms(path)
    }

    fn cut(&self, uncut: &Uncut, length: u64, number: usize, play: &Play) -> Result<Recording> {
        let ffmpeg = self.ffmpeg.as_ref().ok_or(Error::NoFfmpeg)?;
        // The file ends at a known moment. Where it begins depends on the last keyframe.
        let place = |t: Instant| {
            let before_end = uncut.ends.saturating_duration_since(t).as_millis();
            length.saturating_sub(u64::try_from(before_end).unwrap_or(u64::MAX))
        };
        let name = uncut.path.file_name().unwrap_or_default().to_string_lossy();
        let stem = name.strip_suffix(UNCUT).unwrap_or(&name);
        let wanted = uncut.path.with_file_name(format!("{stem} highlight {number}.mp4"));
        let output = moving::free_name(&wanted, wanted.parent().unwrap_or(Path::new("")));
        let (start, end) = (place(play.start), place(play.end));
        ffmpeg.trim(&uncut.path, &output, start, end)?;
        let duration = ffmpeg.duration_ms(&output).unwrap_or(end - start);
        let mut library = lock(&self.library);
        let id = library.add_highlight(&output, &play.title(), duration, play.ask)?.id;
        library.set_game(id, Some(play.game.name().to_owned()))
    }

    fn note_highlight_problem(&self, e: &Error) {
        log::warn!("could not save a highlight: {e}");
        *lock(&self.highlight_problem) = Some(e.to_string());
    }

    /// The highlights from Deathmatch that the player hasn't kept or deleted yet.
    pub fn undecided(&self) -> Vec<Recording> {
        let mut list = self.recordings();
        list.retain(|r| r.undecided);
        list
    }

    /// Whether the window should open after a game: for highlights to keep or delete, and once for
    /// the first ones ever.
    pub fn has_something_to_show(&self) -> bool {
        let first = !self.settings().cs2_shown;
        self.recordings().iter().any(|r| r.undecided || (first && r.is_highlight()))
    }

    /// Whether moments are still to be saved.
    pub fn has_moments_to_save(&self) -> bool {
        !lock(&self.plays).is_empty()
    }

    /// What a limit would delete right away: how many, and their size.
    pub fn would_delete(&self, limit_gb: u32, highlights: bool) -> (usize, u64) {
        if self.keeps_everything() {
            return (0, 0);
        }
        let Deletes { count, bytes } = deletes(&self.recordings(), limit_gb, highlights);
        (count, bytes)
    }

    /// Whether no limit may delete yet, and so no yes counts either: nobody knows yet which recordings,
    /// stars or limits it would be for.
    fn keeps_everything(&self) -> bool {
        self.settings().limits_lost
            || self.is_searching()
            || self.library_damaged()
            || self.has_extension()
    }

    /// Whether to ask without being told to. Once for each limit, unless it changes.
    pub fn asks_by_itself(&self) -> bool {
        let s = self.settings();
        if s.storage_room_asked && s.highlight_room_asked {
            return false; // whatever there is, and looking takes a while
        }
        let room = self.asks_for_room();
        (room.storage.count > 0 && !s.storage_room_asked)
            || (room.highlights.count > 0 && !s.highlight_room_asked)
    }

    /// What the limits would delete right now if the player said yes. Nothing while another question
    /// comes first: whether the stars and the limits are right.
    pub fn asks_for_room(&self) -> RoomAsked {
        let s = self.settings();
        let may = |allowed, limit_gb| allowed || limit_gb == 0;
        if may(s.storage_limit_deletes, s.storage_limit_gb)
            && may(s.highlight_limit_deletes, s.highlight_limit_gb)
        {
            return RoomAsked::default(); // nothing to ask, whatever there is
        }
        self.asks_for_room_in(&self.recordings())
    }

    /// The same for who has the list of [`Self::recordings`] already. Making it takes a while.
    pub fn asks_for_room_in(&self, list: &[Recording]) -> RoomAsked {
        let settings = self.settings();
        if self.keeps_everything() {
            return RoomAsked::default();
        }
        let ask = |may: bool, limit_gb, highlights| {
            if may {
                Deletes::default()
            } else {
                deletes(list, limit_gb, highlights)
            }
        };
        // Those that nobody has decided about would go first, and that is a question of its own.
        let undecided = list.iter().any(|r| r.undecided);
        let highlights = settings.highlight_limit_deletes || undecided;
        RoomAsked {
            storage: ask(settings.storage_limit_deletes, settings.storage_limit_gb, false),
            highlights: ask(highlights, settings.highlight_limit_gb, true),
        }
    }

    /// The player lets one limit or both delete the oldest, now and from now on. If openclip has begun
    /// to look for videos since it asked, it asks again with all of them.
    pub fn make_room(&self, storage: bool, highlights: bool) -> Result<()> {
        if self.is_searching() {
            return Err(Error::Searching);
        }
        if self.keeps_everything() {
            return Ok(());
        }
        self.note(|s| {
            s.storage_limit_deletes |= storage;
            s.highlight_limit_deletes |= highlights;
        })?;
        self.enforce_limit();
        Ok(())
    }

    /// The player doesn't want to decide about one limit or both now.
    pub fn put_off_room(&self, storage: bool, highlights: bool) -> Result<()> {
        self.note(|s| {
            s.storage_room_asked |= storage;
            s.highlight_room_asked |= highlights;
        })
    }

    /// Sets a limit after the player was shown what it deletes. Both are saved together, so that the
    /// yes can't count for the limit there was before.
    pub fn agree_to_limit(&self, limit_gb: u32, highlights: bool) -> Result<()> {
        let may = !self.keeps_everything();
        {
            let mut settings = lock(&self.settings);
            let mut new = self.with_shown_limits(settings.clone());
            if highlights {
                (new.highlight_limit_gb, new.highlight_limit_deletes) = (limit_gb, may);
            } else {
                (new.storage_limit_gb, new.storage_limit_deletes) = (limit_gb, may);
            }
            self.set_limits_aside(&mut new, &settings)?;
            new.save(&self.data_dir.join("settings.json"))?;
            *settings = new;
        }
        self.enforce_limit();
        Ok(())
    }

    pub fn keep_undecided(&self) -> Result<()> {
        lock(&self.library).keep_undecided()
    }

    /// Whether the library was damaged and the player hasn't said yet that it may go on. Until then
    /// no storage limit deletes anything, because favorites may have lost their star.
    pub fn library_damaged(&self) -> bool {
        lock(&self.library).is_damaged()
    }

    /// Whether videos may still be missing from the library, because openclip just started.
    pub fn is_searching(&self) -> bool {
        self.searches.load(SeqCst) > 0
    }

    /// The player has read that, or that the limits were lost with the settings. The limits apply again
    /// from the next recording on. Not before every video is listed, because a favorite that turns up
    /// later would have no star.
    pub fn accept_library(&self) -> Result<()> {
        if self.is_searching() {
            return Err(Error::Searching);
        }
        if self.settings().limits_lost {
            self.note(|s| s.limits_lost = false)?;
        }
        if self.library_damaged() {
            lock(&self.library).accept()?;
        }
        Ok(())
    }

    /// Deletes all of them that can be, and returns what was in the way of the others.
    pub fn delete_undecided(&self) -> Result<()> {
        self.undecided().iter().map(|r| self.delete(r.id)).fold(Ok(()), Result::and)
    }

    /// Starts a session, or ends the running one and returns it. Turns the recorder on if needed.
    pub fn toggle_session(&self) -> Result<Option<Recording>> {
        if !self.status().buffering {
            self.start()?;
        }
        let ended = self.with_recorder(|r| {
            let running = self.status().session;
            self.wake(r)?;
            if !running {
                *lock(&self.session_game) = self.game_in(r.as_ref());
            }
            let result =
                if running { r.stop_session().map(Some) } else { r.start_session().map(|()| None) };
            let mut status = lock(&self.status);
            // Also when ending it went wrong, or it could never be ended.
            status.session = !running && result.is_ok();
            status.session_since_ms = status.session.then(now_ms);
            result.map_err(Error::Recorder)
        });
        let result = match ended {
            Ok(path) => path.map(|path| self.keep(&path, Kind::Session)).transpose(),
            Err(e) => {
                self.find_recordings(); // what there is of the session
                Err(e)
            }
        };
        // Settings that were changed during the session have waited for this.
        if let Err(e) = self.apply_settings() {
            log::warn!("the recorder did not start with the new settings: {e}");
        }
        result
    }

    /// Changes some of the settings, by the names they have in the settings file, and leaves the
    /// others as they are now. Otherwise the same as [`Self::update_settings`].
    pub fn change_settings(
        &self,
        changes: serde_json::Map<String, serde_json::Value>,
    ) -> Result<()> {
        self.edit_settings(|now| now.with(changes))
    }

    /// Saves the settings. The recorder restarts if they change how it records, except during a
    /// session: that carries on, and they apply as soon as it ends.
    pub fn update_settings(&self, new: Settings) -> Result<()> {
        self.edit_settings(|_| Ok(new))
    }

    fn edit_settings(&self, edit: impl FnOnce(&Settings) -> Result<Settings>) -> Result<()> {
        let limits = |s: &Settings| (s.storage_limit_gb, s.highlight_limit_gb);
        let (old, new) = {
            let mut settings = lock(&self.settings);
            let shown = self.with_shown_limits(settings.clone());
            let mut new = edit(&shown)?.sanitized();
            new.extension = settings.extension;
            // The window may not have heard yet of what the recorder noted down here.
            new.started |= settings.started;
            new.limits_lost = settings.limits_lost;
            // Only the player can say that, and is asked again about another limit.
            // The yes also ends with a lower one, because what that deletes may be on a drive that
            // isn't plugged in now.
            let (storage, highlights) = (new.storage_limit_gb, new.highlight_limit_gb);
            let (was_storage, was_highlights) = limits(&shown);
            let lower = |now, before| now != 0 && (before == 0 || now < before);
            new.storage_limit_deletes =
                settings.storage_limit_deletes && !lower(storage, was_storage);
            new.highlight_limit_deletes =
                settings.highlight_limit_deletes && !lower(highlights, was_highlights);
            new.storage_room_asked = settings.storage_room_asked && storage == was_storage;
            new.highlight_room_asked =
                settings.highlight_room_asked && highlights == was_highlights;
            // Another folder may be on another drive.
            new.space_warned =
                settings.space_warned && new.recordings_dir == settings.recordings_dir;
            new.picture_chosen = settings.picture_chosen || new.picture() != settings.picture();
            new.wayland_token = settings.wayland_token.clone();
            // These go together with the file in the game's folder, and have methods of their own.
            new.cs2_highlights = settings.cs2_highlights;
            new.geometry_dash_highlights = settings.geometry_dash_highlights;
            new.cs2_told = settings.cs2_told;
            new.cs2_shown = settings.cs2_shown;
            new.cs2_secret = settings.cs2_secret.clone();
            if let Some(folder) = &new.recordings_dir {
                if new.recordings_dir != settings.recordings_dir {
                    self.check_recordings_dir(folder)?;
                    moving::check_writable(folder)?;
                }
            }
            self.set_limits_aside(&mut new, &settings)?;
            new.save(&self.data_dir.join("settings.json"))?;
            (std::mem::replace(&mut *settings, new.clone()), new)
        };
        // Before the limits: what is found may have to be kept from them.
        if new.recordings_dir != old.recordings_dir {
            self.find_old_recordings();
        }
        if limits(&new) != limits(&old) {
            self.enforce_limit();
        }
        self.apply_settings()
    }

    /// Notes down that highlights of a game are on or off.
    pub fn set_highlights(&self, game: Game, on: bool) -> Result<()> {
        self.note(|s| match game {
            Game::Cs2 => s.cs2_highlights = Some(on),
            Game::GeometryDash => s.geometry_dash_highlights = Some(on),
        })
    }

    /// Notes down that the player knows that the recorder turns on together with CS2.
    pub fn set_cs2_told(&self) -> Result<()> {
        self.note(|s| s.cs2_told = true)
    }

    /// Notes down that the player has been shown their first highlights.
    pub fn set_cs2_shown(&self) -> Result<()> {
        self.note(|s| s.cs2_shown = true)
    }

    pub fn set_cs2_secret(&self, secret: &str) -> Result<()> {
        self.note(|s| s.cs2_secret = Some(secret.to_owned()))
    }

    /// Changes settings that the recorder doesn't care about. They stay as they were if they can't
    /// be saved.
    fn note(&self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut settings = lock(&self.settings);
        let mut new = settings.clone();
        change(&mut new);
        new.save(&self.data_dir.join("settings.json"))?;
        *settings = new;
        Ok(())
    }

    pub fn microphones(&self) -> Result<Vec<Microphone>> {
        self.with_recorder(|r| r.microphones().map_err(Error::Recorder))
    }

    /// Records into `folder` from now on, and moves every recording that isn't there yet into it.
    /// `progress` gets how much is done, from 0 to 1.
    pub fn move_recordings(
        &self,
        folder: &Path,
        cancel: &Cancel,
        progress: impl Fn(f64),
    ) -> Result<Moved> {
        let _alone = self.export()?;
        drop(lock(&self.taking_sound));
        self.check_recordings_dir(folder)?;
        let _nothing_sent = self.hold_copies();
        moving::check_writable(folder)?;
        if !moving::same_folder(&self.recordings_dir(), folder) {
            // First, so a crash halfway leaves the moved ones where the next start looks for them.
            self.edit_settings(|now| {
                Ok(Settings { recordings_dir: Some(folder.to_owned()), ..now.clone() })
            })?;
        }
        progress(0.0);
        drop(self.wait_for_cuts()); // or they would stay behind in the old folder
        let list = self.outside(folder);
        let total = list.iter().map(|r| r.size_bytes).sum::<u64>().max(1);
        let (mut before, mut result) = (0, Moved::default());
        for (n, r) in list.iter().enumerate() {
            let mut done = before;
            let report = |bytes| {
                done += bytes;
                progress((done as f64 / total as f64).min(1.0));
            };
            let noted = |to: &Path| lock(&self.library).relocate(r.id, to);
            let copied = self.clip_before_move(r);
            match moving::move_file(&r.path, folder, cancel, report, noted) {
                Ok(to) => {
                    result.moved += 1;
                    if let Some(id) = copied {
                        self.clip_was_moved(&id, &to);
                    }
                }
                Err(Error::Cancelled) => {
                    result.cancelled = true;
                    result.stayed += list.len() - n;
                    break;
                }
                // Deleted while it was being moved.
                Err(_) if self.recording(r.id).is_err() => {}
                Err(e) => {
                    log::warn!("{} stays where it is: {e}", r.path.display());
                    result.stayed += 1;
                    result.problem.get_or_insert_with(|| e.to_string());
                }
            }
            before += r.size_bytes;
            progress((before as f64 / total as f64).min(1.0));
        }
        Ok(result)
    }

    /// Fails while something else is being written or moved.
    fn export(&self) -> Result<MutexGuard<'_, ()>> {
        match self.exporting.try_lock() {
            Ok(guard) => Ok(guard),
            Err(TryLockError::Poisoned(e)) => Ok(e.into_inner()),
            Err(TryLockError::WouldBlock) => Err(Error::Busy),
        }
    }

    /// Whether a clip or a copy is being written, or recordings are being moved.
    pub fn is_exporting(&self) -> bool {
        self.export().is_err()
    }

    /// The recordings that aren't in `folder`.
    pub fn outside(&self, folder: &Path) -> Vec<Recording> {
        let mut list = self.recordings();
        keep_outside(&mut list, folder);
        list
    }

    pub fn recordings(&self) -> Vec<Recording> {
        lock(&self.library).list()
    }

    pub fn recording(&self, id: u64) -> Result<Recording> {
        lock(&self.library).get(id).cloned()
    }

    pub fn rename(&self, id: u64, title: &str) -> Result<()> {
        lock(&self.library).rename(id, title)?;
        self.note_change(id);
        Ok(())
    }

    pub fn set_favorite(&self, id: u64, favorite: bool) -> Result<()> {
        lock(&self.library).set_favorite(id, favorite)?;
        self.note_change(id);
        Ok(())
    }

    pub fn delete(&self, id: u64) -> Result<()> {
        let copy = self.copy_of(id);
        lock(&self.library).delete(id)?;
        self.note_deleted(copy);
        let _ = fs::remove_file(self.thumbnail_path(id));
        self.drop_sounds(|of| of == id);
        Ok(())
    }

    /// Saves part of a recording as a new clip, as loud as `levels`. The original stays as it is.
    pub fn trim(&self, id: u64, (start_ms, end_ms): Range, levels: Levels) -> Result<Recording> {
        let ffmpeg = self.ffmpeg.as_ref().ok_or(Error::NoFfmpeg)?;
        let alone = self.export()?;
        let source = self.recording(id)?;
        let end_ms = end_ms.min(source.duration_ms);
        let sound = sound_of(ffmpeg, &source, levels)?;
        let stem = source.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        // Keeps the "Clip" at the front that marks files openclip made.
        let stem = stem.strip_prefix("Session ").map(|s| format!("Clip {s}")).unwrap_or(stem);
        let output = (1..)
            .map(|n| source.path.with_file_name(format!("{stem} trim {n}.mp4")))
            .find(|p| !p.exists())
            .expect("there is always a next number");
        ffmpeg.cut(&source.path, &output, (start_ms, end_ms), &sound)?;
        drop(alone);
        // It is whole, so it is kept even if it can't be measured.
        let duration = ffmpeg.duration_ms(&output).unwrap_or(end_ms - start_ms);
        let title = format!("{} (trim)", source.title.trim_end_matches(" (trim)"));
        let clip = lock(&self.library).add(&output, Kind::Clip, &title, duration)?;
        let clip = lock(&self.library).set_game(clip.id, source.game)?;
        self.enforce_limit();
        Ok(clip)
    }

    /// A file of `start_ms..end_ms` that Discord takes. That is the recording itself if it already
    /// fits, and otherwise a smaller copy in a folder of its own, outside the library.
    pub fn copy_for_discord(
        &self,
        id: u64,
        (start_ms, end_ms): Range,
        levels: Levels,
        cancel: &Cancel,
        progress: impl Fn(f64),
    ) -> Result<PathBuf> {
        let source = self.recording(id)?;
        let end_ms = end_ms.min(source.duration_ms);
        let limit = self.settings().discord_bytes();
        let whole = start_ms == 0 && end_ms == source.duration_ms && levels == Levels::default();
        if whole && source.size_bytes <= limit {
            return Ok(source.path);
        }
        let ffmpeg = self.ffmpeg.as_ref().ok_or(Error::NoFfmpeg)?;
        let folder = source.path.with_file_name("Discord");
        fs::create_dir_all(&folder)?;
        let output = free_name(&folder, &source.path);
        let sound = sound_of(ffmpeg, &source, levels)?;
        let range = (start_ms, end_ms);
        ffmpeg.shrink(&source.path, &output, (range, &sound), limit, cancel, progress)?;
        Ok(output)
    }

    /// A file of `start_ms..end_ms` to paste somewhere else, in full quality. That is the recording
    /// itself if nothing was changed, and otherwise a copy that is deleted after a day.
    pub fn copy_file(&self, id: u64, (start_ms, end_ms): Range, levels: Levels) -> Result<PathBuf> {
        let source = self.recording(id)?;
        let end_ms = end_ms.min(source.duration_ms);
        if start_ms == 0 && end_ms == source.duration_ms && levels == Levels::default() {
            return Ok(source.path);
        }
        let ffmpeg = self.ffmpeg.as_ref().ok_or(Error::NoFfmpeg)?;
        let _alone = self.export()?;
        self.drop_old_copies();
        let folder = self.data_dir.join("copies");
        fs::create_dir_all(&folder)?;
        let output = free_name(&folder, &source.path);
        let sound = sound_of(ffmpeg, &source, levels)?;
        ffmpeg.cut(&source.path, &output, (start_ms, end_ms), &sound)?;
        Ok(output)
    }

    /// Whether the game and the microphone are on tracks of their own.
    pub fn is_split(&self, id: u64) -> Result<bool> {
        self.ffmpeg.as_ref().ok_or(Error::NoFfmpeg)?.is_split(&self.recording(id)?.path)
    }

    /// One sound track of a recording, as a file. Taken out the first time it is asked for, and kept
    /// until another recording's is.
    pub fn sound(&self, id: u64, track: usize) -> Result<PathBuf> {
        let recording = self.recording(id)?;
        let folder = self.data_dir.join("sounds");
        let path = folder.join(format!("{id}-{track}.m4a"));
        let _one_at_a_time = lock(&self.taking_sound);
        if !path.is_file() {
            let ffmpeg = self.ffmpeg.as_ref().ok_or(Error::NoFfmpeg)?;
            self.drop_sounds(|of| of != id);
            fs::create_dir_all(&folder)?;
            ffmpeg.extract_sound(&recording.path, &path, track)?;
        }
        Ok(path)
    }

    fn drop_sounds(&self, of: impl Fn(u64) -> bool) {
        for path in files_in(&self.data_dir.join("sounds")) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let id = name.split_once('-').and_then(|(id, _)| id.parse().ok());
            if id.is_none_or(&of) {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// What was copied yesterday has been pasted by now.
    pub fn drop_old_copies(&self) {
        for path in files_in(&self.data_dir.join("copies")) {
            let made = fs::metadata(&path).and_then(|m| m.modified());
            if made.is_ok_and(|t| t.elapsed().is_ok_and(|age| age > COPIES_STAY)) {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// The recording's thumbnail, made the first time it is asked for.
    pub fn thumbnail(&self, id: u64) -> Result<PathBuf> {
        let path = self.thumbnail_path(id);
        if path.is_file() {
            return Ok(path);
        }
        let _one_at_a_time = lock(&self.making_thumbnail);
        // Another request may have made it in the meantime.
        if !path.is_file() {
            let ffmpeg = self.ffmpeg.as_ref().ok_or(Error::NoFfmpeg)?;
            let recording = self.recording(id)?;
            fs::create_dir_all(self.data_dir.join("thumbnails"))?;
            ffmpeg.thumbnail(&recording.path, &path, recording.duration_ms / 2)?;
        }
        Ok(path)
    }

    fn thumbnail_path(&self, id: u64) -> PathBuf {
        self.data_dir.join("thumbnails").join(format!("{id}.jpg"))
    }

    fn with_recorder<T>(&self, f: impl FnOnce(&mut Box<dyn Recorder>) -> Result<T>) -> Result<T> {
        f(lock(&self.recorder).as_mut().ok_or(Error::NotReady)?)
    }

    fn keep(&self, path: &Path, kind: Kind) -> Result<Recording> {
        if fs::metadata(path)?.len() == 0 {
            fs::remove_file(path)?;
            return Err(Error::Empty);
        }
        let duration = self.ffmpeg.as_ref().and_then(|f| f.duration_ms(path).ok()).unwrap_or(0);
        let title = path.file_stem().unwrap_or_default().to_string_lossy();
        let mut recording = lock(&self.library).add(path, kind, &title, duration)?;
        if kind == Kind::Session {
            let game = lock(&self.session_game).take();
            recording = lock(&self.library).set_game(recording.id, game)?;
        }
        self.enforce_limit();
        Ok(recording)
    }

    /// Lists what openclip made in the recordings folder and doesn't know of.
    fn find_recordings(&self) {
        let _search = self.search();
        self.adopt(self.unlisted());
    }

    /// The same in a folder that was just chosen. Recordings that openclip doesn't know there are from
    /// before it was installed again, say. Their stars are lost, and the limits may be too, so the
    /// player is asked before anything is deleted.
    fn find_old_recordings(&self) {
        let files = self.unlisted();
        let known = |p: &PathBuf| lock(&self.library).lists(p) || self.is_being_written(p);
        let (known, files): (Vec<_>, Vec<_>) = files.into_iter().partition(known);
        if files.is_empty() {
            return self.adopt(known); // only their length is missing
        }
        // Nobody can confirm that while some are still missing.
        let _search = self.search();
        if let Err(e) = lock(&self.library).set_damaged() {
            log::warn!("could not note down that stars may be missing: {e}");
        }
        if let Err(e) = self.note(Settings::lose_limits) {
            log::warn!("could not note down that the limits may be wrong: {e}");
        }
        self.adopt(files);
    }

    /// Whether this is the session that still runs. It is listed once it ends.
    fn is_being_written(&self, path: &Path) -> bool {
        let Some(since) = self.status().session_since_ms else { return false };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let changed = fs::metadata(path).and_then(|m| m.modified()).ok();
        let changed = changed.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        // Some drives round that to two seconds.
        name.starts_with("Session ")
            && changed.is_some_and(|t| t.as_millis() + 2_000 >= u128::from(since))
    }

    /// The files in the folder that should be in the library. While something is being recorded,
    /// its unfinished file is one of them.
    pub fn unlisted(&self) -> Vec<PathBuf> {
        let dir = self.recordings_dir();
        lock(&self.library).strays(&dir).unwrap_or_else(|e| {
            log::warn!("could not look for recordings in {}: {e}", dir.display());
            Vec::new()
        })
    }

    /// Lists what [`Self::unlisted`] found at the start.
    pub fn search_first(&self, files: Vec<PathBuf>) {
        let _search = Search(&self.searches);
        self.adopt(files);
    }

    /// Goes on until what it returns is dropped.
    fn search(&self) -> Search<'_> {
        self.searches.fetch_add(1, SeqCst);
        Search(&self.searches)
    }

    fn adopt(&self, files: Vec<PathBuf>) {
        // The library was gone while these were out of reach, as on a drive that wasn't plugged in.
        if !files.is_empty() && lock(&self.library).is_lost() {
            if let Err(e) = lock(&self.library).set_damaged() {
                log::warn!("could not note down that stars may be missing: {e}");
            }
        }
        let Some(ffmpeg) = &self.ffmpeg else { return };
        for path in files {
            // Files that can't be played stay out. Looking takes a while, so the library isn't
            // kept locked for it.
            let Ok(duration) = ffmpeg.duration_ms(&path) else { continue };
            if let Err(e) = lock(&self.library).adopt(&path, duration) {
                log::warn!("could not list {}: {e}", path.display());
            }
        }
    }

    /// Numbers start over if the library was damaged, and then an old thumbnail would show up on a
    /// new recording.
    fn drop_old_thumbnails(&self) {
        let library = lock(&self.library);
        for path in files_in(&self.data_dir.join("thumbnails")) {
            let id = path.file_stem().and_then(|s| s.to_str()?.parse().ok());
            if library.is_damaged() || !id.is_some_and(|id| library.knows(id)) {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// Deletes nothing while the limits may not be the player's own, or before the player has said
    /// that they may delete.
    fn enforce_limit(&self) {
        let settings = self.settings();
        if settings.limits_lost || self.has_extension() {
            return;
        }
        let limits = [
            (settings.storage_limit_bytes(), settings.storage_limit_deletes, false),
            (settings.highlight_limit_bytes(), settings.highlight_limit_deletes, true),
        ];
        for (limit, may_delete, highlights) in limits {
            let Some(limit) = limit.filter(|_| may_delete) else { continue };
            let gone = lock(&self.library).enforce_limit(limit, highlights);
            for id in gone {
                let _ = fs::remove_file(self.thumbnail_path(id));
                self.drop_sounds(|of| of == id);
            }
        }
    }

    /// Deletes what a crash left of files that were being cut or made smaller.
    fn drop_unfinished(&self) {
        let folder = self.recordings_dir();
        let cuts = files_in(&folder).filter(|p| is_unfinished_cut(p));
        let copies = files_in(&folder.join("Discord")).filter(|p| is_unfinished_copy(p));
        let fetched = files_in(&folder).filter(|p| files::is_unfinished(p));
        for path in cuts.chain(copies).chain(fetched) {
            if let Err(e) = fs::remove_file(&path) {
                log::warn!("could not delete {}: {e}", path.display());
            }
        }
    }

    fn remember_wayland_token(&self, recorder: &dyn Recorder) {
        let Some(token) = recorder.wayland_token() else { return };
        let mut settings = lock(&self.settings);
        if settings.wayland_token.as_ref() != Some(&token) {
            settings.wayland_token = Some(token);
            if let Err(e) = settings.save(&self.data_dir.join("settings.json")) {
                log::warn!("could not remember the chosen screen: {e}");
            }
        }
    }
}

fn space_on(dir: &Path) -> Option<u64> {
    dir.ancestors().find(|d| d.exists()).and_then(|d| fs4::available_space(d).ok())
}

fn deletes(list: &[Recording], limit_gb: u32, highlights: bool) -> Deletes {
    let Some(limit) = settings::bytes(limit_gb) else { return Deletes::default() };
    let plan = library::cleanup_plan(list, limit, highlights);
    Deletes { count: plan.len(), bytes: plan.iter().map(|r| r.size_bytes).sum() }
}

/// Drops the recordings that are in `folder` from a list.
pub fn keep_outside(list: &mut Vec<Recording>, folder: &Path) {
    let mut known: Vec<(PathBuf, bool)> = Vec::new();
    list.retain(|r| {
        let parent = r.path.parent().unwrap_or(Path::new(""));
        if let Some((_, inside)) = known.iter().find(|(p, _)| p == parent) {
            return !inside;
        }
        let inside = moving::same_folder(parent, folder);
        known.push((parent.to_owned(), inside));
        !inside
    });
}

/// How often a recorder that won't start is tried again.
const TRIES: u32 = 10;
/// A recorder that ran this long is as good as new.
const FORGIVEN_AFTER: Duration = Duration::from_secs(600);
/// How long a copy waits to be pasted.
const COPIES_STAY: Duration = Duration::from_secs(24 * 3600);
const CUTS_TAKE_AT_MOST: Duration = Duration::from_secs(30);

/// What OBS calls its encoder that runs on the processor.
const PROCESSOR: &str = "obs_x264";
/// Apple's. The ones for a graphics card have a longer name.
const PROCESSOR_OF_A_MAC: &str = "com.apple.videotoolbox.videoencoder.h264";

fn is_processor(encoder: &str) -> bool {
    [PROCESSOR, PROCESSOR_OF_A_MAC].contains(&encoder)
}

/// Follows the name of a file that highlights are cut from. The library doesn't list ".part" files.
const UNCUT: &str = " uncut.part.mp4";

/// Only for names that nobody but openclip gives: people keep files of their own in this folder.
fn is_unfinished_cut(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // As if it had been finished, to see whether it would have been openclip's.
    let done = |stem: &str| path.with_file_name(format!("{stem}.mp4"));
    let uncut = name.strip_suffix(UNCUT).map(|stem| done(&format!("{stem} highlight 1")));
    uncut.is_some_and(|p| library::is_highlight(&p))
        || name
            .strip_suffix(".part.mp4")
            .map(done)
            .is_some_and(|p| library::is_highlight(&p) || library::is_trim(&p))
}

/// A copy for Discord, or the encoder's notes for one.
fn is_unfinished_copy(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.split_once(".part.").is_some_and(|(stem, rest)| {
        (rest == "mp4" || rest.starts_with("pass-0.log"))
            && library::is_ours(&path.with_file_name(format!("{stem}.mp4")))
    })
}

fn files_in(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder).into_iter().flatten().filter_map(|f| Some(f.ok()?.path()))
}

/// The name of a copy of `source` in `folder` that nothing has yet.
fn free_name(folder: &Path, source: &Path) -> PathBuf {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    std::iter::once(format!("{stem}.mp4"))
        .chain((2..).map(|n| format!("{stem} {n}.mp4")))
        .map(|name| folder.join(name))
        .find(|p| !p.exists())
        .expect("there is always a next number")
}

fn sound_of(ffmpeg: &Ffmpeg, source: &Recording, levels: Levels) -> Result<Sound> {
    if levels == Levels::default() {
        return Ok(Sound::Same);
    }
    Ok(Sound::new(levels, ffmpeg.sound_tracks(&source.path)?))
}

fn records_differently(a: &Settings, b: &Settings) -> bool {
    let recording = |s: &Settings| {
        (
            s.recordings_dir.clone(),
            (s.buffer_seconds, s.picture()),
            (s.capture, s.game_audio, s.microphone),
            s.game_audio && s.capture == CaptureMode::Game && s.only_game_audio,
            s.microphone.then(|| s.microphone_device.clone()),
        )
    };
    recording(a) != recording(b)
}

fn now_ms() -> u64 {
    chrono::Utc::now().timestamp_millis().try_into().unwrap_or(0)
}

/// A panic elsewhere must not lock the user out of their recordings.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlights::{Around, What};
    use std::sync::{
        atomic::{AtomicBool, AtomicUsize},
        Arc,
    };
    use tempfile::TempDir;

    /// Opens it and finds what isn't listed, as the app does.
    fn open(data_dir: &Path, recordings_dir: &Path) -> Result<Controller> {
        let c = Controller::open(data_dir, recordings_dir)?;
        c.search_first(c.unlisted());
        Ok(c)
    }

    /// Writes small files where the engine would write videos.
    #[derive(Default)]
    struct Fake {
        dir: PathBuf,
        running: bool,
        session: bool,
        files: u32,
        broken: Arc<AtomicBool>,
        refuses: Arc<AtomicBool>,
        blind: Arc<AtomicBool>,
        rests: Arc<AtomicBool>,
        late: Arc<AtomicBool>,
        encoder: Option<String>,
        likely: Option<String>,
        began: Arc<AtomicUsize>,
        /// What every clip holds. Empty files would do for anything that isn't cut.
        video: Option<PathBuf>,
        starts: Arc<Mutex<Vec<Settings>>>,
        game: Arc<Mutex<Option<String>>>,
    }

    impl Fake {
        fn write(&mut self, kind: &str) -> PathBuf {
            self.files += 1;
            let path = self.dir.join(format!("{kind} 2026-01-01 00-00-{:02}.mp4", self.files));
            fs::create_dir_all(&self.dir).unwrap();
            fs::write(&path, [0; 100]).unwrap();
            path
        }
    }

    impl Recorder for Fake {
        fn configure(&mut self, settings: &Settings, dir: &Path) {
            self.dir = dir.to_owned();
            self.starts.lock().unwrap().push(settings.clone());
        }
        fn start(&mut self) -> RecorderResult<()> {
            if self.refuses.load(SeqCst) {
                return Err("no encoder".into());
            }
            self.running = true;
            self.began.fetch_add(1, SeqCst);
            Ok(())
        }
        fn rest(&mut self) -> RecorderResult<()> {
            self.rests.store(true, SeqCst);
            Ok(())
        }
        fn wake(&mut self) -> RecorderResult<()> {
            self.rests.store(false, SeqCst);
            self.start()
        }
        fn stop(&mut self) -> RecorderResult<Option<PathBuf>> {
            self.running = false;
            self.rests.store(false, SeqCst);
            Ok(std::mem::take(&mut self.session).then(|| self.write("Session")))
        }
        fn save_clip(&mut self) -> RecorderResult<(PathBuf, Instant)> {
            if self.running {
                let path = self.write("Clip");
                if let Some(video) = &self.video {
                    fs::copy(video, &path).unwrap();
                }
                Ok((path, Instant::now()))
            } else {
                Err("the recorder is off".into())
            }
        }
        fn start_session(&mut self) -> RecorderResult<()> {
            self.session = true;
            Ok(())
        }
        fn stop_session(&mut self) -> RecorderResult<PathBuf> {
            self.session = false;
            if self.broken.load(SeqCst) {
                return Err("the drive is full".into());
            }
            Ok(self.write("Session"))
        }
        fn is_healthy(&self) -> bool {
            !self.broken.load(SeqCst)
        }
        fn sees_picture(&self) -> bool {
            !self.blind.load(SeqCst)
        }
        fn missed_frames(&mut self) -> f32 {
            f32::from(u8::from(self.late.load(SeqCst))) / 4.0
        }
        fn game(&self) -> Option<String> {
            lock(&self.game).clone()
        }
        fn encoder(&self) -> Option<String> {
            Some(self.encoder.clone().unwrap_or("fake".into()))
        }
        fn likely_encoder(&self) -> Option<String> {
            self.likely.clone()
        }
        fn wayland_token(&self) -> Option<String> {
            Some("token".into())
        }
        fn microphones(&self) -> RecorderResult<Vec<Microphone>> {
            Ok(Vec::new())
        }
    }

    /// What a test can do to the recorder while the controller has it.
    struct Switches {
        broken: Arc<AtomicBool>,
        refuses: Arc<AtomicBool>,
        blind: Arc<AtomicBool>,
        rests: Arc<AtomicBool>,
    }

    /// The next try, if there is one, doesn't wait any longer.
    fn due_now(c: &Controller) {
        let mut retry = lock(&c.retry);
        retry.at = retry.at.map(|_| Instant::now());
    }

    fn switchable() -> (TempDir, Controller, Switches) {
        let dir = tempfile::tempdir().unwrap();
        let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        let fake = Fake::default();
        let switches = Switches {
            broken: fake.broken.clone(),
            refuses: fake.refuses.clone(),
            blind: fake.blind.clone(),
            rests: fake.rests.clone(),
        };
        c.set_recorder(Box::new(fake));
        (dir, c, switches)
    }

    fn controller() -> (TempDir, Controller, Arc<Mutex<Vec<Settings>>>) {
        let dir = tempfile::tempdir().unwrap();
        let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        let fake = Fake::default();
        let starts = fake.starts.clone();
        c.set_recorder(Box::new(fake));
        (dir, c, starts)
    }

    #[test]
    fn nothing_breaks_before_the_engine_is_ready() {
        let dir = tempfile::tempdir().unwrap();
        let c = open(dir.path(), dir.path()).unwrap();
        assert!(!c.status().ready);
        assert!(matches!(c.save_clip(), Err(Error::NotReady)));
        assert!(matches!(c.toggle_session(), Err(Error::NotReady)));
        c.update_settings(Settings { fps: 30, ..Default::default() }).unwrap();
    }

    #[test]
    fn recordings_know_their_game() {
        let (_dir, c, _) = controller();
        let fake = Fake::default();
        let game = fake.game.clone();
        c.set_recorder(Box::new(fake));
        c.start().unwrap();
        assert_eq!(c.save_clip().unwrap().game, None);
        *lock(&game) = Some("Rocket League".into());
        assert_eq!(c.save_clip().unwrap().game.as_deref(), Some("Rocket League"));
        c.toggle_session().unwrap();
        c.check_condition();
        *lock(&game) = None; // closed before the session ended
        let session = c.toggle_session().unwrap().unwrap();
        assert_eq!(session.game.as_deref(), Some("Rocket League"));
        c.toggle_session().unwrap();
        assert_eq!(c.toggle_session().unwrap().unwrap().game, None, "not the one before");
    }

    #[test]
    fn saving_with_the_buffer_off_says_so() {
        let (_dir, c, _) = controller();
        assert_eq!(c.save_clip().unwrap_err().to_string(), "the recorder is off");
        assert!(c.recordings().is_empty());
    }

    #[test]
    fn clips_and_sessions_land_in_the_library() {
        let (dir, c, _) = controller();
        c.start().unwrap();
        assert_eq!(c.save_clip().unwrap().kind, Kind::Clip);
        assert!(c.toggle_session().unwrap().is_none());
        assert!(c.status().session);
        c.save_clip().unwrap();
        assert_eq!(c.toggle_session().unwrap().unwrap().kind, Kind::Session);
        assert!(!c.status().session && c.status().buffering);
        assert_eq!(c.recordings().len(), 3);
        assert!(c.recordings()[0].path.starts_with(dir.path().join("videos")));
    }

    #[test]
    fn the_session_hotkey_works_with_the_buffer_off() {
        let (_dir, c, _) = controller();
        c.toggle_session().unwrap();
        assert!(c.status().session && c.status().buffering);
    }

    #[test]
    fn says_since_when_it_has_been_recording() {
        let (_dir, c, _) = controller();
        assert_eq!((c.status().buffering_since_ms, c.status().session_since_ms), (None, None));
        c.start().unwrap();
        let since = c.status().buffering_since_ms;
        assert!(since.is_some_and(|ms| now_ms() - ms < 5_000));
        c.toggle_session().unwrap();
        assert!(c.status().session_since_ms >= since);
        c.toggle_session().unwrap();
        assert_eq!((c.status().buffering_since_ms, c.status().session_since_ms), (since, None));
    }

    #[test]
    fn stopping_keeps_a_running_session() {
        let (_dir, c, _) = controller();
        c.toggle_session().unwrap();
        assert_eq!(c.stop().unwrap().unwrap().kind, Kind::Session);
        assert_eq!(c.status(), Status { ready: true, ..Default::default() });
        assert_eq!(c.recordings().len(), 1);
    }

    #[test]
    fn only_recording_settings_restart_the_recorder() {
        let (_dir, c, starts) = controller();
        c.start().unwrap();
        c.update_settings(Settings { clip_hotkey: "F7".into(), ..c.settings() }).unwrap();
        c.update_settings(Settings { toured: true, check_updates: false, ..c.settings() }).unwrap();
        assert_eq!(starts.lock().unwrap().len(), 1);
        c.update_settings(Settings { fps: 30, ..c.settings() }).unwrap();
        assert_eq!(starts.lock().unwrap().last().unwrap().fps, 30);
        assert_eq!(starts.lock().unwrap().len(), 2);
    }

    #[test]
    fn choosing_a_microphone_only_matters_while_one_is_recorded() {
        let (_dir, c, starts) = controller();
        c.start().unwrap();
        let mic = |name: &str| Some(Microphone { id: name.into(), name: name.into() });
        c.update_settings(Settings { microphone_device: mic("a"), ..c.settings() }).unwrap();
        assert_eq!(starts.lock().unwrap().len(), 1);
        c.update_settings(Settings { microphone: true, ..c.settings() }).unwrap();
        c.update_settings(Settings { microphone_device: mic("b"), ..c.settings() }).unwrap();
        assert_eq!(starts.lock().unwrap().len(), 3);
    }

    #[test]
    fn moving_takes_every_recording_along() {
        let (dir, c, _) = controller();
        c.start().unwrap();
        let first = c.save_clip().unwrap();
        c.rename(first.id, "Ace").unwrap();
        c.set_favorite(first.id, true).unwrap();
        c.save_clip().unwrap();
        let (old, new) = (dir.path().join("videos"), dir.path().join("elsewhere/new"));
        fs::write(old.join("holiday.mp4"), "not openclip's").unwrap();
        assert_eq!(c.outside(&new).len(), 2);

        let seen = Mutex::new(Vec::new());
        let result =
            c.move_recordings(&new, &Cancel::default(), |p| seen.lock().unwrap().push(p)).unwrap();
        assert_eq!(result, Moved { moved: 2, ..Default::default() });
        assert_eq!(seen.lock().unwrap().last(), Some(&1.0));
        assert_eq!(c.recordings_dir(), new);
        assert!(c.outside(&new).is_empty());
        let ace = c.recording(first.id).unwrap();
        assert!(ace.path.starts_with(&new) && ace.path.is_file());
        assert_eq!((ace.title.as_str(), ace.favorite), ("Ace", true));
        assert!(!c.library_damaged() && !c.settings().limits_lost, "nothing was lost");
        assert_eq!(fs::read_dir(&old).unwrap().count(), 1); // what isn't openclip's stays

        // New recordings go there, and moving again has nothing to do.
        c.save_clip().unwrap();
        assert!(c.outside(&new).is_empty());
        assert_eq!(c.move_recordings(&new, &Cancel::default(), |_| ()).unwrap(), Moved::default());
    }

    #[test]
    fn stopping_a_move_leaves_the_rest_where_they_were() {
        let (dir, c, _) = controller();
        c.start().unwrap();
        for _ in 0..3 {
            c.save_clip().unwrap();
        }
        let (new, stop) = (dir.path().join("new"), Cancel::default());
        let result = c
            .move_recordings(&new, &stop, |p| {
                if p > 0.0 {
                    stop.cancel()
                }
            })
            .unwrap();
        assert_eq!((result.moved, result.stayed, result.cancelled), (1, 2, true));
        assert_eq!(c.recordings().len(), 3);
        assert_eq!(c.outside(&new).len(), 2);
    }

    #[test]
    fn a_move_that_was_cut_off_loses_nothing() {
        let (dir, c, _) = controller();
        c.start().unwrap();
        let (moved, left) = (c.save_clip().unwrap(), c.save_clip().unwrap());
        c.rename(moved.id, "Ace").unwrap();
        // The power went out with one file moved but not noted down, and another half copied.
        let new = dir.path().join("new");
        fs::create_dir(&new).unwrap();
        c.update_settings(Settings { recordings_dir: Some(new.clone()), ..c.settings() }).unwrap();
        drop(c);
        fs::rename(&moved.path, new.join(moved.path.file_name().unwrap())).unwrap();
        let part = moving::unfinished(&new.join(left.path.file_name().unwrap()));
        fs::write(&part, "half").unwrap();

        let c = open(&dir.path().join("data"), dir.path()).unwrap();
        assert_eq!(c.recordings().len(), 2);
        assert_eq!(c.recording(moved.id).unwrap().title, "Ace");
        assert_eq!(c.outside(&new), [left]);
        assert!(!part.exists());
    }

    #[test]
    fn a_folder_that_cannot_be_used_changes_nothing() {
        let (dir, c, _) = controller();
        c.start().unwrap();
        c.save_clip().unwrap();
        let before = c.recordings_dir();
        let file = dir.path().join("a file");
        fs::write(&file, "").unwrap();
        assert!(c.move_recordings(&file, &Cancel::default(), |_| ()).is_err());
        assert_eq!(c.recordings_dir(), before);
        assert!(c.outside(&before).is_empty());
    }

    #[test]
    fn changing_settings_never_cuts_a_session_short() {
        let (_dir, c, starts) = controller();
        c.toggle_session().unwrap();
        c.update_settings(Settings { fps: 30, ..c.settings() }).unwrap();
        assert!(c.status().session && c.status().restart_needed);
        assert_eq!(starts.lock().unwrap().len(), 1);
    }

    #[test]
    fn remembers_the_wayland_screen_across_launches() {
        let (dir, c, _) = controller();
        let before = c.settings();
        c.start().unwrap();
        c.save_clip().unwrap();
        c.update_settings(before).unwrap(); // from a window that hasn't heard of it yet
        drop(c);
        let c = open(&dir.path().join("data"), dir.path()).unwrap();
        assert_eq!(c.settings().wayland_token.as_deref(), Some("token"));
    }

    #[test]
    fn remembers_that_someone_started_the_recorder() {
        let (dir, c, _) = controller();
        let before = c.settings();
        assert!(!before.started);
        c.start().unwrap();
        c.update_settings(before).unwrap();
        let reopen = || open(&dir.path().join("data"), dir.path()).unwrap();
        assert!(reopen().settings().started);
    }

    #[test]
    fn trims_become_new_clips() {
        let (dir, c, _) = controller();
        let videos = dir.path().join("videos");
        fs::create_dir_all(&videos).unwrap();
        let path = videos.join("Session a.mp4");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=4:s=64x64:r=30"])
            .args(["-c:v", "mpeg4", "-g", "30"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(ok.success());
        let source = c.keep(&path, Kind::Session).unwrap();
        assert!((3_900..=4_100).contains(&source.duration_ms));

        // An end past the end of the video means the end of the video.
        let first = c.trim(source.id, (2_000, 99_000), Levels::default()).unwrap();
        assert_eq!(first.path, videos.join("Clip a trim 1.mp4"));
        assert_eq!((first.title.as_str(), first.kind), ("Session a (trim)", Kind::Clip));
        assert!((1_900..=2_100).contains(&first.duration_ms), "{}", first.duration_ms);
        assert_eq!(
            c.trim(source.id, (0, 1_000), Levels::default()).unwrap().path,
            videos.join("Clip a trim 2.mp4")
        );
        assert!(matches!(
            c.trim(source.id, (5_000, 9_000), Levels::default()),
            Err(Error::BadTrim)
        ));

        let thumb = c.thumbnail(first.id).unwrap();
        assert!(thumb.is_file());
        c.delete(first.id).unwrap();
        assert!(!thumb.exists() && !first.path.exists() && source.path.exists());
    }

    #[test]
    fn files_to_paste_are_the_recording_or_a_copy_for_a_day() {
        let (dir, c, _) = controller();
        let path = dir.path().join("videos/Clip 2026-12-31 19-07-00.mp4");
        video(&path);
        let id = c.keep(&path, Kind::Clip).unwrap().id;
        let all = Levels::default();
        assert_eq!(c.copy_file(id, (0, 99_000), all).unwrap(), path);
        let part = c.copy_file(id, (0, 500), all).unwrap();
        assert_ne!(part, path);
        assert_eq!(c.recordings().len(), 1);

        // Another one doesn't replace it, because it may not have been pasted yet.
        let again = c.copy_file(id, (0, 500), all).unwrap();
        assert!(part.is_file() && again.is_file() && part != again);
        let yesterday = std::time::SystemTime::now() - COPIES_STAY - Duration::from_secs(60);
        fs::File::options().write(true).open(&part).unwrap().set_modified(yesterday).unwrap();
        c.drop_old_copies();
        assert!(!part.exists() && again.is_file() && path.is_file());
        assert!(!c.is_split(id).unwrap());
    }

    fn video(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let ok = std::process::Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=1:s=64x64:r=30"])
            .args(["-c:v", "mpeg4"])
            .arg(path)
            .status()
            .unwrap();
        assert!(ok.success());
    }

    #[test]
    fn leaves_other_peoples_videos_alone() {
        let dir = tempfile::tempdir().unwrap();
        let videos = dir.path().join("videos");
        video(&videos.join("Clip from my holiday.mp4"));
        video(&videos.join("Clip 2026-12-31 19-07-00.mp4"));
        let c = open(&dir.path().join("data"), &videos).unwrap();
        assert_eq!(c.recordings().len(), 1);
    }

    #[test]
    fn a_pc_whose_processor_records_begins_with_a_lighter_picture() {
        let run = |before: Settings, encoder: &str| {
            let dir = tempfile::tempdir().unwrap();
            before.save(&dir.path().join("data/settings.json")).unwrap();
            let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
            let fake = Fake { encoder: Some(encoder.into()), ..Default::default() };
            let starts = fake.starts.clone();
            c.set_recorder(Box::new(fake));
            c.start().unwrap();
            let used = starts.lock().unwrap().last().unwrap().clone();
            assert_eq!(used.picture(), c.settings().picture());
            // And it stays as the player sets it from then on.
            c.change_settings(changes(r#"{"fps":120}"#)).unwrap();
            c.stop().unwrap();
            c.start().unwrap();
            assert_eq!(c.settings().fps, 120);
            used.picture()
        };
        let usual = Settings::default().picture();
        assert_eq!(run(Settings::default(), PROCESSOR), (Some(720), 30, 10_000));
        let mac = "com.apple.videotoolbox.videoencoder.h264";
        assert_eq!(run(Settings::default(), mac), (Some(720), 30, 10_000));
        for card in [".ave.avc", ".h264.gva"] {
            let card = format!("com.apple.videotoolbox.videoencoder{card}");
            assert_eq!(run(Settings::default(), &card), usual);
        }
        assert_eq!(run(Settings::default(), "h264_texture_amf"), usual);
        let chosen = Settings { output_height: Some(1080), ..Default::default() };
        assert_eq!(run(chosen.clone(), PROCESSOR), chosen.picture());
        assert_eq!(run(Settings { started: true, ..Default::default() }, PROCESSOR), usual);
        assert_eq!(run(Settings { picture_chosen: true, ..Default::default() }, PROCESSOR), usual);
    }

    /// Starting a second time takes seconds on a slow computer, and what happens meanwhile is lost.
    #[test]
    fn a_processor_that_will_record_starts_lighter_at_once() {
        let begin = |likely: &str, encoder: &str| {
            let dir = tempfile::tempdir().unwrap();
            let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
            let fake = Fake {
                likely: Some(likely.into()),
                encoder: Some(encoder.into()),
                ..Default::default()
            };
            let (began, starts) = (fake.began.clone(), fake.starts.clone());
            c.set_recorder(Box::new(fake));
            c.start().unwrap();
            let used = starts.lock().unwrap().last().unwrap().picture();
            assert_eq!(used, c.settings().picture());
            (began.load(SeqCst), used)
        };
        let (card, lighter) = ("h264_texture_amf", (Some(720), 30, 10_000));
        assert_eq!(begin(PROCESSOR_OF_A_MAC, PROCESSOR_OF_A_MAC), (1, lighter));
        assert_eq!(begin(card, card), (1, Settings::default().picture()));
        // The card was there and didn't work.
        assert_eq!(begin(card, PROCESSOR), (2, lighter));
    }

    #[test]
    fn changes_wait_for_the_session_and_then_apply() {
        let (_dir, c, starts) = controller();
        c.toggle_session().unwrap();
        c.update_settings(Settings { fps: 30, ..c.settings() }).unwrap();
        c.toggle_session().unwrap();
        assert_eq!(starts.lock().unwrap().last().unwrap().fps, 30);
        assert!(!c.status().restart_needed && c.status().buffering);
    }

    #[test]
    fn a_new_library_does_not_show_old_thumbnails() {
        let (dir, c, _) = controller();
        drop(c);
        let videos = dir.path().join("videos");
        video(&videos.join("Clip 2026-12-31 19-07-00.mp4"));
        let old = dir.path().join("data/thumbnails/1.jpg");
        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "of something else").unwrap();
        let c = open(&dir.path().join("data"), &videos).unwrap();
        let shown = c.thumbnail(c.recordings()[0].id).unwrap();
        assert_ne!(fs::read(shown).unwrap(), b"of something else");
    }

    fn changes(text: &str) -> serde_json::Map<String, serde_json::Value> {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn a_change_to_one_cs2_rule_leaves_the_others() {
        let (_dir, c, _) = controller();
        c.change_settings(changes(r#"{"cs2":{"kills":3}}"#)).unwrap();
        c.change_settings(changes(r#"{"cs2":{"before":15}}"#)).unwrap();
        let rules = c.settings().cs2;
        assert_eq!((rules.kills, rules.before), (3, 15));
    }

    #[test]
    fn quick_changes_do_not_undo_each_other() {
        let (_dir, c, starts) = controller();
        c.start().unwrap();
        std::thread::scope(|s| {
            s.spawn(|| c.change_settings(changes(r#"{"game_audio":false}"#)).unwrap());
            s.spawn(|| c.change_settings(changes(r#"{"microphone":true}"#)).unwrap());
            s.spawn(|| c.change_settings(changes(r#"{"fps":30}"#)).unwrap());
        });
        let s = c.settings();
        assert_eq!((s.game_audio, s.microphone, s.fps), (false, true, 30));
        assert!(!records_differently(starts.lock().unwrap().last().unwrap(), &s));
        assert!(c.change_settings(changes(r#"{"fps":"many"}"#)).is_err());
        assert_eq!(c.settings(), s);
    }

    #[test]
    fn a_change_that_was_taken_back_needs_no_restart() {
        let (_dir, c, starts) = controller();
        c.toggle_session().unwrap();
        c.change_settings(changes(r#"{"fps":30}"#)).unwrap();
        c.change_settings(changes(r#"{"fps":60}"#)).unwrap();
        assert!(!c.status().restart_needed);
        c.toggle_session().unwrap();
        assert_eq!(starts.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_folder_that_cannot_be_written_to_is_not_taken() {
        let (dir, c, starts) = controller();
        c.start().unwrap();
        let file = dir.path().join("a file");
        fs::write(&file, "").unwrap();
        let before = c.settings();
        let new = Settings { recordings_dir: Some(file), ..before.clone() };
        assert!(c.update_settings(new).is_err());
        assert_eq!(c.settings(), before);
        assert!(c.status().buffering && starts.lock().unwrap().len() == 1);
    }

    #[test]
    fn choosing_a_folder_lists_the_recordings_in_it() {
        let (dir, c, _) = controller();
        let folder = dir.path().join("from before");
        video(&folder.join("Clip 2026-12-31 19-07-00.mp4"));
        c.update_settings(Settings { recordings_dir: Some(folder), ..c.settings() }).unwrap();
        assert_eq!(c.recordings().len(), 1);
    }

    fn breakable() -> (TempDir, Controller, Arc<AtomicBool>) {
        let dir = tempfile::tempdir().unwrap();
        let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        let fake = Fake::default();
        let broken = fake.broken.clone();
        c.set_recorder(Box::new(fake));
        (dir, c, broken)
    }

    #[test]
    fn a_session_that_fails_to_end_is_over() {
        let (_dir, c, broken) = breakable();
        c.toggle_session().unwrap();
        broken.store(true, SeqCst);
        assert!(c.toggle_session().is_err());
        assert!(!c.status().session && c.status().session_since_ms.is_none());
        broken.store(false, SeqCst);
        assert!(c.toggle_session().unwrap().is_none() && c.status().session);
    }

    #[test]
    fn a_recorder_that_wont_start_is_tried_again_later() {
        let dir = tempfile::tempdir().unwrap();
        let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        let fake = Fake::default();
        let (broken, refuses) = (fake.broken.clone(), fake.refuses.clone());
        c.set_recorder(Box::new(fake));
        c.start().unwrap();
        broken.store(true, SeqCst);
        refuses.store(true, SeqCst);
        assert!(!c.check_recorder().unwrap().running);
        assert!(c.status().retrying && c.status().problem.is_some());
        assert!(c.check_recorder().is_none(), "too early");
        let wait = || lock(&c.retry).at = Some(Instant::now());
        wait();
        assert!(c.check_recorder().is_none(), "the driver isn't back yet");
        assert!(c.status().retrying);
        broken.store(false, SeqCst);
        refuses.store(false, SeqCst);
        wait();
        assert!(c.check_recorder().unwrap().running);
        assert!(c.status().buffering && !c.status().retrying && c.status().problem.is_none());

        // It gives up at some point, and whoever turns it off means it.
        for _ in 0..=TRIES {
            c.try_later("no".into());
        }
        assert!(!c.status().retrying);
        c.start().unwrap();
        c.try_later("no".into());
        c.stop().unwrap();
        wait();
        *lock(&c.retry) = Retry::default();
        assert!(c.check_recorder().is_none() && !c.status().retrying);
    }

    #[test]
    fn a_start_by_hand_that_fails_does_not_end_the_tries() {
        let (_dir, c, fake) = switchable();
        c.start().unwrap();
        fake.refuses.store(true, SeqCst);
        fake.broken.store(true, SeqCst);
        assert!(!c.check_recorder().unwrap().running);
        assert!(c.start().is_err() && c.status().retrying);
        fake.refuses.store(false, SeqCst);
        fake.broken.store(false, SeqCst);
        due_now(&c);
        assert!(c.check_recorder().is_some_and(|found| found.running));
    }

    #[test]
    fn a_game_does_not_take_over_a_recorder_that_is_being_tried_again() {
        let (_dir, c, fake) = switchable();
        c.set_highlights(Game::Cs2, true).unwrap();
        c.set_cs2_told().unwrap();
        c.start().unwrap();
        fake.refuses.store(true, SeqCst);
        fake.broken.store(true, SeqCst);
        assert!(!c.check_recorder().unwrap().running);
        fake.refuses.store(false, SeqCst);
        fake.broken.store(false, SeqCst);
        c.follow_game(Some(Game::Cs2), false).unwrap();
        lock(&c.retry).at = Some(Instant::now());
        c.check_recorder();
        c.follow_game(None, false).unwrap();
        assert!(c.status().buffering, "the player turned it on, so it stays on");
    }

    #[test]
    fn new_settings_that_fail_to_start_are_tried_again() {
        let (_dir, c, fake) = switchable();
        c.start().unwrap();
        fake.refuses.store(true, SeqCst);
        assert!(c.update_settings(Settings { fps: 30, ..c.settings() }).is_err());
        assert!(c.status().retrying && c.status().problem.is_some());
        fake.refuses.store(false, SeqCst);
        due_now(&c);
        assert!(c.check_recorder().is_some_and(|found| found.running));
    }

    #[test]
    fn choosing_another_folder_and_back_is_no_lost_library() {
        let (dir, c, _) = controller();
        c.start().unwrap();
        // Without a length, as when ffmpeg is missing.
        let clip = c.save_clip().unwrap();
        assert_eq!(clip.duration_ms, 0);
        c.toggle_session().unwrap();
        let running = c.recordings_dir().join("Session 2026-01-01 00-00-59.mp4");
        fs::write(&running, "so far").unwrap();
        let (before, other) = (c.settings(), Some(dir.path().join("other")));
        c.update_settings(Settings { recordings_dir: other, ..c.settings() }).unwrap();
        c.update_settings(before).unwrap();
        assert!(!c.library_damaged() && !c.settings().limits_lost);
    }

    #[test]
    fn space_is_looked_at_where_the_session_is_written() {
        let (dir, c, _) = controller();
        c.toggle_session().unwrap();
        let (first, other) = (c.recordings_dir(), dir.path().join("other"));
        let new = Settings { recordings_dir: Some(other.clone()), ..c.settings() };
        c.update_settings(new).unwrap();
        assert_eq!(c.recording_dir(), first);
        c.toggle_session().unwrap();
        assert_eq!(c.recording_dir(), other);
    }

    #[test]
    fn rests_while_there_is_no_game() {
        let (_dir, c, fake) = switchable();
        c.start().unwrap();
        fake.blind.store(true, SeqCst);
        c.check_condition();
        assert!(!c.status().waiting, "the last game can still be saved");
        let a_clip_later = || {
            let mut watch = lock(&c.watch);
            watch.blind_since = watch.blind_since.map(|t| t - Duration::from_secs(600));
        };
        a_clip_later();
        assert!(c.check_condition().changed);
        assert!(c.status().waiting && c.status().buffering && fake.rests.load(SeqCst));
        assert!(c.check_recorder().is_none(), "nothing is wrong");
        assert!(matches!(c.save_clip(), Err(Error::NoGame)));
        c.check_condition();
        assert!(c.status().waiting);

        // A game appears.
        fake.blind.store(false, SeqCst);
        assert!(c.check_condition().changed);
        assert!(!c.status().waiting && !fake.rests.load(SeqCst));
        c.save_clip().unwrap();

        // One that openclip hears from, before its first picture.
        fake.blind.store(true, SeqCst);
        c.check_condition();
        a_clip_later();
        c.check_condition();
        assert!(c.status().waiting);
        c.set_highlights(Game::Cs2, true).unwrap();
        c.follow_game(Some(Game::Cs2), false).unwrap();
        c.check_condition();
        assert!(!c.status().waiting);
        a_clip_later();
        c.check_condition();
        assert!(!c.status().waiting, "not during a game");
        c.follow_game(None, false).unwrap();

        // A session is the player's own choice.
        c.check_condition();
        a_clip_later();
        c.check_condition();
        assert!(c.status().waiting);
        c.toggle_session().unwrap();
        assert!(c.status().session && !c.status().waiting && !fake.rests.load(SeqCst));
        c.check_condition();
        a_clip_later();
        c.check_condition();
        assert!(!c.status().waiting);
        c.stop().unwrap();
        assert!(!c.status().waiting);
    }

    #[test]
    fn a_recorder_that_wont_wake_is_tried_again() {
        let (_dir, c, fake) = switchable();
        c.start().unwrap();
        fake.blind.store(true, SeqCst);
        c.check_condition();
        lock(&c.watch).blind_since = Some(Instant::now() - Duration::from_secs(600));
        c.check_condition();
        fake.refuses.store(true, SeqCst);
        fake.blind.store(false, SeqCst);
        c.check_condition();
        assert!(c.status().retrying && !c.status().buffering);
    }

    #[test]
    fn the_whole_screen_never_rests() {
        let (_dir, c, fake) = switchable();
        c.update_settings(Settings { capture: CaptureMode::Screen, ..c.settings() }).unwrap();
        c.start().unwrap();
        fake.blind.store(true, SeqCst);
        c.check_condition();
        lock(&c.watch).blind_since = Some(Instant::now() - Duration::from_secs(600));
        c.check_condition();
        assert!(!c.status().waiting);
    }

    #[test]
    fn starts_over_after_sleep_but_not_during_a_session() {
        let (_dir, c, starts) = controller();
        c.woke_up();
        assert_eq!(starts.lock().unwrap().len(), 0, "it was off");
        c.start().unwrap();
        c.woke_up();
        assert!(c.status().buffering && starts.lock().unwrap().len() == 2);
        c.toggle_session().unwrap();
        c.woke_up();
        assert!(c.status().session && starts.lock().unwrap().len() == 2);
    }

    #[test]
    fn a_clip_that_was_never_named_turns_up() {
        let (dir, c, _) = controller();
        let videos = c.recordings_dir();
        drop(c);
        fs::create_dir_all(&videos).unwrap();
        fs::write(videos.join("Clip 2026-12-31 19-07-00.mp4"), "an older one").unwrap();
        fs::write(videos.join("Clip 2026-12-31 19-07-00 saving.part.mp4"), "cut off").unwrap();
        let _c = open(&dir.path().join("data"), &videos).unwrap();
        let read = |name: &str| fs::read_to_string(videos.join(name)).unwrap();
        assert_eq!(read("Clip 2026-12-31 19-07-00.mp4"), "an older one");
        assert_eq!(read("Clip 2026-12-31 19-07-01.mp4"), "cut off");
    }

    #[test]
    fn notices_what_would_spoil_a_recording() {
        let dir = tempfile::tempdir().unwrap();
        let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        let fake = Fake::default();
        let (blind, late) = (fake.blind.clone(), fake.late.clone());
        c.set_recorder(Box::new(fake));
        let microphone_device = Some(Microphone { id: "yeti".into(), name: "Yeti".into() });
        let settings = Settings { microphone: true, microphone_device, ..c.settings() };
        c.update_settings(settings).unwrap();
        c.set_highlights(Game::Cs2, true).unwrap();
        assert_eq!(c.check_condition(), Checked::default(), "the recorder is off");
        c.start().unwrap();
        let look = || (c.check_condition().alarm, c.status().condition);
        let (alarm, now) = look();
        assert!(alarm && now.no_microphone && !now.blind && !now.slow);
        assert!(!look().0, "once is enough");

        // Without a game, nothing to see is as it should be.
        blind.store(true, SeqCst);
        for _ in 0..8 {
            let (alarm, now) = look();
            assert!(!alarm && now.blind && !now.misses_game);
        }
        c.follow_game(Some(Game::Cs2), false).unwrap();
        let alarms = (0..8).filter(|_| look().0).count();
        assert!(alarms == 1 && c.status().condition.misses_game);
        blind.store(false, SeqCst);
        assert!(!look().1.misses_game);

        // A sleeping screen is no reason for a noise.
        c.follow_game(None, false).unwrap();
        let whole = Settings { capture: CaptureMode::Screen, microphone: false, ..c.settings() };
        c.update_settings(whole).unwrap();
        c.start().unwrap();
        blind.store(true, SeqCst);
        assert_eq!((0..8).filter(|_| look().0).count(), 0);
        assert!(c.status().condition.misses_game);
        blind.store(false, SeqCst);

        late.store(true, SeqCst);
        assert!(!look().1.slow);
        assert!(look().1.slow);
        late.store(false, SeqCst);
        assert!(look().1.slow);
        for _ in 0..12 {
            look();
        }
        assert!(!c.status().condition.slow);
    }

    #[test]
    fn says_so_when_a_clip_wouldnt_fit() {
        let (dir, c, _) = controller();
        c.start().unwrap();
        assert!(c.free_space().is_some_and(|free| free > 0));
        lock(&c.recording_with).bitrate_kbps = u32::MAX; // a clip of 16 TB
        lock(&c.recording_with).buffer_seconds = 600_000;
        assert!(matches!(c.save_clip(), Err(Error::Full { .. })));
        assert!(!dir.path().join("videos").join("Clip 2026-01-01 00-00-01.mp4").exists());
        let checked = c.check_condition();
        assert!(checked.alarm && c.status().condition.little_space.is_some());
    }

    #[test]
    fn a_recorder_that_ends_by_itself_starts_again_once() {
        let (_dir, c, broken) = breakable();
        assert!(c.check_recorder().is_none());
        c.toggle_session().unwrap();
        assert!(c.check_recorder().is_none());
        broken.store(true, SeqCst);
        let found = c.check_recorder().unwrap();
        assert!(found.running && found.session.is_some());
        assert!(c.status().buffering && !c.status().session);
        // It's still broken, so there's no point in going on.
        assert!(!c.check_recorder().unwrap().running);
        assert!(!c.status().buffering && c.status().problem.is_some());
        assert!(c.check_recorder().is_none());
        broken.store(false, SeqCst);
        c.start().unwrap();
        assert!(c.status().buffering && c.status().problem.is_none());
    }

    #[test]
    fn an_empty_file_is_no_recording() {
        let (dir, c, _) = controller();
        let path = dir.path().join("Session 2026-01-01 00-00-00.mp4");
        fs::write(&path, "").unwrap();
        assert!(matches!(c.keep(&path, Kind::Session), Err(Error::Empty)));
        assert!(!path.exists() && c.recordings().is_empty());
    }

    /// A recorder whose clips are 30 seconds long, with a keyframe every second.
    fn filming() -> (TempDir, Controller, Arc<AtomicBool>) {
        let dir = tempfile::tempdir().unwrap();
        let film = dir.path().join("film.mp4");
        let ok = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=30:s=64x64:r=10"])
            .args(["-c:v", "mpeg4", "-g", "10"])
            .arg(&film)
            .status()
            .unwrap();
        assert!(ok.success());
        let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        let fake = Fake { video: Some(film), ..Default::default() };
        let broken = fake.broken.clone();
        c.set_recorder(Box::new(fake));
        (dir, c, broken)
    }

    /// As if everything had been recorded for a while.
    fn add(c: &Controller, kills: Vec<Moment>) {
        if let Some(since) = &mut *lock(&c.recording_since) {
            *since = Instant::now().checked_sub(Duration::from_secs(60)).unwrap();
        }
        c.add_moments(kills);
    }

    #[test]
    fn a_kill_from_before_the_recording_is_ignored() {
        let (_dir, c, _) = filming();
        c.start().unwrap();
        c.add_moments(vec![kill(1, "competitive")]);
        assert!(lock(&c.plays).is_empty());
        c.add_moments(vec![kill(0, "competitive")]);
        assert!(!lock(&c.plays).is_empty());
    }

    /// A kill that happened this many seconds ago.
    fn kill(ago: u64, mode: &str) -> Moment {
        let at = Instant::now().checked_sub(Duration::from_secs(ago)).unwrap();
        let ask = mode == "deathmatch";
        let around = Around { before: Duration::from_secs(5), after: Duration::from_secs(4) };
        let place = "Mirage".into();
        Moment { at, game: Game::Cs2, what: What::Kill, place, ask, around, at_least: 1 }
    }

    fn files(dir: &TempDir) -> Vec<String> {
        let files = fs::read_dir(dir.path().join("videos")).into_iter().flatten();
        let mut names: Vec<_> =
            files.map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn kills_become_highlights() {
        let (dir, c, _) = filming();
        c.start().unwrap();
        add(&c, vec![kill(10, "competitive")]);
        assert!(c.save_highlights().is_empty()); // there is time for more to happen
        add(&c, vec![kill(9, "competitive")]);
        assert!(files(&dir).is_empty());
        lock(&c.plays).clear();

        add(&c, vec![kill(22, "competitive"), kill(20, "competitive"), kill(10, "competitive")]);
        let made = c.save_highlights();
        let titles: Vec<_> = made.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["2 kills on Mirage", "1 kill on Mirage"]);
        // 5 seconds before to 4 after, and up to one more for the keyframe.
        assert!((10_900..=12_200).contains(&made[0].duration_ms), "{}", made[0].duration_ms);
        assert!((8_900..=10_200).contains(&made[1].duration_ms), "{}", made[1].duration_ms);
        assert!(made.iter().all(|r| r.is_highlight() && !r.undecided && r.kind == Kind::Clip));
        assert_eq!(
            files(&dir),
            [
                "Clip 2026-01-01 00-00-01 highlight 1.mp4",
                "Clip 2026-01-01 00-00-01 highlight 2.mp4"
            ]
        );
        assert!(c.save_highlights().is_empty() && c.recordings().len() == 2);
    }

    /// Which takes a clock that was set back, or a copy that someone put there.
    #[test]
    fn a_highlight_never_replaces_a_file() {
        let (dir, c, _) = filming();
        c.start().unwrap();
        let taken = dir.path().join("videos/Clip 2026-01-01 00-00-01 highlight 1.mp4");
        fs::create_dir_all(taken.parent().unwrap()).unwrap();
        fs::write(&taken, "another").unwrap();
        add(&c, vec![kill(22, "competitive")]);
        let made = c.save_highlights();
        assert_eq!(made.len(), 1, "{:?}", c.highlight_problem());
        assert!(made[0].is_highlight() && made[0].path != taken, "{:?}", made[0].path);
        assert_eq!(fs::read_to_string(&taken).unwrap(), "another");
    }

    #[test]
    fn kills_are_ignored_while_nothing_is_recorded() {
        let (dir, c, _) = filming();
        add(&c, vec![kill(22, "competitive")]);
        c.start().unwrap();
        assert!(c.save_highlights().is_empty() && c.highlight_problem().is_none());
        assert!(files(&dir).is_empty());
    }

    #[test]
    fn stopping_and_restarting_save_what_there_is() {
        let (_dir, c, _) = filming();
        c.toggle_session().unwrap();
        add(&c, vec![kill(2, "competitive")]);
        assert_eq!(c.stop().unwrap().unwrap().kind, Kind::Session);
        let highlight = c.recordings().into_iter().find(Recording::is_highlight).unwrap();
        assert!((6_900..=8_200).contains(&highlight.duration_ms), "{}", highlight.duration_ms);

        c.start().unwrap();
        add(&c, vec![kill(2, "competitive")]);
        c.update_settings(Settings { fps: 30, ..c.settings() }).unwrap();
        assert!(c.status().buffering);
        assert_eq!(c.recordings().iter().filter(|r| r.is_highlight()).count(), 2);
    }

    #[test]
    fn a_recorder_that_broke_takes_its_kills_along() {
        let (dir, c, broken) = filming();
        c.start().unwrap();
        add(&c, vec![kill(22, "competitive")]);
        broken.store(true, SeqCst);
        assert!(c.check_recorder().unwrap().running);
        broken.store(false, SeqCst);
        assert!(c.save_highlights().is_empty() && files(&dir).is_empty());
        add(&c, vec![kill(22, "competitive")]);
        assert_eq!(c.save_highlights().len(), 1);
    }

    #[test]
    fn a_failed_highlight_leaves_nothing_behind() {
        let (dir, c, _) = filming();
        let film = dir.path().join("film.mp4");
        let good = fs::read(&film).unwrap();
        c.start().unwrap();
        for bad in ["", "not a video"] {
            fs::write(&film, bad).unwrap();
            add(&c, vec![kill(22, "competitive")]);
            assert!(c.save_highlights().is_empty());
            assert!(c.highlight_problem().is_some());
            assert!(files(&dir).is_empty());
        }
        fs::write(&film, good).unwrap();
        add(&c, vec![kill(22, "competitive")]);
        assert_eq!(c.save_highlights().len(), 1);
        assert!(c.highlight_problem().is_none());
    }

    #[test]
    fn saving_a_clip_does_not_wait_for_a_cut() {
        let (_dir, c, _) = filming();
        c.start().unwrap();
        let cutting = lock(&c.cutting);
        c.save_clip().unwrap();
        c.toggle_session().unwrap();
        drop(cutting);
        add(&c, vec![kill(22, "competitive")]);
        assert_eq!(c.save_highlights().len(), 1);
        assert!(c.status().session);
    }

    #[test]
    fn stopping_and_moving_wait_for_a_cut() {
        let (dir, c, _) = filming();
        c.start().unwrap();
        let (c, folder) = (Arc::new(c), dir.path().join("new"));
        let waits = |f: Box<dyn FnOnce(&Controller) + Send>| {
            let cutting = lock(&c.cutting);
            let other = c.clone();
            let thread = std::thread::spawn(move || f(&other));
            std::thread::sleep(Duration::from_millis(300));
            assert!(!thread.is_finished());
            drop(cutting);
            thread.join().unwrap();
        };
        waits(Box::new(move |c| {
            c.move_recordings(&folder, &Cancel::default(), |_| ()).unwrap();
        }));
        waits(Box::new(|c| {
            c.stop().unwrap(); // the app closes right after this
        }));
    }

    #[test]
    fn a_kill_from_before_the_start_is_forgotten() {
        let (dir, c, _) = filming();
        c.start().unwrap();
        c.stop().unwrap();
        // It came in while the recorder was stopping.
        lock(&c.plays).add([kill(22, "competitive")]);
        c.start().unwrap();
        assert!(c.save_highlights().is_empty() && files(&dir).is_empty());
    }

    #[test]
    fn a_new_clip_length_counts_only_once_it_is_used() {
        let (_dir, c, _) = filming();
        c.toggle_session().unwrap();
        c.update_settings(Settings { buffer_seconds: 300, ..c.settings() }).unwrap();
        add(&c, vec![kill(22, "competitive")]);
        assert_eq!(c.save_highlights().len(), 1);
        c.toggle_session().unwrap();
        add(&c, vec![kill(22, "competitive")]);
        assert!(c.save_highlights().is_empty());
    }

    #[test]
    fn only_one_thing_is_written_or_moved_at_a_time() {
        let (dir, c, _) = filming();
        c.start().unwrap();
        let clip = c.save_clip().unwrap();
        let part = || c.trim(clip.id, (0, 2_000), Levels::default());
        let alone = c.export().unwrap();
        assert!(c.is_exporting() && matches!(part(), Err(Error::Busy)));
        assert!(matches!(c.copy_file(clip.id, (0, 2_000), Levels::default()), Err(Error::Busy)));
        // Nothing has to be written for this one.
        c.copy_file(clip.id, (0, clip.duration_ms), Levels::default()).unwrap();
        let to = dir.path().join("new");
        assert!(matches!(c.move_recordings(&to, &Cancel::default(), |_| ()), Err(Error::Busy)));
        drop(alone);
        part().unwrap();
        assert!(!c.is_exporting());
    }

    #[test]
    fn deathmatch_waits_for_an_answer() {
        let (dir, c, _) = filming();
        c.start().unwrap();
        assert!(!c.has_something_to_show());
        add(&c, vec![kill(22, "competitive"), kill(21, "deathmatch")]);
        c.save_highlights();
        assert_eq!((c.recordings().len(), c.undecided().len()), (2, 1));
        c.set_cs2_shown().unwrap();
        assert!(c.has_something_to_show());
        // They go along to another folder, and still wait there.
        let new = dir.path().join("new");
        assert_eq!(c.move_recordings(&new, &Cancel::default(), |_| ()).unwrap().moved, 2);
        assert_eq!(c.undecided().len(), 1);
        c.delete_undecided().unwrap();
        assert_eq!(c.recordings().len(), 1);
        assert_eq!(fs::read_dir(&new).unwrap().count(), 1);

        add(&c, vec![kill(22, "deathmatch")]);
        c.save_highlights();
        c.keep_undecided().unwrap();
        assert!(c.undecided().is_empty() && c.recordings().len() == 2);
        // The very first ones are shown, and after that only undecided ones.
        assert!(!c.has_something_to_show());
        c.note(|s| s.cs2_shown = false).unwrap();
        assert!(c.has_something_to_show());
    }

    #[test]
    fn highlights_do_not_make_the_recorder_start_by_itself() {
        let (dir, c, _) = filming();
        c.with_recorder(|r| c.launch(r)).unwrap(); // not by the player
        add(&c, vec![kill(22, "competitive")]);
        let highlight = c.save_highlights().remove(0);
        c.trim(highlight.id, (0, 2_000), Levels::default()).unwrap();
        c.save_clip().unwrap();
        drop(c);
        let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        assert_eq!(c.recordings().len(), 3);
        assert_eq!(c.recordings().iter().filter(|r| r.is_highlight()).count(), 1);
        assert!(!c.settings().starts_by_itself());
    }

    #[test]
    fn a_smaller_highlight_limit_applies_at_once() {
        let (dir, c, _) = controller();
        let videos = dir.path().join("videos");
        fs::create_dir_all(&videos).unwrap();
        for n in 1..=3 {
            let path = videos.join(format!("Clip 2026-01-01 00-00-00 highlight {n}.mp4"));
            fs::write(&path, "x").unwrap();
            let mut library = lock(&c.library);
            library.add_highlight(&path, "1 kill", 1_000, false).unwrap();
        }
        c.start().unwrap();
        c.save_clip().unwrap();
        lock(&c.library).pretend_size(600_000_000);
        assert_eq!(c.would_delete(1, true), (2, 1_200_000_000));
        assert_eq!((c.would_delete(1, false), c.would_delete(0, true)), ((0, 0), (0, 0)));
        c.agree_to_limit(1, true).unwrap();
        assert_eq!(c.recordings().iter().filter(|r| r.is_highlight()).count(), 1);
        assert_eq!(c.recordings().len(), 2);
    }

    /// Three real clips, the oldest of them a favorite called "Ace", and a library that `damage`
    /// has been at.
    fn damaged(damage: impl Fn(&str) -> String) -> (TempDir, PathBuf) {
        let (dir, c, _) = filming();
        c.start().unwrap();
        let first = c.save_clip().unwrap();
        c.save_clip().unwrap();
        c.save_clip().unwrap();
        c.rename(first.id, "Ace").unwrap();
        c.set_favorite(first.id, true).unwrap();
        drop(c);
        let file = dir.path().join("data/library.json");
        fs::write(&file, damage(&fs::read_to_string(&file).unwrap())).unwrap();
        (dir, first.path)
    }

    fn reopen(dir: &TempDir) -> Controller {
        let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        c.set_recorder(Box::new(Fake::default()));
        c
    }

    /// As if the player had said that both limits may delete.
    fn say_yes(c: &Controller) {
        c.note(|s| (s.storage_limit_deletes, s.highlight_limit_deletes) = (true, true)).unwrap();
    }

    /// Far over both limits, which may delete.
    fn overflow(c: &Controller) {
        say_yes(c);
        lock(&c.library).pretend_size(60_000_000_000);
        c.enforce_limit();
    }

    /// Three clips and three highlights, each 60 GB, and nobody has said yet that a limit may delete.
    fn crowded() -> (TempDir, Controller) {
        let (dir, c, _) = controller();
        c.start().unwrap();
        for n in 1..=3 {
            c.save_clip().unwrap();
            let name = format!("Clip 2026-01-01 00-00-00 highlight {n}.mp4");
            let path = dir.path().join("videos").join(name);
            fs::write(&path, "x").unwrap();
            lock(&c.library).add_highlight(&path, "1 kill", 1_000, false).unwrap();
        }
        lock(&c.library).pretend_size(60_000_000_000);
        (dir, c)
    }

    /// How many clips and how many highlights there are.
    fn kinds(c: &Controller) -> (usize, usize) {
        let all = c.recordings();
        let highlights = all.iter().filter(|r| r.is_highlight()).count();
        (all.len() - highlights, highlights)
    }

    #[test]
    fn a_limit_deletes_nothing_before_a_yes() {
        let (dir, c) = crowded();
        c.enforce_limit();
        assert_eq!(kinds(&c), (3, 3));
        let asked = c.asks_for_room();
        assert_eq!((asked.storage.count, asked.highlights.count), (2, 2));
        assert_eq!(asked.storage.bytes, 120_000_000_000);
        // Still to be asked, but not by itself.
        assert!(c.asks_by_itself());
        c.put_off_room(true, true).unwrap();
        c.enforce_limit();
        assert!(!c.asks_by_itself() && c.asks_for_room() == asked);
        assert_eq!(kinds(&c), (3, 3));
        c.make_room(true, true).unwrap();
        assert_eq!(kinds(&c), (1, 1));
        assert_eq!(c.asks_for_room(), RoomAsked::default());
        drop(c);
        let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        let s = c.settings();
        assert!(s.storage_limit_deletes && s.highlight_limit_deletes, "asked only once");
    }

    #[test]
    fn a_yes_counts_for_one_limit_only() {
        let (_dir, c) = crowded();
        c.make_room(false, true).unwrap();
        assert_eq!(kinds(&c), (3, 1));
        assert_eq!((c.asks_for_room().storage.count, c.asks_for_room().highlights.count), (2, 0));
        c.make_room(true, false).unwrap();
        assert_eq!(kinds(&c), (1, 1));
    }

    #[test]
    fn a_lower_limit_that_was_confirmed_deletes() {
        let (_dir, c) = crowded();
        c.agree_to_limit(100, false).unwrap();
        assert_eq!((c.settings().storage_limit_gb, kinds(&c)), (100, (1, 3)));
        c.agree_to_limit(130, true).unwrap();
        assert_eq!((c.settings().highlight_limit_gb, kinds(&c)), (130, (1, 2)));
    }

    #[test]
    fn a_limit_that_cannot_be_saved_deletes_nothing() {
        let (dir, c) = crowded();
        let before = c.settings();
        // Something in the way of the new file, as a full drive would be.
        fs::create_dir(dir.path().join("data/settings.json.tmp")).unwrap();
        assert!(c.agree_to_limit(10, false).is_err() && c.make_room(true, true).is_err());
        assert_eq!(c.settings(), before);
        assert_eq!(kinds(&c), (3, 3));
    }

    #[test]
    fn the_window_cannot_give_the_yes() {
        let (_dir, c) = crowded();
        let change = r#"{"storage_limit_deletes":true,"highlight_limit_deletes":true,"storage_room_asked":true,"highlight_room_asked":true,"storage_limit_gb":10}"#;
        c.change_settings(changes(change)).unwrap();
        let s = c.settings();
        assert!(!s.storage_limit_deletes && !s.highlight_limit_deletes);
        assert!(!s.storage_room_asked && !s.highlight_room_asked);
        assert_eq!((s.storage_limit_gb, kinds(&c)), (10, (3, 3)));
    }

    #[test]
    fn another_limit_is_asked_about_again() {
        let (_dir, c) = crowded();
        c.put_off_room(true, true).unwrap();
        c.change_settings(changes(r#"{"fps":30}"#)).unwrap();
        assert!(!c.asks_by_itself());
        c.change_settings(changes(r#"{"storage_limit_gb":100}"#)).unwrap();
        assert!(c.asks_by_itself());
        let s = c.settings();
        assert!(!s.storage_room_asked && s.highlight_room_asked, "the other one is as it was");
    }

    #[test]
    fn putting_off_one_limit_does_not_silence_the_other() {
        let (_dir, c) = crowded();
        c.put_off_room(true, false).unwrap();
        assert!(c.asks_by_itself());
        c.make_room(false, true).unwrap();
        assert!(!c.asks_by_itself() && c.asks_for_room().storage.count == 2);
    }

    #[test]
    fn nobody_is_asked_about_room_while_stars_may_be_missing() {
        let (dir, _) = damaged(|_| "{not json".into());
        let c = reopen(&dir);
        lock(&c.library).pretend_size(60_000_000_000);
        assert_eq!(c.asks_for_room(), RoomAsked::default());
        c.accept_library().unwrap();
        c.enforce_limit();
        assert_eq!((c.recordings().len(), c.asks_for_room().storage.count), (3, 2));
        c.note(|s| s.limits_lost = true).unwrap();
        assert_eq!(c.asks_for_room(), RoomAsked::default());
    }

    #[test]
    fn a_yes_goes_with_the_limit_it_was_for() {
        let (dir, c) = crowded();
        say_yes(&c);
        drop(c);
        let file = dir.path().join("data/settings.json");
        rewrite(file, |t| t.replace("\"storage_limit_gb\": 50", "\"storage_limit_gb\": \"x\""));
        let c = reopen(&dir);
        assert!(c.settings().limits_lost);
        lock(&c.library).pretend_size(60_000_000_000);
        c.accept_library().unwrap();
        c.enforce_limit();
        assert_eq!((kinds(&c), c.asks_for_room().storage.count), ((3, 3), 2));
    }

    #[test]
    fn a_yes_does_not_count_for_recordings_from_before() {
        let (dir, _) = damaged(|text| text.into());
        let c = open(&dir.path().join("new data"), &dir.path().join("usual")).unwrap();
        say_yes(&c);
        let videos = Some(dir.path().join("videos"));
        let _ = c.update_settings(Settings { recordings_dir: videos, ..c.settings() });
        c.accept_library().unwrap();
        lock(&c.library).pretend_size(60_000_000_000);
        c.enforce_limit();
        assert_eq!((c.recordings().len(), c.asks_for_room().storage.count), (3, 2));
    }

    #[test]
    fn a_yes_from_an_older_settings_file_does_not_count() {
        let (dir, c) = crowded();
        say_yes(&c);
        drop(c);
        let file = dir.path().join("data/settings.json");
        fs::rename(&file, file.with_extension("json.corrupt")).unwrap();
        let c = reopen(&dir);
        c.accept_library().unwrap();
        lock(&c.library).pretend_size(60_000_000_000);
        c.enforce_limit();
        assert_eq!((kinds(&c), c.asks_for_room().storage.count), ((3, 3), 2));
    }

    #[test]
    fn a_yes_counts_only_once_everything_is_listed_and_confirmed() {
        let (_dir, c) = crowded();
        for what in ["limits", "stars"] {
            if what == "limits" {
                c.note(Settings::lose_limits).unwrap();
            } else {
                lock(&c.library).set_damaged().unwrap();
            }
            assert_eq!(c.would_delete(10, false), (0, 0), "{what}: nothing would go now");
            let _ = c.make_room(true, true);
            c.agree_to_limit(40, false).unwrap();
            c.accept_library().unwrap();
            c.enforce_limit();
            assert_eq!((c.settings().storage_limit_gb, kinds(&c)), (40, (3, 3)), "{what}");
        }
        let search = c.search();
        assert_eq!(c.would_delete(10, false), (0, 0));
        let _ = c.make_room(true, true);
        c.agree_to_limit(30, false).unwrap();
        drop(search);
        c.enforce_limit();
        assert_eq!((c.settings().storage_limit_gb, kinds(&c)), (30, (3, 3)));
        assert_eq!(c.asks_for_room().storage.count, 2);
    }

    #[test]
    fn a_lower_limit_that_nobody_confirmed_ends_the_yes() {
        let (dir, c) = crowded();
        c.note(|s| (s.storage_limit_gb, s.highlight_limit_gb) = (500, 500)).unwrap();
        say_yes(&c);
        let (videos, away) = (dir.path().join("videos"), dir.path().join("away"));
        fs::rename(&videos, &away).unwrap();
        assert_eq!(c.would_delete(100, false), (0, 0), "their drive isn't plugged in");
        c.change_settings(changes(r#"{"storage_limit_gb":100}"#)).unwrap();
        let _ = fs::remove_dir_all(&videos);
        fs::rename(&away, &videos).unwrap();
        c.enforce_limit();
        assert_eq!((kinds(&c), c.asks_for_room().storage.count), ((3, 3), 2));
        assert!(c.settings().highlight_limit_deletes, "the other limit is as it was");

        // No limit at all is the highest there is.
        for (limit, may) in [(200, true), (0, true), (200, false)] {
            if limit == 200 && may {
                c.note(|s| s.storage_limit_deletes = true).unwrap();
            }
            let change = format!("{{\"storage_limit_gb\":{limit}}}");
            c.change_settings(changes(&change)).unwrap();
            assert_eq!(c.settings().storage_limit_deletes, may, "{limit}");
        }
    }

    #[test]
    fn a_question_comes_by_itself_again_after_the_yes_was_lost() {
        let (_dir, c) = crowded();
        c.put_off_room(true, true).unwrap();
        say_yes(&c);
        c.note(Settings::lose_limits).unwrap();
        c.accept_library().unwrap();
        assert!(c.asks_by_itself());
    }

    #[test]
    fn highlights_that_wait_for_an_answer_are_asked_about_first() {
        let (dir, c) = crowded();
        let path = dir.path().join("videos/Clip 2026-01-01 00-00-00 highlight 4.mp4");
        fs::write(&path, "x").unwrap();
        lock(&c.library).add_highlight(&path, "1 kill", 1_000, true).unwrap();
        assert_eq!((c.asks_for_room().storage.count, c.asks_for_room().highlights.count), (2, 0));
        c.keep_undecided().unwrap();
        assert_eq!(c.asks_for_room().highlights.count, 3);
    }

    #[test]
    fn another_folder_gets_a_drive_warning_of_its_own() {
        let (dir, c, _) = controller();
        c.look_at_drive(Some(9_000_000_000));
        c.close_drive_warning().unwrap();
        let other = dir.path().join("other");
        fs::create_dir(&other).unwrap();
        c.update_settings(Settings { recordings_dir: Some(other), ..c.settings() }).unwrap();
        c.look_at_drive(Some(8_000_000_000));
        assert!(c.warns_of_drive());
    }

    #[test]
    fn a_yes_that_cannot_be_read_is_none() {
        let (dir, c) = crowded();
        say_yes(&c);
        drop(c);
        let file = dir.path().join("data/settings.json");
        rewrite(file, |t| {
            t.replace("\"storage_limit_deletes\": true", "\"storage_limit_deletes\": 7")
        });
        let s = reopen(&dir).settings();
        assert!(!s.storage_limit_deletes && s.highlight_limit_deletes);
    }

    #[test]
    fn warns_once_when_the_drive_gets_full() {
        let (_dir, c, _) = controller();
        let look = |gb: f64| {
            c.look_at_drive(Some((gb * 1e9) as u64));
            (c.drive_low().is_some(), c.warns_of_drive())
        };
        assert_eq!(look(10.1), (false, false));
        assert_eq!(look(9.9), (true, true));
        assert_eq!(c.drive_low(), Some(9_900_000_000));
        assert_eq!(look(10.1), (true, true), "until someone has read it");
        c.close_drive_warning().unwrap();
        // Around the line, and up to just below where it is armed again.
        for gb in [9.9, 10.1, 3.0, 11.9, 9.0] {
            assert_eq!(look(gb), (true, false), "{gb}");
        }
        assert_eq!(look(12.0), (false, false));
        assert_eq!(look(11.0), (false, false));
        assert_eq!(look(9.9), (true, true));
    }

    #[test]
    fn only_a_visible_change_of_the_drive_counts() {
        let (_dir, c, _) = controller();
        assert!(!c.look_at_drive(Some(50_000_000_000)));
        assert!(c.look_at_drive(Some(9_910_000_000)));
        assert!(!c.look_at_drive(Some(9_950_000_000)));
        assert!(c.look_at_drive(Some(9_890_000_000)));
        assert!(c.look_at_drive(Some(50_000_000_000)));
    }

    #[test]
    fn a_restart_does_not_warn_again() {
        let (dir, c, _) = controller();
        c.look_at_drive(Some(9_000_000_000));
        c.close_drive_warning().unwrap();
        // The window can't change that either.
        c.update_settings(Settings::default()).unwrap();
        drop(c);
        let c = reopen(&dir);
        c.look_at_drive(Some(11_000_000_000));
        assert!(c.drive_low().is_some() && !c.warns_of_drive());
        // Space that came back while openclip was closed counts too.
        drop(c);
        let c = reopen(&dir);
        c.look_at_drive(Some(50_000_000_000));
        c.look_at_drive(Some(9_000_000_000));
        assert!(c.warns_of_drive());
    }

    #[test]
    fn the_drive_warning_can_be_turned_off() {
        let (_dir, c, _) = controller();
        c.look_at_drive(Some(1_000_000));
        c.change_settings(changes(r#"{"space_warning":false}"#)).unwrap();
        assert!(!c.warns_of_drive() && c.drive_low().is_none(), "right away");
        c.change_settings(changes(r#"{"space_warning":true,"space_warning_gb":25}"#)).unwrap();
        c.look_at_drive(Some(24_000_000_000));
        assert!(c.warns_of_drive());
        c.change_settings(changes(r#"{"space_warning_gb":0}"#)).unwrap();
        assert_eq!(c.settings().space_warning_gb, 1);
    }

    #[test]
    fn an_unknown_drive_changes_nothing() {
        let (_dir, c, _) = controller();
        assert!(!c.look_at_drive(None) && c.drive_low().is_none());
        c.look_at_drive(Some(9_000_000_000));
        assert!(!c.look_at_drive(None) && c.warns_of_drive());
    }

    #[test]
    fn says_how_long_a_session_can_run() {
        let (_dir, c, _) = controller();
        lock(&c.recording_with).bitrate_kbps = 19_400; // 2.5 MB each second
        let room = |bytes| c.session_room_in(bytes).as_secs();
        assert_eq!(room(1_000_000_000), 0); // where the last alarm is
        assert_eq!(room(500_000_000), 0);
        assert_eq!(room(10_000_000_000), 3_600);
        assert!(c.session_room().is_some());
    }

    #[test]
    fn a_damaged_library_deletes_no_favorites() {
        let (dir, favorite) = damaged(|_| "{not json".into());
        let c = reopen(&dir);
        assert_eq!(c.recordings().len(), 3);
        overflow(&c);
        assert!(favorite.is_file(), "the favorite was deleted");
    }

    #[test]
    fn a_damaged_library_waits_for_the_player_also_after_a_restart() {
        let (dir, _) = damaged(|_| "{not json".into());
        for _ in 0..2 {
            let c = reopen(&dir);
            assert!(c.library_damaged());
            overflow(&c);
            assert_eq!(c.recordings().len(), 3);
        }
        let c = reopen(&dir);
        c.accept_library().unwrap();
        assert!(!c.library_damaged());
        overflow(&c);
        assert_eq!(c.recordings().len(), 1, "the limit works again");
        assert!(!reopen(&dir).library_damaged(), "asked only once");
    }

    #[test]
    fn a_favorite_stays_one_when_the_library_is_damaged() {
        let (dir, favorite) = damaged(|text| text[..text.len() - 5].into());
        let c = reopen(&dir);
        c.accept_library().unwrap();
        overflow(&c);
        let mut kept = c.recordings();
        kept.retain(|r| r.favorite);
        assert_eq!((kept.len(), kept[0].title.as_str()), (1, "Ace"));
        assert_eq!(kept[0].path, favorite);
        assert!(favorite.is_file());
        assert_eq!(c.recordings().len(), 2, "the newest and the favorite");
    }

    #[test]
    fn a_length_that_was_lost_is_measured_again() {
        let (dir, _) = damaged(|text| text.replace("duration_ms", "duration?ms"));
        let c = reopen(&dir);
        assert!(c.recordings().iter().all(|r| r.duration_ms > 29_000));
        assert_eq!(c.recordings().iter().filter(|r| r.favorite).count(), 1);
    }

    #[test]
    fn nobody_can_go_on_before_every_video_is_listed_again() {
        let (dir, _) = damaged(|_| "{not json".into());
        let (data, videos) = (dir.path().join("data"), dir.path().join("videos"));
        let c = Controller::open(&data, &videos).unwrap();
        assert!(c.recordings().is_empty(), "the search is still to come");
        let found = c.unlisted();
        // Looking through the folder for another reason doesn't count.
        c.find_recordings();
        assert!(c.is_searching() && c.accept_library().is_err());
        assert!(c.library_damaged());
        c.search_first(found);
        assert_eq!(c.recordings().len(), 3);
        c.accept_library().unwrap();
        assert!(!c.library_damaged());
    }

    /// Three clips and no limits, and then `harm` has been at openclip's own folder.
    fn without_limits(harm: impl Fn(&Path)) -> TempDir {
        let (dir, c, _) = filming();
        let none = Settings { storage_limit_gb: 0, highlight_limit_gb: 0, ..c.settings() };
        c.update_settings(none).unwrap();
        c.start().unwrap();
        for _ in 0..3 {
            c.save_clip().unwrap();
        }
        drop(c);
        harm(&dir.path().join("data"));
        dir
    }

    fn rewrite(file: PathBuf, change: impl Fn(&str) -> String) {
        fs::write(&file, change(&fs::read_to_string(&file).unwrap())).unwrap();
    }

    type Harm = (&'static str, fn(&Path));

    #[test]
    fn lost_settings_delete_nothing() {
        let harms: [Harm; 5] = [
            ("cut off", |d| rewrite(d.join("settings.json"), |t| t[..40].into())),
            ("cut off in a limit", |d| {
                rewrite(d.join("settings.json"), |t| {
                    t[..t.find("\"highlight_limit_gb\"").unwrap() + 23].into()
                })
            }),
            ("not text", |d| fs::write(d.join("settings.json"), [0xff; 900]).unwrap()),
            ("odd limit", |d| {
                rewrite(d.join("settings.json"), |t| {
                    t.replace("\"storage_limit_gb\": 0", "\"storage_limit_gb\": \"none\"")
                })
            }),
            ("missing", |d| fs::remove_file(d.join("settings.json")).unwrap()),
        ];
        for (what, harm) in harms {
            let dir = without_limits(harm);
            for start in ["first", "second"] {
                let c = reopen(&dir);
                // The window sends all settings along with a change.
                c.update_settings(Settings { toured: true, ..Settings::default() }).unwrap();
                overflow(&c);
                assert_eq!(c.recordings().len(), 3, "{what}, {start} start");
            }
            let c = reopen(&dir);
            c.accept_library().unwrap();
            overflow(&c);
            assert_eq!(c.recordings().len(), 1, "{what}: the limit works again");
        }
    }

    #[test]
    fn settings_that_were_cut_off_keep_what_can_be_read() {
        let dir = without_limits(|d| {
            rewrite(d.join("settings.json"), |t| {
                let t = t.replace("\"F8\"", "\"F6\"");
                t[..t.find("\"saved_popup\"").unwrap()].into()
            });
        });
        let c = reopen(&dir);
        let s = c.settings();
        assert_eq!((s.storage_limit_gb, s.highlight_limit_gb), (0, 0));
        assert_eq!(s.clip_hotkey, "F6");
        assert!(!s.limits_lost, "both limits could be read");
        drop(c);
        assert!(!reopen(&dir).settings().limits_lost);
    }

    #[test]
    fn a_missing_library_waits_for_the_player() {
        let (dir, _) = damaged(|text| text.into());
        fs::remove_file(dir.path().join("data/library.json")).unwrap();
        for _ in 0..2 {
            let c = reopen(&dir);
            overflow(&c);
            assert_eq!(c.recordings().len(), 3);
            assert!(c.library_damaged());
        }
    }

    #[test]
    fn a_reinstall_in_the_same_folder_deletes_nothing() {
        let (dir, favorite) = damaged(|text| text.into());
        fs::remove_dir_all(dir.path().join("data")).unwrap();
        let c = reopen(&dir);
        assert!(c.library_damaged() && c.settings().limits_lost);
        overflow(&c);
        assert!(favorite.is_file());
    }

    #[test]
    fn choosing_the_old_folder_after_a_reinstall_deletes_nothing() {
        let (dir, favorite) = damaged(|text| text.into());
        let (data, videos) = (dir.path().join("data"), dir.path().join("videos"));
        fs::remove_dir_all(&data).unwrap();
        let c = open(&data, &dir.path().join("usual")).unwrap();
        assert!(!c.library_damaged() && !c.settings().limits_lost, "looks new");
        say_yes(&c);
        // A new limit in the same change would delete right away.
        let old = Settings { recordings_dir: Some(videos), storage_limit_gb: 20, ..c.settings() };
        let _ = c.update_settings(old);
        assert_eq!(c.recordings().len(), 3);
        overflow(&c);
        assert!(favorite.is_file(), "the favorite was deleted");
        assert!(c.library_damaged() && c.settings().limits_lost);
        c.accept_library().unwrap();
        overflow(&c);
        assert_eq!(c.recordings().len(), 1, "the limit works again");
    }

    #[test]
    fn a_folder_without_clips_is_no_sign_of_a_lost_library() {
        let (dir, _) = damaged(|text| text.into());
        let videos = dir.path().join("videos");
        fs::remove_file(dir.path().join("data/library.json")).unwrap();
        fs::remove_dir_all(&videos).unwrap();
        fs::create_dir(&videos).unwrap();
        let c = reopen(&dir);
        // The first clip, which writes the library.
        lock(&c.library).keep_undecided().unwrap();
        drop(c);
        video(&videos.join("Clip 2026-12-31 19-07-00.mp4"));
        let c = reopen(&dir);
        assert_eq!(c.recordings().len(), 1);
        assert!(!c.library_damaged());
    }

    #[test]
    fn a_library_lost_while_the_drive_was_away_is_noticed_later() {
        let (dir, favorite) = damaged(|text| text.into());
        let (videos, away) = (dir.path().join("videos"), dir.path().join("away"));
        fs::remove_file(dir.path().join("data/library.json")).unwrap();
        fs::rename(&videos, &away).unwrap();
        for _ in 0..2 {
            assert!(!reopen(&dir).library_damaged(), "nothing to ask about yet");
        }
        // Something new is recorded meanwhile, which writes a library again.
        let c = reopen(&dir);
        lock(&c.library).keep_undecided().unwrap();
        drop(c);
        let _ = fs::remove_dir_all(&videos);
        fs::rename(&away, &videos).unwrap();
        let c = reopen(&dir);
        assert_eq!(c.recordings().len(), 3);
        overflow(&c);
        assert!(favorite.is_file(), "the favorite was deleted");
        assert!(c.library_damaged());
        c.accept_library().unwrap();
        drop(c);
        assert!(!reopen(&dir).library_damaged(), "asked only once");
    }

    #[test]
    fn a_drive_that_comes_back_while_openclip_runs_asks_too() {
        let (dir, favorite) = damaged(|text| text.into());
        let (videos, away) = (dir.path().join("videos"), dir.path().join("away"));
        fs::remove_file(dir.path().join("data/library.json")).unwrap();
        fs::rename(&videos, &away).unwrap();
        let c = reopen(&dir);
        let _ = fs::remove_dir_all(&videos);
        fs::rename(&away, &videos).unwrap();
        c.find_recordings(); // as after a session that ended badly
        assert_eq!(c.recordings().len(), 3);
        overflow(&c);
        assert!(favorite.is_file(), "the favorite was deleted");
        assert!(c.library_damaged());
    }

    #[test]
    fn players_with_only_highlights_are_asked_too() {
        let (dir, favorite) = damaged(|text| text.into());
        let (videos, away) = (dir.path().join("videos"), dir.path().join("away"));
        // The recorder only ever went on with a game.
        let settings = Settings { cs2_highlights: Some(true), ..Default::default() };
        settings.save(&dir.path().join("data/settings.json")).unwrap();
        fs::remove_file(dir.path().join("data/library.json")).unwrap();
        fs::rename(&videos, &away).unwrap();
        let c = reopen(&dir);
        lock(&c.library).keep_undecided().unwrap(); // a new highlight writes the library
        drop(c);
        let _ = fs::remove_dir_all(&videos);
        fs::rename(&away, &videos).unwrap();
        let c = reopen(&dir);
        overflow(&c);
        assert!(favorite.is_file(), "the favorite was deleted");
        assert!(c.library_damaged());
    }

    #[test]
    fn a_search_that_ends_does_not_end_another() {
        let (dir, _) = damaged(|_| "{not json".into());
        let c = Controller::open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        let chosen = c.search();
        c.search_first(c.unlisted());
        assert!(c.is_searching() && c.accept_library().is_err());
        drop(chosen);
        assert!(!c.is_searching());
        c.accept_library().unwrap();
    }

    #[test]
    fn an_empty_folder_asks_nothing() {
        let (dir, c, _) = controller();
        let other = dir.path().join("other");
        fs::create_dir(&other).unwrap();
        let _ = c.update_settings(Settings { recordings_dir: Some(other), ..c.settings() });
        assert!(!c.library_damaged() && !c.settings().limits_lost);
    }

    #[test]
    fn opens_when_a_missing_library_cannot_be_written() {
        let (dir, _) = damaged(|text| text.into());
        let file = dir.path().join("data/library.json");
        fs::remove_file(&file).unwrap();
        // Something in the way of the new file, as a full drive would be.
        fs::create_dir(file.with_extension("json.tmp")).unwrap();
        let (data, videos) = (dir.path().join("data"), dir.path().join("videos"));
        assert!(Controller::open(&data, &videos).unwrap().library_damaged());
    }

    #[test]
    fn nobody_is_asked_while_everything_is_there() {
        let (dir, c, _) = filming();
        c.start().unwrap();
        for _ in 0..3 {
            c.save_clip().unwrap();
        }
        drop(c);
        let c = reopen(&dir);
        overflow(&c);
        assert_eq!(c.recordings().len(), 1);
    }

    #[test]
    fn a_new_install_has_nothing_to_ask() {
        let (_dir, c, _) = controller();
        assert!(!c.library_damaged());
    }

    #[test]
    fn the_window_cannot_change_what_belongs_to_the_game() {
        let (dir, c, _) = controller();
        c.set_highlights(Game::Cs2, false).unwrap();
        c.set_cs2_secret("mine").unwrap();
        let change = r#"{"cs2_highlights":true,"geometry_dash_highlights":true,"cs2_told":true,"cs2_shown":true,"cs2_secret":"x","fps":30}"#;
        c.change_settings(changes(change)).unwrap();
        c.update_settings(Settings::default()).unwrap();
        let read = |s: Settings| {
            assert_eq!(s.geometry_dash_highlights, None);
            (s.cs2_highlights, s.cs2_told, s.cs2_secret)
        };
        assert_eq!(read(c.settings()), (Some(false), false, Some("mine".into())));
        assert!(!c.settings().cs2_shown);
        c.set_cs2_told().unwrap();
        let again = open(&dir.path().join("data"), dir.path()).unwrap();
        assert_eq!(read(again.settings()), (Some(false), true, Some("mine".into())));
    }

    #[test]
    fn a_crash_while_cutting_leaves_nothing_for_good() {
        let dir = tempfile::tempdir().unwrap();
        let videos = dir.path().join("videos");
        fs::create_dir_all(videos.join("Discord")).unwrap();
        let (ours, theirs) = (
            [
                "Clip 2026-01-01 00-00-01 uncut.part.mp4",
                "Clip 2026-01-01 00-00-01 highlight 2.part.mp4",
                "Clip 2026-01-01 00-00-01 trim 1.part.mp4",
                "Discord/Clip 2026-01-01 00-00-01.part.mp4",
                "Discord/Session 2026-01-01 00-00-01 2.part.pass-0.log.mbtree",
            ],
            [
                "Clip 2026-01-01 00-00-01 trim x.part.mp4",
                "Discord/Clip 2026-01-01 00-00-01.mp4",
                "Discord/mine.part.mp4",
                "Clip 2026-01-01 00-00-01.part.mp4",
                "My match uncut.part.mp4",
                "highlight 1.part.mp4",
                "notes.txt",
            ],
        );
        for name in ours.iter().chain(&theirs) {
            fs::write(videos.join(name), "x").unwrap();
        }
        open(&dir.path().join("data"), &videos).unwrap();
        for name in ours {
            assert!(!videos.join(name).exists(), "{name}");
        }
        for name in theirs {
            assert!(videos.join(name).exists(), "{name}");
        }
    }

    /// Somebody who plays CS2, knows what openclip does then, and has never used the recorder.
    fn player() -> (TempDir, Controller, Arc<AtomicBool>) {
        let (dir, c, broken) = filming();
        c.set_highlights(Game::Cs2, true).unwrap();
        c.set_cs2_told().unwrap();
        (dir, c, broken)
    }

    #[test]
    fn the_recorder_comes_and_goes_with_the_game() {
        let (dir, c, _) = player();
        assert!(!c.follow_game(None, false).unwrap());
        assert!(c.follow_game(Some(Game::Cs2), false).unwrap() && c.status().buffering);
        assert!(!c.follow_game(Some(Game::Cs2), false).unwrap());
        add(&c, vec![kill(3, "competitive")]);
        assert!(c.follow_game(None, false).unwrap() && !c.status().buffering);
        assert_eq!(c.recordings().len(), 1);
        // The next time it is opened.
        assert!(c.follow_game(Some(Game::Cs2), false).unwrap() && c.status().buffering);
        c.save_clip().unwrap();
        drop(c);
        let c = open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        assert!(!c.settings().starts_by_itself());
    }

    #[test]
    fn a_game_waits_until_openclip_has_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let c = open(dir.path(), dir.path()).unwrap();
        c.set_highlights(Game::Cs2, true).unwrap();
        c.set_cs2_told().unwrap();
        assert!(!c.follow_game(Some(Game::Cs2), false).unwrap());
        c.set_recorder(Box::new(Fake::default()));
        assert!(c.follow_game(Some(Game::Cs2), false).unwrap());
    }

    #[test]
    fn nothing_records_for_a_game_before_the_player_knows() {
        let (_dir, c, _) = filming();
        assert!(!c.follow_game(Some(Game::Cs2), false).unwrap());
        c.set_highlights(Game::Cs2, true).unwrap();
        assert!(!c.follow_game(Some(Game::Cs2), false).unwrap());
        c.set_cs2_told().unwrap();
        assert!(c.follow_game(Some(Game::Cs2), false).unwrap());
        // Turning highlights off is like closing the game.
        c.set_highlights(Game::Cs2, false).unwrap();
        assert!(c.follow_game(Some(Game::Cs2), false).unwrap() && !c.status().buffering);
        assert!(!c.follow_game(Some(Game::Cs2), false).unwrap());
    }

    #[test]
    fn a_recorder_that_the_player_turned_on_stays_on() {
        let (_dir, c, _) = player();
        c.start().unwrap();
        assert!(!c.follow_game(Some(Game::Cs2), false).unwrap());
        assert!(!c.follow_game(None, false).unwrap());
        assert!(c.status().buffering);
        // Also if the game did, and the player turned it off and on again.
        c.stop().unwrap();
        c.follow_game(None, false).unwrap();
        assert!(c.follow_game(Some(Game::Cs2), false).unwrap());
        c.stop().unwrap();
        c.start().unwrap();
        assert!(!c.follow_game(None, false).unwrap());
        assert!(c.status().buffering);
    }

    #[test]
    fn a_recorder_that_the_player_turned_off_stays_off() {
        let (_dir, c, _) = player();
        c.follow_game(Some(Game::Cs2), false).unwrap();
        c.stop().unwrap();
        for _ in 0..3 {
            assert!(!c.follow_game(Some(Game::Cs2), false).unwrap());
        }
        assert!(!c.status().buffering);
        c.follow_game(None, false).unwrap();
        assert!(c.follow_game(Some(Game::Cs2), false).unwrap());
    }

    #[test]
    fn a_session_outlasts_the_game() {
        let (_dir, c, _) = player();
        c.follow_game(Some(Game::Cs2), false).unwrap();
        c.toggle_session().unwrap();
        assert!(!c.follow_game(None, false).unwrap());
        assert!(c.status().session);
        // Opened and closed again in the meantime.
        assert!(!c.follow_game(Some(Game::Cs2), false).unwrap());
        assert!(!c.follow_game(None, false).unwrap());
        c.toggle_session().unwrap();
        assert!(c.follow_game(None, false).unwrap() && !c.status().buffering);
    }

    #[test]
    fn a_game_keeps_the_recorder_through_restarts() {
        let (_dir, c, broken) = player();
        c.follow_game(Some(Game::Cs2), false).unwrap();
        broken.store(true, SeqCst);
        assert!(c.check_recorder().unwrap().running);
        broken.store(false, SeqCst);
        c.update_settings(Settings { fps: 30, ..c.settings() }).unwrap();
        assert!(c.status().buffering);
        assert!(c.follow_game(None, false).unwrap() && !c.status().buffering);
    }

    #[test]
    fn a_failed_start_is_not_tried_again_during_the_game() {
        let (_dir, c, _) = player();
        let refuses = Arc::new(AtomicBool::new(true));
        c.set_recorder(Box::new(Fake { refuses: refuses.clone(), ..Default::default() }));
        assert!(c
            .follow_game(Some(Game::Cs2), false)
            .unwrap_err()
            .to_string()
            .contains("no encoder"));
        refuses.store(false, SeqCst);
        assert!(!c.follow_game(Some(Game::Cs2), false).unwrap());
        c.follow_game(None, false).unwrap();
        assert!(c.follow_game(Some(Game::Cs2), false).unwrap());
    }

    #[test]
    fn the_reason_that_recording_ended_outlasts_the_game() {
        let (_dir, c, broken) = player();
        c.follow_game(Some(Game::Cs2), false).unwrap();
        broken.store(true, SeqCst);
        assert!(c.check_recorder().unwrap().running);
        assert!(!c.check_recorder().unwrap().running);
        assert!(c.status().problem.is_some());
        c.follow_game(None, false).unwrap();
        assert!(c.status().problem.is_some());
        // And the game no longer has a say in it.
        broken.store(false, SeqCst);
        assert!(c.follow_game(Some(Game::Cs2), false).unwrap());
    }

    #[test]
    fn a_failed_save_loses_only_the_oldest_play() {
        let (_dir, c, broken) = filming();
        c.start().unwrap();
        add(&c, vec![kill(25, "competitive"), kill(12, "competitive")]);
        lock(&c.recorder).as_mut().unwrap().stop().unwrap(); // so that it can't save
        assert!(c.save_highlights().is_empty() && c.highlight_problem().is_some());
        lock(&c.recorder).as_mut().unwrap().start().unwrap();
        assert!(!broken.load(SeqCst) && !lock(&c.plays).is_empty());
        c.stop().unwrap();
        assert_eq!(c.recordings().len(), 1);
    }

    #[test]
    fn no_question_about_the_screen_covers_a_game() {
        let (_dir, c, _) = player();
        assert!(!c.follow_game(Some(Game::Cs2), true).unwrap());
        c.note(|s| s.wayland_token = Some("screen 1".into())).unwrap();
        assert!(c.follow_game(Some(Game::Cs2), true).unwrap());
    }

    #[test]
    fn another_game_is_followed_the_same_way() {
        let (_dir, c, _) = filming();
        let game = Game::GeometryDash;
        // Off until the player turns it on, and another game's switch is no help.
        c.set_highlights(Game::Cs2, true).unwrap();
        assert!(!c.follow_game(Some(game), false).unwrap() && c.open_game().is_none());
        c.set_highlights(game, true).unwrap();
        assert!(c.follow_game(Some(game), false).unwrap());
        assert_eq!(c.open_game(), Some(game));
        let around = Around { before: Duration::from_secs(15), after: Duration::from_secs(4) };
        let complete = What::Complete;
        add(&c, vec![Moment { game, what: complete, around, ..kill(14, "competitive") }]);
        let made = c.save_highlights().remove(0);
        assert_eq!(
            (made.title.as_str(), made.game.as_deref()),
            ("Completed Mirage", Some(game.name()))
        );
        // 15 seconds before and 4 after.
        assert!((18_900..=20_200).contains(&made.duration_ms), "{}", made.duration_ms);
        // From one game straight to another, the recorder just goes on.
        c.set_cs2_told().unwrap();
        assert!(!c.follow_game(Some(Game::Cs2), false).unwrap() && c.status().buffering);
        assert!(c.follow_game(None, false).unwrap() && !c.status().buffering);
        // Turning the recorder off in one game says nothing about the next.
        assert!(c.follow_game(Some(Game::Cs2), false).unwrap());
        c.stop().unwrap();
        assert!(!c.follow_game(Some(Game::Cs2), false).unwrap());
        assert!(c.follow_game(Some(game), false).unwrap() && c.status().buffering);
    }
}
