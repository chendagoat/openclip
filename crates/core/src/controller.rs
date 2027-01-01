//! Joins the recorder, the library and the settings. The window, tray and hotkeys all go through
//! here, from any thread.

use crate::{
    library::{Kind, Library, Recording},
    media::Ffmpeg,
    moving,
    settings::{Microphone, Settings},
    shrink::{Cancel, DISCORD_BYTES},
    Error, Result,
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError, TryLockError},
    time::{Duration, Instant},
};

pub type RecorderResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// What the controller needs from the recording engine.
pub trait Recorder: Send {
    /// Used from the next start on.
    fn configure(&mut self, settings: &Settings, recordings_dir: &Path);
    fn start(&mut self) -> RecorderResult<()>;
    /// Returns the session's file if stopping ended one.
    fn stop(&mut self) -> RecorderResult<Option<PathBuf>>;
    fn save_clip(&mut self) -> RecorderResult<PathBuf>;
    fn start_session(&mut self) -> RecorderResult<()>;
    fn stop_session(&mut self) -> RecorderResult<PathBuf>;
    /// False if recording ended without being asked to, as when the graphics driver restarts or
    /// the drive is full.
    fn is_healthy(&self) -> bool;
    fn encoder(&self) -> Option<String>;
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
    pub session: bool,
    /// When each began, in milliseconds since 1970, so the window can show how long ago that was.
    pub buffering_since_ms: Option<u64>,
    pub session_since_ms: Option<u64>,
    pub encoder: Option<String>,
    /// The settings on screen differ from the ones being recorded with.
    pub restart_needed: bool,
    /// Why the recorder is off, if nobody turned it off.
    pub problem: Option<String>,
}

/// What [`Controller::check_recorder`] found and did.
#[derive(Debug)]
pub struct Recovery {
    /// The session that was cut short, if one was.
    pub session: Option<Recording>,
    /// Whether the recorder runs again.
    pub running: bool,
}

pub struct Controller {
    data_dir: PathBuf,
    default_recordings_dir: PathBuf,
    ffmpeg: Option<Ffmpeg>,
    // Held for as long as the engine is busy; everything else stays quick to lock.
    recorder: Mutex<Option<Box<dyn Recorder>>>,
    status: Mutex<Status>,
    settings: Mutex<Settings>,
    library: Mutex<Library>,
    /// The settings the recorder was last started with.
    recording_with: Mutex<Settings>,
    last_recovery: Mutex<Option<Instant>>,
    /// Thumbnails are made one at a time, so opening a long library doesn't take over the computer.
    making_thumbnail: Mutex<()>,
}

impl Controller {
    pub fn open(data_dir: &Path, default_recordings_dir: &Path) -> Result<Self> {
        let settings = Settings::load(&data_dir.join("settings.json"))?;
        let this = Self {
            data_dir: data_dir.to_owned(),
            default_recordings_dir: default_recordings_dir.to_owned(),
            ffmpeg: Ffmpeg::find().ok(),
            recorder: Mutex::new(None),
            status: Mutex::default(),
            recording_with: Mutex::new(settings.clone()),
            last_recovery: Mutex::default(),
            settings: Mutex::new(settings),
            library: Mutex::new(Library::open(&data_dir.join("library.json"))?),
            making_thumbnail: Mutex::default(),
        };
        lock(&this.library).forget_foreign()?;
        this.drop_old_thumbnails();
        this.find_recordings();
        // A move that was cut off leaves the originals where they were, and part of a copy here.
        let dir = this.recordings_dir();
        for r in this.outside(&dir) {
            if let Some(name) = r.path.file_name() {
                let _ = fs::remove_file(moving::unfinished(&dir.join(name)));
            }
        }
        // Recordings mean that someone turned the recorder on, even before this was kept track of.
        if !lock(&this.library).list().is_empty() {
            lock(&this.settings).started = true;
        }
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
        self.with_recorder(|r| self.launch(r))?;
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
        let settings = self.settings();
        r.configure(&settings, &self.recordings_dir());
        r.start().map_err(Error::Recorder)?;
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

    /// Returns the session's file if stopping ended one. Whatever happens, the recorder is off.
    fn halt(&self, r: &mut Box<dyn Recorder>) -> Result<Option<PathBuf>> {
        self.remember_wayland_token(r.as_ref());
        let result = r.stop().map_err(Error::Recorder);
        *lock(&self.status) = Status { ready: true, ..Default::default() };
        result
    }

    /// Stops recording. A running session is kept and returned.
    pub fn stop(&self) -> Result<Option<Recording>> {
        match self.with_recorder(|r| self.halt(r)) {
            Ok(session) => session.map(|path| self.keep(&path, Kind::Session)).transpose(),
            Err(e) => {
                self.find_recordings(); // what there is of the session
                Err(e)
            }
        }
    }

    /// Restarts the recorder if it records with other settings than the current ones. A session
    /// carries on first.
    fn apply_settings(&self) -> Result<()> {
        if !self.status().buffering {
            return Ok(()); // the next start uses them, and so does one that is still going on
        }
        self.with_recorder(|r| {
            let changed = records_differently(&lock(&self.recording_with), &self.settings());
            {
                let mut status = lock(&self.status);
                status.restart_needed = changed && status.buffering && status.session;
                if !changed || !status.buffering || status.session {
                    return Ok(());
                }
            }
            if let Err(e) = self.halt(r) {
                log::warn!("while restarting the recorder: {e}");
            }
            self.launch(r).inspect_err(|e| lock(&self.status).problem = Some(e.to_string()))
        })
    }

    /// Notices a recorder that ended by itself and starts it again. Returns `None` if all is well.
    /// To be called every few seconds.
    pub fn check_recorder(&self) -> Option<Recovery> {
        if !self.status().buffering {
            return None;
        }
        // Busy means that someone is using it, and they will hear of any trouble.
        let mut recorder = match self.recorder.try_lock() {
            Ok(recorder) => recorder,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        let r = recorder.as_mut()?;
        if !self.status().buffering || r.is_healthy() {
            return None;
        }
        log::warn!("recording ended by itself");
        let had_session = self.status().session;
        let session = self.halt(r).unwrap_or_else(|e| {
            log::warn!("while cleaning up: {e}");
            None
        });
        // Once more and no further: something that keeps breaking needs a person.
        let again = lock(&self.last_recovery).replace(Instant::now());
        let result = if again.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            Err("Recording keeps ending by itself. A full drive or the graphics driver can cause that.".to_owned())
        } else {
            self.launch(r).map_err(|e| e.to_string())
        };
        drop(recorder);
        let running = result.is_ok();
        lock(&self.status).problem = result.err();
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

    pub fn save_clip(&self) -> Result<Recording> {
        let path = self.with_recorder(|r| {
            self.remember_wayland_token(r.as_ref());
            r.save_clip().map_err(Error::Recorder)
        })?;
        self.keep(&path, Kind::Clip)
    }

    /// Starts a session, or ends the running one and returns it. Turns the recorder on if needed.
    pub fn toggle_session(&self) -> Result<Option<Recording>> {
        if !self.status().buffering {
            self.start()?;
        }
        let ended = self.with_recorder(|r| {
            let running = self.status().session;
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
        let (old, new) = {
            let mut settings = lock(&self.settings);
            let mut new = edit(&settings)?.sanitized();
            // The window may not have heard yet of what the recorder noted down here.
            new.started |= settings.started;
            new.wayland_token = settings.wayland_token.clone();
            if let Some(folder) = &new.recordings_dir {
                if new.recordings_dir != settings.recordings_dir {
                    moving::check_writable(folder)?;
                }
            }
            new.save(&self.data_dir.join("settings.json"))?;
            (std::mem::replace(&mut *settings, new.clone()), new)
        };
        if new.storage_limit_gb != old.storage_limit_gb {
            self.enforce_limit();
        }
        if new.recordings_dir != old.recordings_dir {
            self.find_recordings();
        }
        self.apply_settings()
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
        moving::check_writable(folder)?;
        if !moving::same_folder(&self.recordings_dir(), folder) {
            // First, so a crash halfway leaves the moved ones where the next start looks for them.
            self.update_settings(Settings {
                recordings_dir: Some(folder.to_owned()),
                ..self.settings()
            })?;
        }
        progress(0.0);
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
            match moving::move_file(&r.path, folder, cancel, report, noted) {
                Ok(_) => result.moved += 1,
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

    /// The recordings that aren't in `folder`.
    pub fn outside(&self, folder: &Path) -> Vec<Recording> {
        let mut known: Vec<(PathBuf, bool)> = Vec::new();
        let mut list = self.recordings();
        list.retain(|r| {
            let parent = r.path.parent().unwrap_or(Path::new(""));
            if let Some((_, inside)) = known.iter().find(|(p, _)| p == parent) {
                return !inside;
            }
            let inside = moving::same_folder(parent, folder);
            known.push((parent.to_owned(), inside));
            !inside
        });
        list
    }

    pub fn recordings(&self) -> Vec<Recording> {
        lock(&self.library).list()
    }

    pub fn recording(&self, id: u64) -> Result<Recording> {
        lock(&self.library).get(id).cloned()
    }

    pub fn rename(&self, id: u64, title: &str) -> Result<()> {
        lock(&self.library).rename(id, title)
    }

    pub fn set_favorite(&self, id: u64, favorite: bool) -> Result<()> {
        lock(&self.library).set_favorite(id, favorite)
    }

    pub fn delete(&self, id: u64) -> Result<()> {
        lock(&self.library).delete(id)?;
        let _ = fs::remove_file(self.thumbnail_path(id));
        Ok(())
    }

    /// Saves part of a recording as a new clip. The original stays as it is.
    pub fn trim(&self, id: u64, start_ms: u64, end_ms: u64) -> Result<Recording> {
        let ffmpeg = self.ffmpeg.as_ref().ok_or(Error::NoFfmpeg)?;
        let source = self.recording(id)?;
        let end_ms = end_ms.min(source.duration_ms);
        let stem = source.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        // Keeps the "Clip" at the front that marks files openclip made.
        let stem = stem.strip_prefix("Session ").map(|s| format!("Clip {s}")).unwrap_or(stem);
        let output = (1..)
            .map(|n| source.path.with_file_name(format!("{stem} trim {n}.mp4")))
            .find(|p| !p.exists())
            .expect("there is always a next number");
        ffmpeg.trim(&source.path, &output, start_ms, end_ms)?;
        let duration = ffmpeg.duration_ms(&output)?;
        let title = format!("{} (trim)", source.title);
        let clip = lock(&self.library).add(&output, Kind::Clip, &title, duration)?;
        self.enforce_limit();
        Ok(clip)
    }

    /// A file of `start_ms..end_ms` that Discord takes. That is the recording itself if it already
    /// fits, and otherwise a smaller copy in a folder of its own, outside the library.
    pub fn copy_for_discord(
        &self,
        id: u64,
        (start_ms, end_ms): (u64, u64),
        cancel: &Cancel,
        progress: impl Fn(f64),
    ) -> Result<PathBuf> {
        let source = self.recording(id)?;
        let end_ms = end_ms.min(source.duration_ms);
        let whole = start_ms == 0 && end_ms == source.duration_ms;
        if whole && source.size_bytes <= DISCORD_BYTES {
            return Ok(source.path);
        }
        let ffmpeg = self.ffmpeg.as_ref().ok_or(Error::NoFfmpeg)?;
        let folder = source.path.with_file_name("Discord");
        fs::create_dir_all(&folder)?;
        let stem = source.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let output = std::iter::once(format!("{stem}.mp4"))
            .chain((2..).map(|n| format!("{stem} {n}.mp4")))
            .map(|name| folder.join(name))
            .find(|p| !p.exists())
            .expect("there is always a next number");
        ffmpeg.shrink(
            &source.path,
            &output,
            (start_ms, end_ms),
            DISCORD_BYTES,
            cancel,
            progress,
        )?;
        Ok(output)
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
        let recording = lock(&self.library).add(path, kind, &title, duration)?;
        self.enforce_limit();
        Ok(recording)
    }

    /// Lists what openclip made in the recordings folder and doesn't know of.
    fn find_recordings(&self) {
        let Some(ffmpeg) = &self.ffmpeg else { return };
        let dir = self.recordings_dir();
        let strays = lock(&self.library).strays(&dir).unwrap_or_else(|e| {
            log::warn!("could not look for recordings in {}: {e}", dir.display());
            Vec::new()
        });
        for path in strays {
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
        let Ok(files) = fs::read_dir(self.data_dir.join("thumbnails")) else { return };
        let library = lock(&self.library);
        for path in files.filter_map(|f| Some(f.ok()?.path())) {
            let id = path.file_stem().and_then(|s| s.to_str()?.parse().ok());
            if !id.is_some_and(|id| library.knows(id)) {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn enforce_limit(&self) {
        if let Some(limit) = self.settings().storage_limit_bytes() {
            for id in lock(&self.library).enforce_limit(limit) {
                let _ = fs::remove_file(self.thumbnail_path(id));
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

fn records_differently(a: &Settings, b: &Settings) -> bool {
    let recording = |s: &Settings| {
        (
            s.recordings_dir.clone(),
            (s.buffer_seconds, s.fps, s.bitrate_kbps, s.output_height),
            (s.capture, s.game_audio, s.microphone),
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
    use std::sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        Arc,
    };
    use tempfile::TempDir;

    /// Writes small files where the engine would write videos.
    #[derive(Default)]
    struct Fake {
        dir: PathBuf,
        running: bool,
        session: bool,
        files: u32,
        broken: Arc<AtomicBool>,
        starts: Arc<Mutex<Vec<Settings>>>,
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
            self.running = true;
            Ok(())
        }
        fn stop(&mut self) -> RecorderResult<Option<PathBuf>> {
            self.running = false;
            Ok(std::mem::take(&mut self.session).then(|| self.write("Session")))
        }
        fn save_clip(&mut self) -> RecorderResult<PathBuf> {
            if self.running {
                Ok(self.write("Clip"))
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
        fn encoder(&self) -> Option<String> {
            Some("fake".into())
        }
        fn wayland_token(&self) -> Option<String> {
            Some("token".into())
        }
        fn microphones(&self) -> RecorderResult<Vec<Microphone>> {
            Ok(Vec::new())
        }
    }

    fn controller() -> (TempDir, Controller, Arc<Mutex<Vec<Settings>>>) {
        let dir = tempfile::tempdir().unwrap();
        let c = Controller::open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
        let fake = Fake::default();
        let starts = fake.starts.clone();
        c.set_recorder(Box::new(fake));
        (dir, c, starts)
    }

    #[test]
    fn nothing_breaks_before_the_engine_is_ready() {
        let dir = tempfile::tempdir().unwrap();
        let c = Controller::open(dir.path(), dir.path()).unwrap();
        assert!(!c.status().ready);
        assert!(matches!(c.save_clip(), Err(Error::NotReady)));
        assert!(matches!(c.toggle_session(), Err(Error::NotReady)));
        c.update_settings(Settings { fps: 30, ..Default::default() }).unwrap();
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

        let c = Controller::open(&dir.path().join("data"), dir.path()).unwrap();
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
        let c = Controller::open(&dir.path().join("data"), dir.path()).unwrap();
        assert_eq!(c.settings().wayland_token.as_deref(), Some("token"));
    }

    #[test]
    fn remembers_that_someone_started_the_recorder() {
        let (dir, c, _) = controller();
        let before = c.settings();
        assert!(!before.started);
        c.start().unwrap();
        c.update_settings(before).unwrap();
        let reopen = || Controller::open(&dir.path().join("data"), dir.path()).unwrap();
        assert!(reopen().settings().started);

        // From before this was kept track of: a library, but no word of it in the settings.
        c.save_clip().unwrap();
        std::fs::remove_file(dir.path().join("data/settings.json")).unwrap();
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
        let first = c.trim(source.id, 2_000, 99_000).unwrap();
        assert_eq!(first.path, videos.join("Clip a trim 1.mp4"));
        assert_eq!((first.title.as_str(), first.kind), ("Session a (trim)", Kind::Clip));
        assert!((1_900..=2_100).contains(&first.duration_ms), "{}", first.duration_ms);
        assert_eq!(c.trim(source.id, 0, 1_000).unwrap().path, videos.join("Clip a trim 2.mp4"));
        assert!(matches!(c.trim(source.id, 5_000, 9_000), Err(Error::BadTrim)));

        let thumb = c.thumbnail(first.id).unwrap();
        assert!(thumb.is_file());
        c.delete(first.id).unwrap();
        assert!(!thumb.exists() && !first.path.exists() && source.path.exists());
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
        let c = Controller::open(&dir.path().join("data"), &videos).unwrap();
        assert_eq!(c.recordings().len(), 1);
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
        let c = Controller::open(&dir.path().join("data"), &videos).unwrap();
        let shown = c.thumbnail(c.recordings()[0].id).unwrap();
        assert_ne!(fs::read(shown).unwrap(), b"of something else");
    }

    fn changes(text: &str) -> serde_json::Map<String, serde_json::Value> {
        serde_json::from_str(text).unwrap()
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
        let c = Controller::open(&dir.path().join("data"), &dir.path().join("videos")).unwrap();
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
}
