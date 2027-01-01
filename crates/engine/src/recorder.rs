use crate::{
    capture::{self, Screen, Source, System, Value},
    Error, Result,
};
use libobs_wrapper::{
    capabilities::{EncoderTypeInfo, ListValue, PropertyKind},
    context::ObsContext,
    data::{
        audio::ObsAudioInfo,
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
    sources::ObsSourceRef,
    utils::{ObsPath, OutputInfo, StartupInfo, StartupPaths},
};
use openclip_core::{
    controller::{Recorder, RecorderResult},
    settings::{Microphone, Settings},
};
use std::{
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
    last_clip: Option<Instant>,
}

struct Running {
    session: Option<PathBuf>,
    video: Arc<ObsVideoEncoder>,
    audio: Arc<ObsAudioEncoder>,
    encoder: String,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    picture: ObsSourceRef,
}

impl ObsRecorder {
    pub fn new(config: RecorderConfig) -> Result<Self> {
        std::fs::create_dir_all(&config.plugin_config_dir)?;
        let mut startup = StartupInfo::new()
            .set_video_info(idle_video())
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
        let scene = context.scene("openclip", Some(0))?;
        let data = context.data()?;
        let replay =
            context.replay_buffer(OutputInfo::new("replay_buffer", "replay", Some(data), None))?;
        let data = context.data()?;
        let session =
            context.output(OutputInfo::new("ffmpeg_muxer", "session", Some(data), None))?;
        let screen = Screen::main();
        Ok(Self { context, config, screen, scene, replay, session, running: None, last_clip: None })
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

    /// Starts keeping the last seconds of play.
    pub fn start(&mut self) -> Result<()> {
        if self.running.is_some() {
            return Ok(());
        }
        let result = self.start_running();
        if result.is_err() {
            self.rest();
        }
        result
    }

    fn start_running(&mut self) -> Result<()> {
        std::fs::create_dir_all(&self.config.recordings_dir)?;
        self.screen = Screen::main(); // it may have changed since last time
        self.context.reset_video(video_info(&self.config.settings, &self.screen))?;
        let picture = self.build_scene()?;

        let capabilities = self.context.capabilities()?;
        let audio_type = capabilities
            .select_audio_encoder()
            .codec("aac")
            .best_available()
            .ok_or(Error::MissingPlugin("AAC audio"))?;
        let mut audio_settings = audio_type.default_settings_mut()?;
        audio_settings.set_int("bitrate", AUDIO_KBPS)?;
        let audio =
            self.context.create_audio_encoder(audio_type, "audio", Some(audio_settings), 0)?;

        // An encoder can be listed and still not work (an old driver, no free hardware session),
        // so the only real test is to start with it.
        let mut failures = Vec::new();
        for encoder in capabilities.select_video_encoder().codec("h264").prefer_hardware().matches()
        {
            match self.try_encoder(encoder, &audio) {
                Ok(video) => {
                    log::info!("recording with {}", encoder.id());
                    self.running = Some(Running {
                        session: None,
                        video,
                        audio,
                        encoder: encoder.id().to_owned(),
                        picture,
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
            self.rest();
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

    /// Lets go of the screen and the microphone. OBS can't stop drawing altogether, so it draws
    /// next to nothing until the next start.
    fn rest(&mut self) {
        if let Err(e) = self.scene.clear() {
            log::warn!("could not let go of the screen: {e}");
        }
        if let Err(e) = self.context.reset_video(idle_video()) {
            log::warn!("OBS keeps drawing at full speed: {e}");
        }
    }

    /// Writes the last seconds of play to a file. Returns it once it is complete, and the moment
    /// it was asked for, which is where the recording in it ends.
    pub fn save_clip(&mut self) -> Result<(PathBuf, Instant)> {
        if self.running.is_none() {
            return Err(Error::NotRunning);
        }
        // Clips are named by the second, and a second one with the same name replaces the first.
        if let Some(last) = self.last_clip {
            std::thread::sleep(Duration::from_millis(1_050).saturating_sub(last.elapsed()));
        }
        let asked = Instant::now();
        self.last_clip = Some(asked);
        Ok((self.replay.save_buffer()?.into(), asked))
    }

    pub fn start_session(&mut self) -> Result<()> {
        let running = self.running.as_mut().ok_or(Error::NotRunning)?;
        if running.session.is_some() {
            return Err(Error::SessionRunning);
        }
        let name = chrono::Local::now().format("Session %Y-%m-%d %H-%M-%S.mp4").to_string();
        let path = self.config.recordings_dir.join(name);
        let mut data = self.context.data()?;
        data.set_string("path", obs_path(&path).build())?;
        // Survives a crash or power cut: the file is playable up to that moment.
        data.set_string("muxer_settings", "movflags=frag_keyframe+empty_moov+delay_moov")?;
        self.session.update_settings(data)?;
        self.session.set_video_encoder(running.video.clone())?;
        self.session.set_audio_encoder(running.audio.clone(), 0)?;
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
        Ok(self.scene.add_discovered_source(&kind, source.name, Some(data))?)
    }

    fn try_encoder(
        &self,
        encoder: &EncoderTypeInfo,
        audio: &Arc<ObsAudioEncoder>,
    ) -> Result<Arc<ObsVideoEncoder>> {
        let s = &self.config.settings;
        let mut data = encoder.default_settings_mut()?;
        data.set_string("rate_control", "CBR")?;
        data.set_int("bitrate", i64::from(s.bitrate_kbps))?;
        // Trims can only start on a keyframe, so have one every second.
        data.set_int("keyint_sec", 1)?;
        if encoder.id() == "obs_x264" {
            // Looks the same as OBS's usual "veryfast" at these bitrates, for about half the work.
            data.set_string("preset", "superfast")?;
        } else if encoder.id().contains("nvenc") {
            // These polish low bitrates by using the parts of the graphics card that games need.
            data.set_string("multipass", "disabled")?;
            data.set_bool("adaptive_quantization", false)?;
            data.set_bool("lookahead", false)?;
        } else if encoder.id().contains("amf") {
            // OBS's usual "quality" keeps the encoder of an AMD card busy most of the time.
            data.set_string("preset", "speed")?;
        }
        let video = self.context.create_video_encoder(encoder, "video", Some(data))?;
        self.replay.update_settings(self.replay_settings()?)?;
        self.replay.set_video_encoder(video.clone())?;
        self.replay.set_audio_encoder(audio.clone(), 0)?;
        self.replay.start()?;
        Ok(video)
    }

    fn replay_settings(&self) -> Result<ObsData> {
        let s = &self.config.settings;
        let seconds = i64::from(s.buffer_seconds);
        let megabytes = seconds * (i64::from(s.bitrate_kbps) + AUDIO_KBPS) / 8 / 1000;
        let mut data = self.context.data()?;
        data.set_int("max_time_sec", seconds)?;
        // Room to spare, so time and not size decides how long clips are.
        data.set_int("max_size_mb", megabytes * 2 + 64)?;
        data.set_string("directory", obs_path(&self.config.recordings_dir).build())?;
        data.set_string("format", "Clip %CCYY-%MM-%DD %hh-%mm-%ss")?;
        data.set_string("extension", "mp4")?;
        // No faststart: it reads the file back while OBS is still writing it, which garbles clips.
        data.set_string("muxer_settings", "")?;
        data.set_bool("allow_spaces", true)?;
        Ok(data)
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

/// The least that OBS will draw, for while the recorder is off.
fn idle_video() -> ObsVideoInfo {
    ObsVideoInfoBuilder::new()
        .fps_num(1)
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
    fn encoder(&self) -> Option<String> {
        ObsRecorder::encoder(self).map(str::to_owned)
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
    use super::output_size;

    #[test]
    fn output_keeps_its_shape_and_never_grows() {
        assert_eq!(output_size((2560, 1440), Some(1080)), (1920, 1080));
        assert_eq!(output_size((3440, 1440), Some(1080)), (2580, 1080));
        assert_eq!(output_size((1366, 768), Some(720)), (1280, 720));
        assert_eq!(output_size((1280, 720), Some(1080)), (1280, 720));
        assert_eq!(output_size((1920, 1200), None), (1920, 1200));
    }
}
