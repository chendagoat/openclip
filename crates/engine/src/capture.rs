//! Which OBS sources record the picture and the sound on each system.

use openclip_core::settings::{CaptureMode, Settings};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    Str(String),
    Bool(bool),
    Int(i64),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Source {
    pub id: &'static str,
    pub name: &'static str,
    pub settings: Vec<(&'static str, Value)>,
}

impl Source {
    fn new(id: &'static str, name: &'static str) -> Self {
        Self { id, name, settings: Vec::new() }
    }

    fn set(mut self, key: &'static str, value: Value) -> Self {
        self.settings.push((key, value));
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // each system uses one or two of these
pub(crate) enum System {
    Windows,
    MacOs,
    X11,
    Wayland,
}

impl System {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
            Self::Wayland
        } else {
            Self::X11
        }
    }
}

/// The main display, in real pixels.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Screen {
    pub width: u32,
    pub height: u32,
    /// Its place in the system's list of displays, and what the system calls it (on the Mac, its
    /// UUID).
    pub index: i64,
    pub name: String,
}

impl Screen {
    pub fn main() -> Self {
        let displays = display_info::DisplayInfo::all().unwrap_or_else(|e| {
            log::warn!("could not list displays: {e}");
            Vec::new()
        });
        let index = displays.iter().position(|d| d.is_primary).unwrap_or(0);
        let Some(d) = displays.get(index) else {
            return Self { width: 1920, height: 1080, index: 0, name: String::new() };
        };
        // Windows reports real pixels, the others report them divided by the scale.
        let scale = if cfg!(windows) { 1.0 } else { d.scale_factor.max(1.0) };
        // H.264 needs even dimensions.
        let pixels = |n: u32| ((n as f32 * scale).round() as u32).max(2) & !1;
        Self {
            width: pixels(d.width),
            height: pixels(d.height),
            index: index as i64,
            #[cfg(not(target_os = "macos"))]
            name: d.name.clone(),
            #[cfg(target_os = "macos")]
            name: mac::display_uuid(d.id).unwrap_or_default(),
        }
    }
}

/// OBS on the Mac knows displays by an id that the usual libraries don't offer.
#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{c_char, c_void, CStr};

    #[link(name = "ColorSync", kind = "framework")]
    unsafe extern "C" {
        fn CGDisplayCreateUUIDFromDisplayID(display: u32) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFUUIDCreateString(allocator: *const c_void, uuid: *const c_void) -> *const c_void;
        fn CFStringGetCString(
            string: *const c_void,
            buffer: *mut c_char,
            size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(object: *const c_void);
    }
    const UTF8: u32 = 0x0800_0100;

    pub fn display_uuid(display: u32) -> Option<String> {
        // SAFETY: documented calls. Both objects are checked, used and released once, and the
        // buffer is bigger than the 36 letters of a UUID.
        unsafe {
            let uuid = CGDisplayCreateUUIDFromDisplayID(display);
            if uuid.is_null() {
                return None;
            }
            let string = CFUUIDCreateString(std::ptr::null(), uuid);
            CFRelease(uuid);
            if string.is_null() {
                return None;
            }
            let mut buffer = [0 as c_char; 64];
            let ok = CFStringGetCString(string, buffer.as_mut_ptr(), 64, UTF8) != 0;
            CFRelease(string);
            ok.then(|| CStr::from_ptr(buffer.as_ptr()).to_string_lossy().into_owned())
        }
    }
}

/// The OBS source that records a microphone.
pub(crate) fn microphone_id(system: System) -> &'static str {
    match system {
        System::Windows => "wasapi_input_capture",
        System::X11 | System::Wayland => "pulse_input_capture",
        System::MacOs => "coreaudio_input_capture",
    }
}

const WAYLAND_SOURCE: &str = "pipewire-screen-capture-source";

pub(crate) fn video(system: System, settings: &Settings, screen: &Screen) -> Source {
    match (system, settings.capture) {
        (System::Windows, CaptureMode::Game) => Source::new("game_capture", "Game")
            .set("capture_mode", Value::Str("any_fullscreen".into()))
            // A game at 240 frames a second doesn't have to hand over the ones nobody records.
            .set("limit_framerate", Value::Bool(true))
            .set("capture_cursor", Value::Bool(true)),
        (System::Windows, CaptureMode::Screen) => Source::new("monitor_capture", "Screen")
            .set("monitor_id", Value::Str(screen.name.clone())),
        (System::MacOs, _) => {
            // Without a screen to record, or with OBS's own guess at one, clips come out black.
            Source::new("screen_capture", "Screen")
                .set("display_uuid", Value::Str(screen.name.clone()))
                .set("show_cursor", Value::Bool(true))
        }
        (System::X11, _) => Source::new("xshm_input", "Screen")
            .set("screen", Value::Int(screen.index))
            .set("show_cursor", Value::Bool(true)),
        (System::Wayland, _) => {
            let source = Source::new(WAYLAND_SOURCE, "Screen").set("ShowCursor", Value::Bool(true));
            match &settings.wayland_token {
                Some(token) => source.set("RestoreToken", Value::Str(token.clone())),
                None => source,
            }
        }
    }
}

pub(crate) fn audio(system: System, settings: &Settings) -> Vec<Source> {
    let default = |s: Source| s.set("device_id", Value::Str("default".into()));
    let mut sources = Vec::new();
    if settings.game_audio {
        match system {
            System::Windows => {
                sources.push(default(Source::new("wasapi_output_capture", "Game audio")))
            }
            System::X11 | System::Wayland => {
                sources.push(default(Source::new("pulse_output_capture", "Game audio")))
            }
            // The macOS screen source carries the computer's sound itself.
            System::MacOs => {}
        }
    }
    if settings.microphone {
        let source = Source::new(microphone_id(system), "Microphone");
        sources.push(match &settings.microphone_device {
            Some(device) => source.set("device_id", Value::Str(device.id.clone())),
            None => default(source),
        });
    }
    sources
}

#[cfg(test)]
mod tests {
    use super::*;
    use openclip_core::settings::Microphone;

    fn screen() -> Screen {
        Screen { width: 1920, height: 1080, index: 1, name: r"\\.\DISPLAY2".into() }
    }

    #[test]
    fn only_windows_tells_game_and_screen_apart() {
        let main = self::screen();
        let game = Settings::default();
        let screen = Settings { capture: CaptureMode::Screen, ..game.clone() };
        assert_eq!(video(System::Windows, &game, &main).id, "game_capture");
        assert_eq!(video(System::Windows, &screen, &main).id, "monitor_capture");
        for system in [System::MacOs, System::X11, System::Wayland] {
            assert_eq!(video(system, &game, &main), video(system, &screen, &main));
        }
    }

    #[test]
    fn microphone_is_only_recorded_when_asked_for() {
        let off = Settings::default();
        let on = Settings { microphone: true, ..off.clone() };
        for system in [System::Windows, System::MacOs, System::X11, System::Wayland] {
            let has_mic = |s| audio(system, s).iter().any(|a| a.name == "Microphone");
            assert!(!has_mic(&off));
            assert!(has_mic(&on));
        }
    }

    #[test]
    fn records_the_chosen_microphone() {
        let device = |s: &Settings| audio(System::Windows, s).pop().unwrap().settings;
        let mut s = Settings { microphone: true, ..Default::default() };
        assert_eq!(device(&s), [("device_id", Value::Str("default".into()))]);
        s.microphone_device = Some(Microphone { id: "{yeti}".into(), name: "Yeti".into() });
        assert_eq!(device(&s), [("device_id", Value::Str("{yeti}".into()))]);
    }

    #[test]
    fn wayland_reuses_the_last_picked_screen() {
        let s = Settings { wayland_token: Some("abc".into()), ..Default::default() };
        let source = video(System::Wayland, &s, &screen());
        assert!(source.settings.contains(&("RestoreToken", Value::Str("abc".into()))));
    }
}
