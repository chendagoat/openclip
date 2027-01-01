use crate::{store, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    /// Only the game in the foreground. Windows only; other systems record the screen.
    #[default]
    Game,
    Screen,
}

/// A microphone, by the system's own name for it. The readable one says which it was even while
/// it's unplugged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Microphone {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Where recordings go. `None` means the system's video folder.
    pub recordings_dir: Option<PathBuf>,
    pub buffer_seconds: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    /// Height of the video; `None` keeps the screen's own.
    pub output_height: Option<u32>,
    pub capture: CaptureMode,
    pub game_audio: bool,
    pub microphone: bool,
    /// `None` is whichever one the system uses.
    pub microphone_device: Option<Microphone>,
    pub clip_hotkey: String,
    pub session_hotkey: String,
    /// 0 means no limit.
    pub storage_limit_gb: u32,
    pub start_buffer_on_launch: bool,
    /// Ask GitHub now and then whether there is a newer openclip.
    pub check_updates: bool,
    /// Someone has turned the recorder on before. Until then it never starts by itself.
    pub started: bool,
    /// The tour has been shown, so it doesn't open by itself again.
    pub toured: bool,
    /// Save every kill in CS2. `None` until the player or openclip has decided.
    pub cs2_highlights: Option<bool>,
    /// The player knows that the recorder turns on together with CS2.
    pub cs2_told: bool,
    /// Shows that a report comes from the game and not from another program.
    pub cs2_secret: Option<String>,
    /// For highlights alone; `storage_limit_gb` is for everything else. 0 means no limit.
    pub highlight_limit_gb: u32,
    /// Lets Wayland reuse the screen picked last time instead of asking again.
    pub wayland_token: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recordings_dir: None,
            buffer_seconds: 30,
            fps: 60,
            bitrate_kbps: 20_000,
            output_height: None,
            capture: CaptureMode::Game,
            game_audio: true,
            microphone: false,
            microphone_device: None,
            clip_hotkey: "F8".into(),
            session_hotkey: "F9".into(),
            storage_limit_gb: 50,
            start_buffer_on_launch: true,
            check_updates: true,
            started: false,
            toured: false,
            cs2_highlights: None,
            cs2_told: false,
            cs2_secret: None,
            highlight_limit_gb: 10,
            wayland_token: None,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Result<Self> {
        Ok(store::load::<Self>(path)?.sanitized())
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        store::save(path, self)
    }

    /// These settings with only the fields in `changes` replaced.
    pub fn with(&self, changes: serde_json::Map<String, serde_json::Value>) -> Result<Self> {
        let mut all = serde_json::to_value(self)?;
        if let Some(all) = all.as_object_mut() {
            all.extend(changes);
        }
        Ok(serde_json::from_value(all)?)
    }

    /// Pulls every value into the range the recorder can work with.
    pub fn sanitized(mut self) -> Self {
        self.buffer_seconds = self.buffer_seconds.clamp(5, 600);
        self.fps = self.fps.clamp(15, 240);
        self.bitrate_kbps = self.bitrate_kbps.clamp(1_000, 150_000);
        // H.264 needs even dimensions.
        self.output_height = self.output_height.map(|h| h.clamp(360, 4320) & !1);
        self
    }

    /// Whether to record as soon as openclip opens.
    pub fn starts_by_itself(&self) -> bool {
        self.started && self.start_buffer_on_launch
    }

    pub fn storage_limit_bytes(&self) -> Option<u64> {
        bytes(self.storage_limit_gb)
    }

    pub fn highlight_limit_bytes(&self) -> Option<u64> {
        bytes(self.highlight_limit_gb)
    }
}

fn bytes(limit_gb: u32) -> Option<u64> {
    (limit_gb > 0).then(|| u64::from(limit_gb) * 1_000_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let s = Settings::load(&dir.path().join("settings.json")).unwrap();
        assert_eq!(s, Settings::default());
        assert_eq!((s.buffer_seconds, s.fps, s.storage_limit_gb), (30, 60, 50));
    }

    #[test]
    fn round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new/settings.json");
        let s = Settings { microphone: true, buffer_seconds: 90, ..Default::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);
    }

    #[test]
    fn older_file_without_newer_fields_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"buffer_seconds": 45, "from_the_future": 1}"#).unwrap();
        let s = Settings::load(&path).unwrap();
        assert_eq!((s.buffer_seconds, s.fps), (45, 60));
        assert_eq!((s.cs2_highlights, s.cs2_told, s.highlight_limit_gb), (None, false, 10));
    }

    #[test]
    fn damaged_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        let kept = std::fs::read_to_string(dir.path().join("settings.json.corrupt")).unwrap();
        assert_eq!(kept, "{not json");
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let s = Settings {
            buffer_seconds: 0,
            fps: 9999,
            bitrate_kbps: 1,
            output_height: Some(721),
            ..Default::default()
        }
        .sanitized();
        assert_eq!((s.buffer_seconds, s.fps, s.bitrate_kbps), (5, 240, 1_000));
        assert_eq!(s.output_height, Some(720));
    }

    #[test]
    fn nothing_records_by_itself_until_someone_starts_it() {
        let mut s = Settings::default();
        assert!(!s.starts_by_itself());
        s.started = true;
        assert!(s.starts_by_itself());
        s.start_buffer_on_launch = false;
        assert!(!s.starts_by_itself());
    }

    #[test]
    fn zero_means_no_storage_limit() {
        let mut s = Settings::default();
        assert_eq!(s.storage_limit_bytes(), Some(50_000_000_000));
        s.storage_limit_gb = 0;
        assert_eq!(s.storage_limit_bytes(), None);
        assert_eq!(s.highlight_limit_bytes(), Some(10_000_000_000));
        s.highlight_limit_gb = 0;
        assert_eq!(s.highlight_limit_bytes(), None);
    }
}
