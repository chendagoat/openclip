use crate::{
    capture::{self, Screen, Source, System, Value},
    Error, Result,
};
use libobs_wrapper::{
    capabilities::EncoderTypeInfo,
    context::ObsContext,
    data::{
        object::ObsObjectTrait,
        output::{ObsOutputRef, ObsOutputTrait, ObsReplayBufferOutputRef},
        video::{ObsVideoInfo, ObsVideoInfoBuilder},
        ObsData, ObsDataSetters,
    },
    encoders::{audio::ObsAudioEncoder, video::ObsVideoEncoder},
    enums::{ObsBoundsType, ObsLogLevel},
    graphics::Vec2,
    logger::ObsLogger,
    scenes::{ObsSceneRef, ObsTransformInfoBuilder, SceneItemTrait},
    sources::ObsSourceRef,
    utils::{ObsPath, OutputInfo, StartupInfo, StartupPaths},
};
use openclip_core::{
    controller::{Recorder, RecorderResult},
    settings::Settings,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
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
        let screen = Screen::main();
        let mut startup = StartupInfo::new()
            .set_video_info(video_info(&config.settings, &screen))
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
        Ok(Self { context, config, screen, scene, replay, session, running: None })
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
        std::fs::create_dir_all(&self.config.recordings_dir)?;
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

    /// Stops everything. Returns the session's file if one was recording.
    pub fn stop(&mut self) -> Result<Option<PathBuf>> {
        let session = if self.is_session_running() { Some(self.stop_session()?) } else { None };
        if self.running.take().is_some() {
            self.replay.stop()?;
            self.scene.clear()?; // lets go of the screen and the microphone
        }
        Ok(session)
    }

    /// Writes the last seconds of play to a file and returns it once it is complete.
    pub fn save_clip(&self) -> Result<PathBuf> {
        if self.running.is_none() {
            return Err(Error::NotRunning);
        }
        Ok(self.replay.save_buffer()?.into())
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
        self.session.stop()?;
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
            data.set_string("preset", "veryfast")?;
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

fn obs_path(path: &Path) -> ObsPath {
    ObsPath::new(&path.to_string_lossy())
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

/// Elsewhere OBS ships next to openclip, which is where the bindings look.
#[cfg(not(target_os = "linux"))]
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
    fn save_clip(&mut self) -> RecorderResult<PathBuf> {
        Ok(ObsRecorder::save_clip(self)?)
    }
    fn start_session(&mut self) -> RecorderResult<()> {
        Ok(ObsRecorder::start_session(self)?)
    }
    fn stop_session(&mut self) -> RecorderResult<PathBuf> {
        Ok(ObsRecorder::stop_session(self)?)
    }
    fn encoder(&self) -> Option<String> {
        ObsRecorder::encoder(self).map(str::to_owned)
    }
    fn wayland_token(&self) -> Option<String> {
        ObsRecorder::wayland_token(self)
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
