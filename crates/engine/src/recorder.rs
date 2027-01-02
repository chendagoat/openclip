use crate::{
    capture::{self, Screen, Source, System, Value},
    turns, Error, Result,
};
use libobs_wrapper::{
    capabilities::{EncoderTypeInfo, ListValue, ObsCapabilities, PropertyKind},
    context::ObsContext,
    data::{
        audio::{AudioMixMask, ObsAudioInfo},
        object::ObsObjectTrait,
        output::{ObsOutputRef, ObsOutputTrait, ObsReplayBufferOutputRef},
        video::{ObsVideoInfo, ObsVideoInfoBuilder},
        ObsData, ObsDataSetters,
    },
    encoders::{audio::ObsAudioEncoder, video::ObsVideoEncoder},
    enums::{ObsBoundsType, ObsLogLevel, ObsSamplesPerSecond, ObsScaleType, ObsSpeakerLayout},
    graphics::Vec2,
    logger::ObsLogger,
    scenes::{ObsSceneRef, ObsTransformInfoBuilder, SceneItemTrait},
    sources::{ObsSourceAudioExt, ObsSourceRef},
    sys as libobs,
    utils::{ObsPath, OutputInfo, StartupInfo, StartupPaths},
};
use openclip_core::{
    controller::{Recorder, RecorderResult},
    names,
    settings::{CaptureMode, Microphone, Settings},
};
use std::{
    ffi::CStr,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

const AUDIO_KBPS: i64 = 192;

#[derive(Debug, Clone)]
pub struct RecorderConfig {
    pub settings: Settings,
    /// Where recordings are written.
    pub recordings_dir: PathBuf,
    /// A folder OBS's plugins may keep their own files in.
    pub plugin_config_dir: PathBuf,
}

/// Keeps the last seconds of play in memory and writes clips and sessions.
///
/// OBS allows one of these per process.
pub struct ObsRecorder {
    context: ObsContext,
    config: RecorderConfig,
    screen: Screen,
    // The bindings keep every scene and output they create until OBS shuts down, so these are
    // made once and reused rather than built again for each start or session.
    scene: ObsSceneRef,
    replay: ObsReplayBufferOutputRef,
    session: ObsOutputRef,
    running: Option<Running>,
    /// The picture that a game should appear in, while nothing is recorded.
    resting: Option<ObsSourceRef>,
    last_clip: Option<Instant>,
}

struct Running {
    session: Option<PathBuf>,
    video: Arc<ObsVideoEncoder>,
    /// One for each of [`capture::TRACKS`], or only the first.
    audio: Vec<Arc<ObsAudioEncoder>>,
    encoder: String,
    picture: ObsSourceRef,
    frames: Frames,
}

/// Whether a game and the encoder would fight over the processor.
fn has_few_cores() -> bool {
    cores() <= 4
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// Puts Apple's encoder that runs on the processor behind x264, which does as well. OBS takes at most
/// one finished picture from it for each new one (mac-videotoolbox 32.1, `vt_encode`). Once it has
/// fallen behind on a slow Mac it stays there, and OBS can't save a clip until it catches up.
fn last_resort_last<T>(encoders: &mut [T], id: impl Fn(&T) -> &str) {
    encoders.sort_by_key(|encoder| id(encoder) == "com.apple.videotoolbox.videoencoder.h264");
}

fn encoders(capabilities: &ObsCapabilities) -> Vec<&EncoderTypeInfo> {
    let mut all = capabilities.select_video_encoder().codec("h264").prefer_hardware().matches();
    last_resort_last(&mut all, |encoder| encoder.id());
    all
}

/// Whether an encoder gets a bitrate that varies. Apple's is left as it is, and x264 only has its
/// padding taken away: what it calls VBR goes by quality instead.
fn varies(encoder: &str) -> bool {
    ["amf", "nvenc", "qsv"].iter().any(|name| encoder.contains(name))
}

/// How many pictures x264 works on at once. By itself it takes one and a half for every core, and
/// keeps several whole pictures in memory for each: almost 1 GB at 1080p with 16 cores, where 4 do
/// the same work in 380 MB. `None` leaves it to x264, which takes fewer on a small processor.
fn x264_threads((width, height): (u32, u32), fps: u32, cores: usize) -> Option<u32> {
    let pixels = u64::from(width) * u64::from(height) * u64::from(fps);
    let large = pixels > 2 * 1920 * 1080 * 60;
    (cores >= 4).then_some(if large && cores >= 8 { 8 } else { 4 })
}

/// How many frames there should have been since the start, and how many were late.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Frames {
    all: u32,
    late: u32,
}

impl ObsRecorder {
    pub fn new(config: RecorderConfig) -> Result<Self> {
        std::fs::create_dir_all(&config.plugin_config_dir)?;
        let mut startup = StartupInfo::new()
            .set_video_info(small_video(1))
            // What sound devices run at, so nothing has to be converted.
            .set_audio_info(ObsAudioInfo::new(
                ObsSamplesPerSecond::F48000,
                ObsSpeakerLayout::Stereo,
                0,
                false,
            ))
            .set_module_config_path(obs_path(&config.plugin_config_dir))
            .set_logger(Box::new(LogBridge));
        if let Some(paths) = startup_paths(&config.plugin_config_dir)? {
            startup = startup.set_startup_paths(paths);
        }
        let mut context = startup.start()?;
        never_monitor(&context);
        let scene = context.scene("openclip", Some(0))?;
        let data = context.data()?;
        let replay =
            context.replay_buffer(OutputInfo::new("replay_buffer", "replay", Some(data), None))?;
        let data = context.data()?;
        let session =
            context.output(OutputInfo::new("ffmpeg_muxer", "session", Some(data), None))?;
        let screen = Screen::main();
        Ok(Self {
            context,
            config,
            screen,
            scene,
            replay,
            session,
            running: None,
            resting: None,
            last_clip: None,
        })
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn is_session_running(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.session.is_some())
    }

    /// The OBS id of the video encoder in use, such as `obs_x264`.
    pub fn encoder(&self) -> Option<&str> {
        self.running.as_ref().map(|r| r.encoder.as_str())
    }

    /// The encoder that the next start will try first.
    pub fn likely_encoder(&self) -> Option<String> {
        let capabilities = self.context.capabilities().ok()?;
        encoders(&capabilities).first().map(|encoder| encoder.id().to_owned())
    }

    /// Starts keeping the last seconds of play.
    pub fn start(&mut self) -> Result<()> {
        if self.running.is_some() {
            return Ok(());
        }
        self.resting = None;
        let result = self.prepare().and_then(|picture| self.start_running(picture));
        if result.is_err() {
            self.let_go();
        }
        result
    }

    /// Has OBS draw the screen or the game, without recording it yet.
    fn prepare(&mut self) -> Result<ObsSourceRef> {
        self.screen = Screen::main(); // it may have changed since last time
        self.context.reset_video(video_info(&self.config.settings, &self.screen))?;
        self.build_scene()
    }

    /// Stops recording, but still looks for a game, which costs next to nothing: the encoder is what
    /// keeps a graphics card busy. Asked again, it only follows a change of the screen.
    pub fn rest(&mut self) -> Result<()> {
        if let Some(running) = self.running.take() {
            if running.session.is_some() {
                self.running = Some(running);
                return Err(Error::SessionRunning);
            }
            if let Err(e) = stop_output(&self.replay) {
                log::warn!("the recorder did not stop cleanly: {e}");
            }
            self.sound_gets_turns(false);
            self.resting = Some(running.picture);
            self.context.reset_video(small_video(10))?; // often enough to find a game
        }
        // Not once a game is there: it may have a resolution of its own, and is found already.
        if self.resting.is_some() && !self.sees_picture() && Screen::main() != self.screen {
            log::info!("the screen has changed");
            self.screen = Screen::main();
            self.resting = Some(self.build_scene()?);
        }
        Ok(())
    }

    /// Records again after [`Self::rest`], with the game it has found.
    pub fn wake(&mut self) -> Result<()> {
        let Some(picture) = self.resting.take() else { return self.start() };
        let video = video_info(&self.config.settings, &self.screen);
        let ready = self.context.reset_video(video).map_err(Error::from);
        let result = ready.and_then(|()| self.start_running(picture));
        if result.is_err() {
            self.let_go();
        }
        result
    }

    fn start_running(&mut self, picture: ObsSourceRef) -> Result<()> {
        std::fs::create_dir_all(&self.config.recordings_dir)?;
        self.sound_gets_turns(true);

        let capabilities = self.context.capabilities()?;
        let audio_type = capabilities
            .select_audio_encoder()
            .codec("aac")
            .best_available()
            .ok_or(Error::MissingPlugin("AAC audio"))?;
        let mut audio = Vec::new();
        for (track, name) in capture::TRACKS.iter().take(self.tracks()).enumerate() {
            let mut data = audio_type.default_settings_mut()?;
            data.set_int("bitrate", AUDIO_KBPS)?;
            audio.push(self.context.create_audio_encoder(audio_type, *name, Some(data), track)?);
        }

        // An encoder can be listed and still not work (an old driver, no free hardware session),
        // so the only real test is to start with it.
        let mut failures = Vec::new();
        for encoder in encoders(&capabilities) {
            match self.try_encoder(encoder, &audio) {
                Ok(video) => {
                    log::info!("recording with {}", encoder.id());
                    self.running = Some(Running {
                        session: None,
                        video,
                        audio,
                        encoder: encoder.id().to_owned(),
                        picture,
                        frames: Frames::default(),
                    });
                    return Ok(());
                }
                Err(e) => {
                    log::warn!("{} did not start: {e}", encoder.id());
                    failures.push(format!("{}: {e}", encoder.id()));
                }
            }
        }
        Err(Error::NoEncoder(failures.join("; ")))
    }

    /// Stops everything, even if part of it fails. Returns the session's file if one was recording.
    pub fn stop(&mut self) -> Result<Option<PathBuf>> {
        let session = self.is_session_running().then(|| self.stop_session());
        let mut stopped = Ok(());
        if self.running.take().is_some() {
            stopped = stop_output(&self.replay);
            self.let_go();
        } else if self.resting.take().is_some() {
            self.let_go();
        }
        let session = session.transpose()?;
        // The session is safe by now, and that matters more than how the rest went.
        if let Err(e) = stopped {
            log::warn!("the recorder did not stop cleanly: {e}");
        }
        Ok(session)
    }

    /// Whether everything that should be recording still is. OBS ends an output by itself when its
    /// encoder breaks or the drive is full.
    pub fn is_healthy(&self) -> bool {
        let Some(running) = &self.running else { return true };
        self.replay.is_active().unwrap_or(false)
            && (running.session.is_none() || self.session.is_active().unwrap_or(false))
    }

    fn picture(&self) -> Option<&ObsSourceRef> {
        self.running.as_ref().map(|r| &r.picture).or(self.resting.as_ref())
    }

    /// Whether OBS gets a picture from the game or the screen. Only known on Windows, where a game
    /// that can't be captured would otherwise go unnoticed.
    pub fn sees_picture(&self) -> bool {
        let Some(picture) = self.picture().filter(|_| cfg!(windows)) else { return true };
        let source = picture.__native_handle();
        let width = self.scene.runtime().run_with_obs_result(move || {
            // SAFETY: the handle keeps the source alive.
            unsafe { libobs::obs_source_get_width(source.raw_ptr_unchecked()) }
        });
        width.map_or(true, |width| width > 0)
    }

    /// The game that OBS gets its picture from, by the name on its window.
    pub fn game(&self) -> Option<String> {
        if !cfg!(windows) || self.config.settings.capture != CaptureMode::Game {
            return None;
        }
        let source = self.running.as_ref()?.picture.__native_handle();
        let hooked = self.scene.runtime().run_with_obs_result(move || {
            // SAFETY: the handle keeps the source alive. OBS fills `data`, whose text is copied
            // before it is freed the way OBS's own calldata_free does it.
            unsafe {
                let handler = libobs::obs_source_get_proc_handler(source.raw_ptr_unchecked());
                let mut data: libobs::calldata_t = std::mem::zeroed();
                let text = |data: &libobs::calldata_t, name: &CStr| {
                    let mut found = std::ptr::null();
                    let ok = libobs::calldata_get_string(data, name.as_ptr(), &mut found);
                    let found = (ok && !found.is_null()).then(|| CStr::from_ptr(found));
                    found.map(|t| t.to_string_lossy().into_owned()).unwrap_or_default()
                };
                let mut hooked = false;
                let into = (&raw mut hooked).cast();
                let found = libobs::proc_handler_call(handler, c"get_hooked".as_ptr(), &mut data)
                    && libobs::calldata_get_data(&data, c"hooked".as_ptr(), into, 1)
                    && hooked;
                let names = found.then(|| (text(&data, c"title"), text(&data, c"executable")));
                libobs::bfree(data.stack.cast());
                names
            }
        });
        let (title, program) = hooked.ok()??;
        game_name(&title, &program)
    }

    /// The share of frames since the last call that the graphics card drew or encoded too late.
    /// Each of those shows the one before it again.
    pub fn missed_frames(&mut self) -> f32 {
        let Some(running) = &mut self.running else { return 0.0 };
        let now = self.scene.runtime().run_with_obs_result(|| {
            // SAFETY: OBS runs, and counts these for as long as it does.
            unsafe {
                let video = libobs::obs_get_video();
                let skipped = libobs::video_output_get_skipped_frames(video);
                Frames {
                    all: libobs::obs_get_total_frames(),
                    late: libobs::obs_get_lagged_frames() + skipped,
                }
            }
        });
        let Ok(now) = now else { return 0.0 };
        let before = std::mem::replace(&mut running.frames, now);
        missed(before, now)
    }

    /// See [`turns`]. Only while recording, or OBS would mix sound for nothing.
    fn sound_gets_turns(&self, on: bool) {
        let change = if on { turns::begin } else { turns::end };
        if let Err(e) = self.scene.runtime().run_with_obs_result(change) {
            log::warn!("the sound may fall behind on a slow computer: {e}");
        }
    }

    /// Lets go of the screen and the microphone. OBS can't stop drawing altogether, so it draws
    /// next to nothing until the next start.
    fn let_go(&mut self) {
        self.sound_gets_turns(false);
        if let Err(e) = self.scene.clear() {
            log::warn!("could not let go of the screen: {e}");
        }
        if let Err(e) = self.context.reset_video(small_video(1)) {
            log::warn!("OBS keeps drawing at full speed: {e}");
        }
    }

    /// Writes the last seconds of play to a file. Returns it once it is complete, and the moment
    /// it was asked for, which is where the recording in it ends.
    pub fn save_clip(&mut self) -> Result<(PathBuf, Instant)> {
        if self.running.is_none() {
            return Err(Error::NotRunning);
        }
        // OBS names clips by the second, and one with the same name replaces another.
        if let Some(last) = self.last_clip {
            std::thread::sleep(Duration::from_millis(1_050).saturating_sub(last.elapsed()));
        }
        let asked = Instant::now();
        self.last_clip = Some(asked);
        // Long clips take a while on a hard drive, which writes at least 20 MB a second.
        let patience = Duration::from_secs(30 + self.config.settings.clip_bytes() / 20_000_000);
        let saved: PathBuf = self.replay.save_buffer_with_timeout(patience)?.into();
        log::info!("OBS took {:.1} s to save", asked.elapsed().as_secs_f32());
        let clip = names::claim(&saved)?;
        Ok((clip, asked))
    }

    pub fn start_session(&mut self) -> Result<()> {
        let running = self.running.as_mut().ok_or(Error::NotRunning)?;
        if running.session.is_some() {
            return Err(Error::SessionRunning);
        }
        let now = chrono::Local::now().naive_local();
        let path = names::for_session(&self.config.recordings_dir, now);
        let mut data = self.context.data()?;
        data.set_string("path", obs_path(&path).build())?;
        // Survives a crash or power cut: the file is playable up to that moment.
        data.set_string("muxer_settings", "movflags=frag_keyframe+empty_moov+delay_moov")?;
        self.session.update_settings(data)?;
        self.session.set_video_encoder(running.video.clone())?;
        set_sound(&self.session, &running.audio)?;
        self.session.start()?;
        running.session = Some(path);
        Ok(())
    }

    pub fn stop_session(&mut self) -> Result<PathBuf> {
        let running = self.running.as_mut().ok_or(Error::NotRunning)?;
        let path = running.session.take().ok_or(Error::NoSession)?;
        stop_output(&self.session)?;
        Ok(path)
    }

    /// The token that lets Wayland skip the "pick a screen" dialog next time.
    #[cfg(target_os = "linux")]
    pub fn wayland_token(&self) -> Option<String> {
        use libobs_simple::sources::linux::pipewire::{
            ObsPipeWireSourceRef, ObsPipeWireSourceType,
        };
        if System::current() != System::Wayland {
            return None;
        }
        let picture = self.running.as_ref()?.picture.clone();
        let source =
            ObsPipeWireSourceRef::new(picture, ObsPipeWireSourceType::ScreenCapture).ok()?;
        source.get_restore_token().ok().flatten().filter(|t| !t.is_empty())
    }

    #[cfg(not(target_os = "linux"))]
    pub fn wayland_token(&self) -> Option<String> {
        None
    }

    /// The microphones that are plugged in, without the entry that stands for the system's default.
    pub fn microphones(&self) -> Result<Vec<Microphone>> {
        let id = capture::microphone_id(System::current());
        let kind = self.context.source_type(id)?.ok_or(Error::MissingPlugin(id))?;
        let items = kind.properties()?.into_iter().find_map(|p| match p.kind {
            PropertyKind::List { items, .. } if p.name == "device_id" => Some(items),
            _ => None,
        });
        let microphones = items.unwrap_or_default().into_iter().filter_map(|i| match i.value {
            ListValue::String(id) if id != "default" => Some(Microphone { id, name: i.name }),
            _ => None,
        });
        Ok(microphones.collect())
    }

    fn build_scene(&mut self) -> Result<ObsSourceRef> {
        let system = System::current();
        self.scene.clear()?;
        let picture = capture::video(system, &self.config.settings, &self.screen);
        let item = self.add_source(&picture)?;
        // Fit whatever size the source turns out to have, now or later, into the frame.
        let (w, h) = (self.screen.width, self.screen.height);
        item.set_transform_info(
            &ObsTransformInfoBuilder::new()
                .set_bounds_type(ObsBoundsType::ScaleInner)
                .set_bounds(Vec2::new(w as f32, h as f32))
                .build(w, h),
        )?;
        for source in capture::audio(system, &self.config.settings) {
            // No sound is better than no recording.
            if let Err(e) = self.add_source(&source) {
                log::warn!("recording without {}: {e}", source.name);
            }
        }
        Ok(item.inner_source().clone())
    }

    fn add_source(
        &mut self,
        source: &Source,
    ) -> Result<libobs_wrapper::scenes::ObsSceneItemRef<ObsSourceRef>> {
        let kind = self.context.source_type(source.id)?.ok_or(Error::MissingPlugin(source.id))?;
        let mut data = kind.default_settings_mut()?;
        for (key, value) in &source.settings {
            match value {
                Value::Str(s) => data.set_string(*key, s.as_str())?,
                Value::Bool(b) => data.set_bool(*key, *b)?,
                Value::Int(i) => data.set_int(*key, *i)?,
            };
        }
        let item = self.scene.add_discovered_source(&kind, source.name, Some(data))?;
        // Fails for a picture without sound, which has no use for it.
        let tracks = AudioMixMask::from_bits(capture::tracks_of(source, &self.config.settings))?;
        let _ = item.inner_source().set_audio_mixes(tracks);
        Ok(item)
    }

    fn try_encoder(
        &self,
        encoder: &EncoderTypeInfo,
        audio: &[Arc<ObsAudioEncoder>],
    ) -> Result<Arc<ObsVideoEncoder>> {
        let s = &self.config.settings;
        let mut data = encoder.default_settings_mut()?;
        // A constant bitrate pads a menu or a quiet corner up to the full size with nothing at all.
        // Fast games look the same with both.
        let bitrate = i64::from(s.bitrate_kbps);
        data.set_string("rate_control", if varies(encoder.id()) { "VBR" } else { "CBR" })?;
        data.set_int("bitrate", bitrate)?;
        data.set_int("max_bitrate", bitrate * 3 / 2)?; // NVIDIA and Intel; AMD has the same by itself
                                                       // Trims can only start on a keyframe, so have one every second.
        data.set_int("keyint_sec", 1)?;
        if encoder.id() == "obs_x264" {
            // Looks the same as OBS's usual "veryfast" at these bitrates, for about half the work.
            data.set_string("preset", if has_few_cores() { "ultrafast" } else { "superfast" })?;
            let size = output_size((self.screen.width, self.screen.height), s.output_height);
            // The same pictures as ever, without the padding.
            let mut options = "filler=0".to_owned();
            if let Some(threads) = x264_threads(size, s.fps, cores()) {
                options += &format!(" threads={threads}");
            }
            data.set_string("x264opts", options)?;
        } else if encoder.id().contains("nvenc") {
            // These polish low bitrates by using the parts of the graphics card that games need.
            data.set_string("multipass", "disabled")?;
            data.set_bool("adaptive_quantization", false)?;
            data.set_bool("lookahead", false)?;
            data.set_bool("psycho_aq", false)?; // what OBS before version 31 calls it
                                                // OBS's usual "p5" keeps an older card busy for a difference nobody sees here.
            data.set_string("preset", "p3")?;
            data.set_string("preset2", "p3")?;
        } else if encoder.id().contains("qsv") {
            // Intel graphics share their memory and their power with the processor and the game.
            data.set_string("target_usage", "TU7")?;
        } else if encoder.id().contains("amf") {
            // OBS's usual "quality" keeps the encoder of an AMD card busy most of the time.
            data.set_string("preset", "speed")?;
        }
        let video = self.context.create_video_encoder(encoder, "video", Some(data))?;
        self.replay.update_settings(self.replay_settings()?)?;
        self.replay.set_video_encoder(video.clone())?;
        set_sound(&self.replay, audio)?;
        self.replay.start()?;
        Ok(video)
    }

    fn tracks(&self) -> usize {
        if capture::splits_sound(&self.config.settings) {
            capture::TRACKS.len()
        } else {
            1
        }
    }

    fn replay_settings(&self) -> Result<ObsData> {
        let s = &self.config.settings;
        let seconds = i64::from(s.buffer_seconds);
        let megabytes =
            seconds * (i64::from(s.bitrate_kbps) + AUDIO_KBPS * self.tracks() as i64) / 8 / 1000;
        let mut data = self.context.data()?;
        data.set_int("max_time_sec", seconds)?;
        // Room to spare, so time and not size decides how long clips are.
        data.set_int("max_size_mb", megabytes * 2 + 64)?;
        data.set_string("directory", obs_path(&self.config.recordings_dir).build())?;
        let format = format!("Clip %CCYY-%MM-%DD %hh-%mm-%ss{}", names::SAVING);
        data.set_string("format", format)?;
        data.set_string("extension", "mp4")?;
        // No faststart: it reads the file back while OBS is still writing it, which garbles clips.
        data.set_string("muxer_settings", "")?;
        data.set_bool("allow_spaces", true)?;
        Ok(data)
    }
}

/// Names a speaker that doesn't exist as the one OBS plays sound on, which openclip never has it do.
///
/// Otherwise it is the default one, which openclip also records. OBS then remembers the source that
/// records it, and forgets it only after its next round of sound (libobs 32.1,
/// `monitoring_duplicating_source`). By that time the source is gone when the recorder is turned
/// off, and reading it there has crashed all of openclip.
fn never_monitor(context: &ObsContext) {
    let done = context.runtime().run_with_obs_result(|| {
        // SAFETY: OBS runs, and copies both texts.
        unsafe { libobs::obs_set_audio_monitoring_device(c"none".as_ptr(), c"none".as_ptr()) }
    });
    if !matches!(done, Ok(true)) {
        log::warn!("OBS keeps its speaker for listening along");
    }
}

/// Sends OBS's messages to the app's log.
#[derive(Debug)]
struct LogBridge;

impl ObsLogger for LogBridge {
    fn log(&mut self, level: ObsLogLevel, msg: String) {
        // The bindings offer no other way in between OBS starting and OBS loading its plugins. If
        // this message ever changes, the plugins load again and nothing else happens.
        #[cfg(target_os = "linux")]
        if msg.ends_with("Adding module paths:") {
            leave_out_unused_plugins();
        }
        let level = match level {
            ObsLogLevel::Error => log::Level::Error,
            ObsLogLevel::Warning => log::Level::Warn,
            ObsLogLevel::Info => log::Level::Info,
            ObsLogLevel::Debug => log::Level::Debug,
        };
        log::log!(target: "obs", level, "{msg}");
    }
}

impl Drop for ObsRecorder {
    fn drop(&mut self) {
        if let Err(e) = self.stop() {
            log::error!("could not stop recording cleanly: {e}");
        }
    }
}

/// Gives an output its sound tracks, and takes away those of an earlier start.
fn set_sound(output: &impl ObsOutputTrait, tracks: &[Arc<ObsAudioEncoder>]) -> Result<()> {
    for slot in 0..capture::TRACKS.len() {
        match tracks.get(slot) {
            Some(track) => output.set_audio_encoder(track.clone(), slot)?,
            None => output.clear_audio_encoder(slot)?,
        }
    }
    Ok(())
}

/// Stops it the hard way if it doesn't end in time, so it never goes on unseen.
fn stop_output(output: &impl ObsOutputTrait) -> Result<()> {
    output.stop().inspect_err(|_| {
        if let Err(e) = output.force_stop() {
            log::error!("an output could not be stopped: {e}");
        }
    })?;
    Ok(())
}

fn obs_path(path: &Path) -> ObsPath {
    ObsPath::new(&path.to_string_lossy())
}

/// The least that OBS will draw, for while the recorder is off or rests.
fn small_video(fps: u32) -> ObsVideoInfo {
    ObsVideoInfoBuilder::new()
        .fps_num(fps)
        .base_width(64)
        .base_height(64)
        .output_width(64)
        .output_height(64)
        .build()
}

fn video_info(settings: &Settings, screen: &Screen) -> ObsVideoInfo {
    let (width, height) = (screen.width, screen.height);
    let (out_width, out_height) = output_size((width, height), settings.output_height);
    ObsVideoInfoBuilder::new()
        .fps_num(settings.fps)
        .base_width(width)
        .base_height(height)
        .output_width(out_width)
        .output_height(out_height)
        // OBS's own default. The one in the bindings, Lanczos, reads twice as many pixels.
        .scale_type(ObsScaleType::Bicubic)
        .build()
}

/// What to call a game: what its window says, or its program if that says nothing useful.
fn game_name(title: &str, program: &str) -> Option<String> {
    let title = title.replace(['™', '®', '©'], "");
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let program = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let program = program.strip_suffix(".exe").unwrap_or(program);
    let name = if (1..=48).contains(&title.chars().count()) { &title } else { program };
    (!name.is_empty()).then(|| name.to_owned())
}

fn missed(before: Frames, now: Frames) -> f32 {
    let all = now.all.saturating_sub(before.all);
    let late = now.late.saturating_sub(before.late);
    if all == 0 {
        return 0.0;
    }
    late as f32 / all as f32
}

/// Shrinks the screen to `limit` lines, keeping its shape. Never enlarges.
fn output_size((width, height): (u32, u32), limit: Option<u32>) -> (u32, u32) {
    match limit {
        Some(limit) if limit < height => {
            let scaled = u64::from(width) * u64::from(limit) / u64::from(height);
            ((scaled as u32) & !1, limit)
        }
        _ => (width, height),
    }
}

/// The system's OBS already knows where its own plugins are. Pointing the bindings at the same
/// folder would load every plugin twice, so they get an empty one.
#[cfg(target_os = "linux")]
fn startup_paths(own_dir: &Path) -> Result<Option<StartupPaths>> {
    let extra = own_dir.join("extra");
    std::fs::create_dir_all(&extra)?;
    Ok(Some(StartupPaths::new(obs_path(&extra), obs_path(&extra), obs_path(&extra))))
}

/// The system's OBS brings everything it needs for streaming. One of those plugins loads a whole
/// web browser and another contacts obsproject.com, and openclip uses none of them.
#[cfg(target_os = "linux")]
fn leave_out_unused_plugins() {
    // Looked up by name because OBS before version 32 doesn't have it.
    // SAFETY: the name is a valid C string.
    let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"obs_add_disabled_module".as_ptr()) };
    if found.is_null() {
        return;
    }
    // SAFETY: obs.h declares it as `void obs_add_disabled_module(const char *name)`.
    let leave_out: extern "C" fn(*const std::ffi::c_char) = unsafe { std::mem::transmute(found) };
    for plugin in [
        c"obs-browser",
        c"rtmp-services",
        c"obs-outputs",
        c"obs-vst",
        c"obs-filters",
        c"obs-transitions",
        c"image-source",
        c"text-freetype2",
        c"vlc-video",
        c"linux-alsa",
        c"linux-v4l2",
        c"decklink",
        c"decklink-captions",
        c"decklink-output-ui",
    ] {
        leave_out(plugin.as_ptr());
    }
}

/// The Mac app is laid out like OBS's own, so OBS finds its plugins by itself. Pointing the bindings
/// there too would load them twice, and one of them crashes when that happens.
#[cfg(target_os = "macos")]
fn startup_paths(own_dir: &Path) -> Result<Option<StartupPaths>> {
    let exe = std::env::current_exe()?;
    let contents = exe.parent().and_then(Path::parent).unwrap_or(Path::new("/"));
    let data = contents.join("Frameworks/libobs.framework/Versions/A/Resources");
    if !data.is_dir() {
        return Ok(None); // not in an app, as while developing
    }
    let extra = own_dir.join("extra");
    std::fs::create_dir_all(&extra)?;
    Ok(Some(StartupPaths::new(obs_path(&data), obs_path(&extra), obs_path(&extra))))
}

/// On Windows OBS ships next to openclip, which is where the bindings look.
#[cfg(windows)]
fn startup_paths(_: &Path) -> Result<Option<StartupPaths>> {
    Ok(None)
}

impl Recorder for ObsRecorder {
    fn configure(&mut self, settings: &Settings, recordings_dir: &Path) {
        self.config.settings = settings.clone();
        self.config.recordings_dir = recordings_dir.to_owned();
    }
    fn start(&mut self) -> RecorderResult<()> {
        Ok(ObsRecorder::start(self)?)
    }
    fn rest(&mut self) -> RecorderResult<()> {
        Ok(ObsRecorder::rest(self)?)
    }
    fn wake(&mut self) -> RecorderResult<()> {
        Ok(ObsRecorder::wake(self)?)
    }
    fn stop(&mut self) -> RecorderResult<Option<PathBuf>> {
        Ok(ObsRecorder::stop(self)?)
    }
    fn save_clip(&mut self) -> RecorderResult<(PathBuf, Instant)> {
        Ok(ObsRecorder::save_clip(self)?)
    }
    fn start_session(&mut self) -> RecorderResult<()> {
        Ok(ObsRecorder::start_session(self)?)
    }
    fn stop_session(&mut self) -> RecorderResult<PathBuf> {
        Ok(ObsRecorder::stop_session(self)?)
    }
    fn is_healthy(&self) -> bool {
        ObsRecorder::is_healthy(self)
    }
    fn sees_picture(&self) -> bool {
        ObsRecorder::sees_picture(self)
    }
    fn missed_frames(&mut self) -> f32 {
        ObsRecorder::missed_frames(self)
    }
    fn game(&self) -> Option<String> {
        ObsRecorder::game(self)
    }
    fn encoder(&self) -> Option<String> {
        ObsRecorder::encoder(self).map(str::to_owned)
    }
    fn likely_encoder(&self) -> Option<String> {
        ObsRecorder::likely_encoder(self)
    }
    fn wayland_token(&self) -> Option<String> {
        ObsRecorder::wayland_token(self)
    }
    fn microphones(&self) -> RecorderResult<Vec<Microphone>> {
        Ok(ObsRecorder::microphones(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::{game_name, last_resort_last, missed, output_size, x264_threads, Frames};

    #[test]
    fn names_games_after_their_window() {
        let name = |title, program| game_name(title, program).unwrap_or_default();
        assert_eq!(name("Counter-Strike 2", "cs2.exe"), "Counter-Strike 2");
        assert_eq!(name("  ELDEN RING™ ", "eldenring.exe"), "ELDEN RING");
        assert_eq!(name("", "game/bin/hades2.exe"), "hades2");
        assert_eq!(name(&"x".repeat(90), "ffplay.exe"), "ffplay");
        assert_eq!(game_name("", ""), None);
    }

    #[test]
    fn counts_late_frames_since_the_last_look() {
        let at = |all, late| Frames { all, late };
        assert_eq!(missed(at(100, 5), at(200, 30)), 0.25);
        assert_eq!(missed(at(100, 5), at(100, 5)), 0.0);
        assert_eq!(missed(at(900, 90), at(60, 0)), 0.0); // counted anew
    }

    #[test]
    fn apples_slow_encoder_comes_after_x264() {
        const SLOW: &str = "com.apple.videotoolbox.videoencoder.h264";
        let card = "com.apple.videotoolbox.videoencoder.ave.avc";
        let order = |mut ids: Vec<&'static str>| {
            last_resort_last(&mut ids, |id| id);
            ids
        };
        assert_eq!(order(vec![card, SLOW, "obs_x264"]), [card, "obs_x264", SLOW]);
        assert_eq!(order(vec![SLOW]), [SLOW]);
        assert_eq!(order(vec!["h264_texture_amf", "obs_x264"]), ["h264_texture_amf", "obs_x264"]);
    }

    #[test]
    fn x264_takes_no_more_threads_than_it_needs() {
        assert_eq!(x264_threads((1920, 1080), 60, 16), Some(4));
        assert_eq!(x264_threads((1280, 720), 30, 4), Some(4));
        assert_eq!(x264_threads((3840, 2160), 60, 16), Some(8));
        assert_eq!(x264_threads((3840, 2160), 60, 4), Some(4));
        assert_eq!(x264_threads((1280, 720), 30, 2), None);
    }

    #[test]
    fn output_keeps_its_shape_and_never_grows() {
        assert_eq!(output_size((2560, 1440), Some(1080)), (1920, 1080));
        assert_eq!(output_size((3440, 1440), Some(1080)), (2580, 1080));
        assert_eq!(output_size((1366, 768), Some(720)), (1280, 720));
        assert_eq!(output_size((1280, 720), Some(1080)), (1280, 720));
        assert_eq!(output_size((1920, 1200), None), (1920, 1200));
    }
}
