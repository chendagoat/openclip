use crate::{cloud::Extension, cs2, games::Game, store, Result};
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
    /// Someone has chosen how the picture is recorded, or openclip has for a slow PC. Until then
    /// openclip may.
    pub picture_chosen: bool,
    /// Height of the video; `None` keeps the screen's own.
    pub output_height: Option<u32>,
    pub capture: CaptureMode,
    pub game_audio: bool,
    /// Leaves out every other program, such as music and voice chat. Needs [`CaptureMode::Game`].
    pub only_game_audio: bool,
    pub microphone: bool,
    /// `None` is whichever one the system uses.
    pub microphone_device: Option<Microphone>,
    pub clip_hotkey: String,
    pub session_hotkey: String,
    /// The limits were lost with a damaged or missing file, and the player hasn't said yet that the
    /// ones here are right. Until then they delete nothing. Written before the limits, so a file that
    /// was cut off after them still says so.
    pub limits_lost: bool,
    /// The player has said that [`Self::storage_limit_gb`] may delete the oldest. Without this it
    /// deletes nothing, so a yes that was lost is asked for again.
    pub storage_limit_deletes: bool,
    /// The same for [`Self::highlight_limit_gb`].
    pub highlight_limit_deletes: bool,
    /// The player has put off that question, so it doesn't come by itself again.
    pub storage_room_asked: bool,
    pub highlight_room_asked: bool,
    /// Say so when the drive that recordings go to is almost full.
    pub space_warning: bool,
    /// What has to be free on it for that not to happen.
    pub space_warning_gb: u32,
    /// The player has read that, and it hasn't had enough space since.
    pub space_warned: bool,
    /// 0 means no limit.
    pub storage_limit_gb: u32,
    /// What copies for Discord have to fit in: 20, which everyone can send since August 2026, or 10.
    /// It was called `discord_mb` while 10 was the default, which would otherwise stay in old files.
    pub discord_limit_mb: u32,
    pub start_buffer_on_launch: bool,
    /// Ask GitHub now and then whether there is a newer openclip.
    pub check_updates: bool,
    /// Someone has turned the recorder on before. Until then it never starts by itself.
    pub started: bool,
    /// The tour has been shown, so it doesn't open by itself again.
    pub toured: bool,
    /// Save every kill in CS2. `None` until the player or openclip has decided.
    pub cs2_highlights: Option<bool>,
    /// Which kills in CS2 are kept, and how much around them.
    pub cs2: cs2::Rules,
    /// The same for Geometry Dash, which stays `None` until the player has answered.
    pub geometry_dash_highlights: Option<bool>,
    /// The player knows that the recorder turns on together with CS2.
    pub cs2_told: bool,
    /// The player has seen what highlights look like, after the first game with some. Any game: the
    /// name is older than the others.
    pub cs2_shown: bool,
    /// Shows that a report comes from a game and not from another program. Any game.
    pub cs2_secret: Option<String>,
    /// For highlights alone; `storage_limit_gb` is for everything else. 0 means no limit.
    pub highlight_limit_gb: u32,
    /// Show on the screen that a clip was saved, while the window is out of sight.
    pub saved_popup: bool,
    /// Show on Discord that openclip is on, and for which game.
    pub discord_presence: bool,
    /// Which extension is on. What belongs to it is in `cloud.json`, and this is a second sign: as
    /// long as there is either, no limit deletes anything.
    pub extension: Option<Extension>,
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
            picture_chosen: false,
            capture: CaptureMode::Game,
            game_audio: true,
            only_game_audio: false,
            microphone: false,
            microphone_device: None,
            clip_hotkey: "F8".into(),
            session_hotkey: "F9".into(),
            limits_lost: false,
            storage_limit_deletes: false,
            highlight_limit_deletes: false,
            storage_room_asked: false,
            highlight_room_asked: false,
            space_warning: true,
            space_warning_gb: 10,
            space_warned: false,
            storage_limit_gb: 50,
            discord_limit_mb: 20,
            start_buffer_on_launch: true,
            check_updates: true,
            started: false,
            toured: false,
            cs2_highlights: None,
            cs2: cs2::Rules::default(),
            geometry_dash_highlights: None,
            cs2_told: false,
            cs2_shown: false,
            cs2_secret: None,
            highlight_limit_gb: 10,
            saved_popup: true,
            discord_presence: false,
            extension: None,
            wayland_token: None,
        }
    }
}

/// The settings that decide what is deleted.
const LIMITS: [&str; 2] = ["storage_limit_gb", "highlight_limit_gb"];

impl Settings {
    pub fn load(path: &Path) -> Result<Self> {
        Ok(store::load_or_recover(path, Self::recovered)?.sanitized())
    }

    /// What can be read of settings that can't be read as a whole, as when a newer openclip wrote
    /// them. One odd value must not reset the folder, the hotkeys and everything else.
    /// Of a file that was cut off, the fields before that place come back.
    fn recovered(text: &str) -> Self {
        let mut settings = Self::default();
        let whole = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(text);
        // A whole file without a limit is from an openclip that didn't have it yet.
        let mut lost =
            whole.is_err() && LIMITS.iter().any(|l| store::field::<u32>(text, l).is_none());
        let all = whole.unwrap_or_else(|_| {
            let known = serde_json::to_value(&settings).unwrap_or_default();
            let names = known.as_object().into_iter().flat_map(|all| all.keys());
            names.filter_map(|name| Some((name.clone(), store::field(text, name)?))).collect()
        });
        for (name, value) in all {
            match settings.with([(name.clone(), value)].into_iter().collect()) {
                Ok(with) => settings = with,
                Err(e) => {
                    log::warn!("the setting {name} goes back to its default: {e}");
                    lost |= LIMITS.contains(&name.as_str()) || name == "limits_lost";
                }
            }
        }
        if lost {
            settings.lose_limits();
        }
        settings
    }

    /// Nobody knows whether the limits are the player's own. What the player allowed was meant for
    /// other ones, or for other recordings.
    pub(crate) fn lose_limits(&mut self) {
        self.limits_lost = true;
        (self.storage_limit_deletes, self.highlight_limit_deletes) = (false, false);
        (self.storage_room_asked, self.highlight_room_asked) = (false, false);
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        store::save(path, self)
    }

    /// These settings with only the fields in `changes` replaced.
    pub fn with(&self, changes: serde_json::Map<String, serde_json::Value>) -> Result<Self> {
        let mut all = serde_json::to_value(self)?;
        if let Some(all) = all.as_object_mut() {
            for (name, new) in changes {
                match (all.get_mut(&name).and_then(|v| v.as_object_mut()), new) {
                    // So that two quick changes to different rules both count.
                    (Some(rules), serde_json::Value::Object(new)) if name == "cs2" => {
                        rules.extend(new)
                    }
                    (_, new) => drop(all.insert(name, new)),
                }
            }
        }
        Ok(serde_json::from_value(all)?)
    }

    /// How the picture is recorded.
    pub(crate) fn picture(&self) -> (Option<u32>, u32, u32) {
        (self.output_height, self.fps, self.bitrate_kbps)
    }

    /// The picture a slow computer can record next to a game. Never more than it was. The window's
    /// `lighter` does the same.
    pub(crate) fn lighten(&mut self) {
        self.output_height = Some(self.output_height.map_or(720, |h| h.min(720)));
        self.fps = self.fps.min(30);
        self.bitrate_kbps = self.bitrate_kbps.min(10_000);
        self.picture_chosen = true;
    }

    /// Pulls every value into the range the recorder can work with.
    pub fn sanitized(mut self) -> Self {
        self.buffer_seconds = self.buffer_seconds.clamp(5, 600);
        self.fps = self.fps.clamp(15, 240);
        self.bitrate_kbps = self.bitrate_kbps.clamp(1_000, 150_000);
        self.discord_limit_mb = if self.discord_limit_mb > 10 { 20 } else { 10 };
        self.space_warning_gb = self.space_warning_gb.clamp(1, 1_000);
        self.cs2 = self.cs2.sanitized();
        // H.264 needs even dimensions.
        self.output_height = self.output_height.map(|h| h.clamp(360, 4320) & !1);
        self
    }

    /// Whether highlights of a game are on. `None` if nobody has decided.
    pub fn highlights(&self, game: Game) -> Option<bool> {
        match game {
            Game::Cs2 => self.cs2_highlights,
            Game::GeometryDash => self.geometry_dash_highlights,
        }
    }

    /// Whether to record as soon as openclip opens.
    pub fn starts_by_itself(&self) -> bool {
        self.started && self.start_buffer_on_launch
    }

    /// About what one clip takes, sound included.
    pub fn clip_bytes(&self) -> u64 {
        u64::from(self.buffer_seconds) * self.bytes_per_second()
    }

    pub(crate) fn bytes_per_second(&self) -> u64 {
        (u64::from(self.bitrate_kbps) + 600) * 125
    }

    /// With less than this left on the drive, recording is about to end.
    pub(crate) fn last_space(&self) -> u64 {
        (2 * self.clip_bytes()).max(1_000_000_000)
    }

    /// How much has to be free for the drive not to count as almost full. More once it does, so that
    /// a drive around the line doesn't go back and forth.
    pub(crate) fn enough_space(&self, was_low: bool) -> u64 {
        let line = u64::from(self.space_warning_gb) * 1_000_000_000;
        if was_low {
            line + line / 5
        } else {
            line
        }
    }

    /// A little under what Discord allows, so it fits whichever way the megabytes are counted.
    pub fn discord_bytes(&self) -> u64 {
        u64::from(self.discord_limit_mb) * 980_000
    }

    pub fn storage_limit_bytes(&self) -> Option<u64> {
        bytes(self.storage_limit_gb)
    }

    pub fn highlight_limit_bytes(&self) -> Option<u64> {
        bytes(self.highlight_limit_gb)
    }
}

pub(crate) fn bytes(limit_gb: u32) -> Option<u64> {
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
        // What 0.2.0 knows stays, and what came after it waits for an answer.
        std::fs::write(&path, r#"{"cs2_highlights": true, "cs2_told": true}"#).unwrap();
        let s = Settings::load(&path).unwrap();
        assert_eq!((s.cs2_highlights, s.cs2_told), (Some(true), true));
        assert_eq!((s.geometry_dash_highlights, s.discord_presence), (None, false));
        assert!(s.saved_popup);
    }

    #[test]
    fn damaged_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{not json").unwrap();
        let lost = Settings { limits_lost: true, ..Default::default() };
        assert_eq!(Settings::load(&path).unwrap(), lost);
        let kept = std::fs::read_to_string(dir.path().join("settings.json.corrupt")).unwrap();
        assert_eq!(kept, "{not json");
    }

    #[test]
    fn one_odd_value_leaves_the_others_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let text = r#"{"capture": "window", "bitrate_kbps": 40000, "fps": "fast", "clip_hotkey": "F6",
            "recordings_dir": "E:/clips", "toured": true}"#;
        std::fs::write(&path, text).unwrap();
        let s = Settings::load(&path).unwrap();
        assert_eq!((s.capture, s.fps), (CaptureMode::Game, 60));
        assert_eq!((s.bitrate_kbps, s.clip_hotkey.as_str(), s.toured), (40_000, "F6", true));
        assert_eq!(s.recordings_dir, Some("E:/clips".into()));
        assert!(!s.limits_lost, "nothing is wrong with the limits");
        let kept = std::fs::read_to_string(dir.path().join("settings.json.corrupt")).unwrap();
        assert_eq!(kept, text);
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
    fn copies_for_discord_fit_in_20_mb_unless_someone_chose_10() {
        let of = |discord_limit_mb| Settings { discord_limit_mb, ..Default::default() }.sanitized();
        assert_eq!([10, 20, 25].map(|mb| of(mb).discord_limit_mb), [10, 20, 20]);
        assert!(of(25).discord_bytes() < 20_000_000);
        // What an older openclip wrote was its default, and not a choice.
        let old: Settings = serde_json::from_str(r#"{"discord_mb": 10}"#).unwrap();
        assert_eq!(old.discord_limit_mb, 20);
    }

    #[test]
    fn one_rule_for_cs2_can_be_odd_without_losing_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let text = r#"{"cs2": {"kills": 99, "before": 10}, "clip_hotkey": "F6"}"#;
        std::fs::write(&path, text).unwrap();
        let s = Settings::load(&path).unwrap();
        assert_eq!((s.cs2.kills, s.cs2.before, s.cs2.after), (5, 10, 4));
        assert_eq!((s.cs2.deathmatch, s.clip_hotkey.as_str()), (cs2::Deathmatch::Ask, "F6"));
    }

    #[test]
    fn lightening_never_adds_work() {
        let mut s = Settings::default();
        s.lighten();
        assert_eq!(s.picture(), (Some(720), 30, 10_000));
        let low = Settings { output_height: Some(480), fps: 24, bitrate_kbps: 4_000, ..s };
        let mut same = low.clone();
        same.lighten();
        assert_eq!(same.picture(), low.picture());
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
