//! Says that a clip was saved, for a player who can't see the window because of a game.
//!
//! On Windows it's a small picture in the corner of the screen. It makes no sound, lets every click
//! through, never takes the keyboard, and isn't in recordings. Elsewhere the desktop shows it its
//! own way.

use openclip_core::library::{Kind, Recording};
use std::time::Duration;

/// The two lines it says.
#[derive(Debug, PartialEq)]
struct Words {
    title: &'static str,
    note: String,
}

/// Returns at once. `blind` is whether the picture may be black.
pub fn show(recording: &Recording, blind: bool) {
    show_words(words(recording, blind));
}

/// The same for a session that began, with what [`room`] says.
pub fn show_started(room: String) {
    show_words(Words { title: "Session started", note: room });
}

/// For how long a session can run.
pub fn room(time: Option<Duration>) -> String {
    let Some(time) = time else { return "It runs until you end it".into() };
    let minutes = time.as_secs() / 60;
    let about =
        |n: u64, unit| format!("Room for about {n} {unit}{}", if n == 1 { "" } else { "s" });
    match minutes {
        0 => "There is almost no space left".into(),
        1..60 => about(minutes, "minute"),
        60..1440 => about(minutes / 60, "hour"),
        _ => "Room for more than a day".into(),
    }
}

fn show_words(words: Words) {
    std::thread::spawn(move || {
        if let Err(e) = on_screen(&words) {
            log::warn!("could not show that it was saved: {e}");
        }
    });
}

/// Whether the player is looking at the window.
pub fn is_in_front(window: &tauri::WebviewWindow) -> bool {
    // The page in it has the keyboard, which Tauri may take for the window not having it.
    #[cfg(windows)]
    return window.hwnd().is_ok_and(|hwnd| windows::in_front() == hwnd.0);
    #[cfg(not(windows))]
    window.is_focused().unwrap_or(false)
}

fn words(recording: &Recording, blind: bool) -> Words {
    let title = match recording.kind {
        Kind::Clip => "Clip saved",
        Kind::Session => "Session saved",
    };
    let seconds = (recording.duration_ms + 500) / 1000;
    let note = if blind && recording.kind == Kind::Clip {
        "It may be black".into()
    } else if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    };
    Words { title, note }
}

#[cfg(windows)]
use windows::on_screen;

#[cfg(not(windows))]
fn on_screen(words: &Words) -> Result<(), String> {
    let mut command;
    if cfg!(target_os = "macos") {
        command = std::process::Command::new("/usr/bin/osascript");
        // Both are openclip's own words, without quotes in them. Without a sound name it's silent.
        let script =
            format!("display notification \"{}\" with title \"{}\"", words.note, words.title);
        command.args(["-e", &script]);
    } else {
        command = std::process::Command::new("notify-send");
        command.args(["--app-name=openclip", "--expire-time=3000"]);
        command.args(["--hint=boolean:suppress-sound:true", "--hint=boolean:transient:true"]);
        command.args([words.title, &words.note]);
    }
    let status = command.status().map_err(|e| e.to_string())?;
    status.success().then_some(()).ok_or_else(|| status.to_string())
}

#[cfg(windows)]
mod windows {
    use super::Words;
    use std::{
        ffi::c_void,
        io, ptr,
        sync::{
            atomic::{AtomicU32, Ordering::SeqCst},
            Once,
        },
        thread::sleep,
        time::{Duration, Instant},
    };
    use windows_sys::{
        core::w,
        Win32::{
            Foundation::{HWND, POINT, RECT, SIZE},
            Graphics::Gdi::*,
            System::LibraryLoader::GetModuleHandleW,
            UI::{HiDpi::*, WindowsAndMessaging::*},
        },
    };

    const FADE_IN: Duration = Duration::from_millis(160);
    const STAY: Duration = Duration::from_millis(2400);
    const FADE_OUT: Duration = Duration::from_millis(320);

    /// Colors of the window, as red, green and blue.
    const GROUND: [u8; 3] = [0x29, 0x27, 0x25];
    const EDGE: [u8; 3] = [0x3b, 0x38, 0x35];
    const TEXT: [u8; 3] = [0xed, 0xea, 0xe4];
    const MUTED: [u8; 3] = [0x9e, 0x9a, 0x93];
    const AMBER: [u8; 3] = [0xe5, 0xa9, 0x3c];

    /// Counts them, so that a new one takes the place of the last.
    static LATEST: AtomicU32 = AtomicU32::new(0);

    /// A picture that `UpdateLayeredWindow` takes: see-through corners, and colors that are already
    /// multiplied by how solid they are.
    pub struct Picture {
        dc: HDC,
        bitmap: HBITMAP,
        pixels: *mut u32,
        pub width: i32,
        pub height: i32,
    }

    impl Drop for Picture {
        fn drop(&mut self) {
            // SAFETY: both were made in `new`, and the bitmap's own context goes first.
            unsafe {
                DeleteDC(self.dc);
                DeleteObject(self.bitmap);
            }
        }
    }

    impl Picture {
        /// An empty one.
        fn new(width: i32, height: i32) -> io::Result<Self> {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height, // the first row is the top one
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels: *mut c_void = ptr::null_mut();
            // SAFETY: `info` describes the bitmap, and `pixels` receives where it is.
            unsafe {
                let dc = CreateCompatibleDC(ptr::null_mut());
                let bitmap =
                    CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, ptr::null_mut(), 0);
                if bitmap.is_null() {
                    let error = io::Error::last_os_error();
                    DeleteDC(dc);
                    return Err(error);
                }
                SelectObject(dc, bitmap);
                Ok(Self { dc, bitmap, pixels: pixels.cast(), width, height })
            }
        }

        pub fn pixels(&mut self) -> &mut [u32] {
            // SAFETY: the bitmap has this many pixels of 32 bits, and lives as long as `self`.
            unsafe {
                GdiFlush();
                std::slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize)
            }
        }

        /// Writes a line with its top left at `x` and `y`, and returns how wide it is.
        fn write(&self, line: &Line, at: Option<(i32, i32)>, scale: f32) -> i32 {
            let text: Vec<u16> = line.text.encode_utf16().collect();
            let mut size = SIZE::default();
            // SAFETY: the texts outlive the calls, and the font is let go of after its last use.
            unsafe {
                let font = CreateFontW(
                    -(line.size * scale).round() as i32,
                    0,
                    0,
                    0,
                    line.weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    OUT_DEFAULT_PRECIS as u32,
                    CLIP_DEFAULT_PRECIS as u32,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    line.font,
                );
                let before = SelectObject(self.dc, font);
                SetBkMode(self.dc, TRANSPARENT as i32);
                let [r, g, b] = line.color.map(u32::from);
                SetTextColor(self.dc, b << 16 | g << 8 | r);
                GetTextExtentPoint32W(self.dc, text.as_ptr(), text.len() as i32, &mut size);
                if let Some((x, y)) = at {
                    TextOutW(self.dc, x, y - size.cy / 2, text.as_ptr(), text.len() as i32);
                }
                SelectObject(self.dc, before);
                DeleteObject(font);
            }
            size.cx
        }
    }

    struct Line<'a> {
        text: &'a str,
        font: *const u16,
        size: f32,
        weight: i32,
        color: [u8; 3],
    }

    /// Draws it. `scale` is 1 on a screen of 96 dots per inch.
    pub fn draw(words: &Words, scale: f32) -> io::Result<Picture> {
        let px = |at: f32| (at * scale).round() as i32;
        let check = Line {
            text: "\u{e73e}",
            font: w!("Segoe MDL2 Assets"),
            size: 15.0,
            weight: 400,
            color: AMBER,
        };
        let title =
            Line { text: words.title, font: w!("Segoe UI"), size: 14.0, weight: 600, color: TEXT };
        let note =
            Line { text: &words.note, font: w!("Segoe UI"), size: 12.0, weight: 400, color: MUTED };
        let ruler = Picture::new(1, 1)?;
        let wide = ruler.write(&title, None, scale).max(ruler.write(&note, None, scale));
        let mut picture = Picture::new(px(42.0) + wide + px(18.0), px(54.0))?;

        let solid = |[r, g, b]: [u8; 3]| u32::from_be_bytes([0, r, g, b]);
        picture.pixels().fill(solid(GROUND));
        picture.write(&check, Some((px(15.0), px(27.0))), scale);
        picture.write(&title, Some((px(42.0), px(19.0))), scale);
        picture.write(&note, Some((px(42.0), px(36.0))), scale);

        let (width, height, radius) = (picture.width as f32, picture.height as f32, 10.0 * scale);
        let columns = picture.width;
        for (i, pixel) in picture.pixels().iter_mut().enumerate() {
            let (x, y) = ((i as i32 % columns) as f32 + 0.5, (i as i32 / columns) as f32 + 0.5);
            // How far inside the rounded edge the middle of this pixel is.
            let out = |at: f32, length: f32| (radius - at).max(at - (length - radius));
            let (dx, dy) = (out(x, width), out(y, height));
            let inside = radius - (dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0));
            let (cover, edge) = (
                (inside + 0.5).clamp(0.0, 1.0),
                1.0 - (inside - scale.round() + 0.5).clamp(0.0, 1.0),
            );
            let [_, r, g, b] = pixel.to_be_bytes();
            let mix = |drawn: u8, line: u8| {
                ((f32::from(drawn) * (1.0 - edge) + f32::from(line) * edge) * cover).round() as u8
            };
            *pixel = u32::from_be_bytes([
                (cover * 255.0).round() as u8,
                mix(r, EDGE[0]),
                mix(g, EDGE[1]),
                mix(b, EDGE[2]),
            ]);
        }
        Ok(picture)
    }

    /// Shows it for about three seconds, and returns once it's gone.
    pub fn on_screen(words: &Words) -> Result<(), String> {
        let mine = LATEST.fetch_add(1, SeqCst) + 1;
        let (corner, scale) = corner();
        let picture = draw(words, scale).map_err(|e| e.to_string())?;
        let gap = (20.0 * scale).round() as i32;
        let at = POINT { x: corner.x - picture.width - gap, y: corner.y - picture.height - gap };
        let window = open().map_err(|e| e.to_string())?;
        let shown = play(window, &picture, at, mine);
        // SAFETY: it was opened on this thread.
        unsafe { DestroyWindow(window) };
        shown.map_err(|e| e.to_string())
    }

    pub fn in_front() -> HWND {
        // SAFETY: takes nothing, and only gives a handle to compare.
        unsafe { GetForegroundWindow() }
    }

    /// The bottom right of the screen that is being played on, above the taskbar.
    fn corner() -> (POINT, f32) {
        let mut info =
            MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut same) = (96, 96);
        // SAFETY: documented calls that write into the values they're given.
        unsafe {
            let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            GetMonitorInfoW(monitor, &mut info);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        }
        let RECT { right, bottom, .. } = info.rcWork;
        (POINT { x: right, y: bottom }, dpi as f32 / 96.0)
    }

    fn open() -> io::Result<HWND> {
        static CLASS: Once = Once::new();
        const NAME: *const u16 = w!("openclip saved");
        // SAFETY: the class is registered before it's used, and its procedure is the system's own.
        unsafe {
            let program = GetModuleHandleW(ptr::null());
            CLASS.call_once(|| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(DefWindowProcW),
                    hInstance: program,
                    lpszClassName: NAME,
                    ..Default::default()
                });
            });
            let window = CreateWindowExW(
                // Over the game, but clicks go through it, and it's never the active window.
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW,
                NAME,
                w!("openclip"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                program,
                ptr::null(),
            );
            if window.is_null() {
                return Err(io::Error::last_os_error());
            }
            // So that it isn't in the next clip. Windows 10 knows this from version 2004 on.
            if SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE) == 0 {
                log::info!("the note may be in recordings: {}", io::Error::last_os_error());
            }
            Ok(window)
        }
    }

    /// Fades it in and out, unless a newer one wants its place.
    fn play(window: HWND, picture: &Picture, at: POINT, mine: u32) -> io::Result<()> {
        let began = Instant::now();
        let mut shown = None;
        loop {
            let time = began.elapsed();
            if time >= FADE_IN + STAY + FADE_OUT || LATEST.load(SeqCst) != mine {
                return Ok(());
            }
            let solid = (time.as_secs_f32() / FADE_IN.as_secs_f32())
                .min((FADE_IN + STAY + FADE_OUT - time).as_secs_f32() / FADE_OUT.as_secs_f32())
                .min(1.0);
            let solid = (solid * 255.0) as u8;
            if shown != Some(solid) {
                place(window, picture, at, solid)?;
            }
            if shown.is_none() {
                // SAFETY: shows the window without making it the active one.
                unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
            }
            shown = Some(solid);
            let mut message = MSG::default();
            // SAFETY: the system expects every window to take its messages.
            unsafe {
                while PeekMessageW(&mut message, window, 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
            }
            sleep(Duration::from_millis(if solid == 255 { 50 } else { 15 }));
        }
    }

    fn place(window: HWND, picture: &Picture, at: POINT, solid: u8) -> io::Result<()> {
        let size = SIZE { cx: picture.width, cy: picture.height };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: solid,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: everything it points to outlives the call.
        let ok = unsafe {
            UpdateLayeredWindow(
                window,
                ptr::null_mut(),
                &at,
                &size,
                picture.dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recording(kind: Kind, duration_ms: u64) -> Recording {
        serde_json::from_value(serde_json::json!({
            "id": 1, "title": "One", "kind": kind, "created_at": "2027-01-01T12:00:00Z",
            "duration_ms": duration_ms, "size_bytes": 1, "path": "one.mp4",
        }))
        .unwrap()
    }

    #[test]
    fn says_what_was_saved_and_how_long_it_is() {
        let says = |kind, ms, blind| {
            let Words { title, note } = words(&recording(kind, ms), blind);
            format!("{title}, {note}")
        };
        assert_eq!(says(Kind::Clip, 30_020, false), "Clip saved, 0:30");
        assert_eq!(says(Kind::Session, 3_725_000, false), "Session saved, 1:02:05");
        assert_eq!(says(Kind::Clip, 30_000, true), "Clip saved, It may be black");
        assert_eq!(says(Kind::Session, 90_000, true), "Session saved, 1:30");
    }

    #[test]
    fn says_how_much_room_a_session_has() {
        let says = |minutes: u64| room(Some(Duration::from_secs(minutes * 60 + 59)));
        assert_eq!(says(0), "There is almost no space left");
        assert_eq!(says(1), "Room for about 1 minute");
        assert_eq!(says(59), "Room for about 59 minutes");
        assert_eq!(says(119), "Room for about 1 hour");
        assert_eq!(says(600), "Room for about 10 hours");
        assert_eq!(says(1440), "Room for more than a day");
        assert!(!room(None).contains("about"));
    }

    #[cfg(windows)]
    #[test]
    fn draws_it_at_any_scale() {
        let words = Words { title: "Clip saved", note: "0:30".into() };
        for scale in [1.0, 1.5, 2.0] {
            let mut picture = windows::draw(&words, scale).unwrap();
            let (width, height) = (picture.width as usize, picture.height as usize);
            assert_eq!(height, (54.0 * scale) as usize);
            assert!(width > height && width < height * 4);
            let pixels = picture.pixels();
            assert_eq!(pixels[0], 0, "the corner is see-through");
            assert_eq!(pixels[width * (height / 2) + width - 6] >> 24, 255);
            if let Ok(folder) = std::env::var("OPENCLIP_SHOW_PICTURES") {
                let mut file = format!("P6 {width} {height} 255\n").into_bytes();
                file.extend(pixels.iter().flat_map(|p| p.to_be_bytes()[1..].to_vec()));
                std::fs::write(format!("{folder}/saved-{scale}.ppm"), file).unwrap();
            }
            // Its strokes are thin, so hardly a pixel has the color in full.
            let amber = |p: &&u32| {
                let [_, r, _, b] = p.to_be_bytes();
                r > 0xa0 && b < 0x50
            };
            assert!(pixels.iter().filter(amber).count() > 5, "the check mark is there");
        }
    }

    /// Looks at the real screen, where it must neither take the keyboard nor be in a recording.
    #[cfg(windows)]
    #[test]
    #[ignore = "shows something on the screen for three seconds"]
    fn shows_without_getting_in_the_way() {
        use windows_sys::{core::w, Win32::UI::WindowsAndMessaging::*};
        // SAFETY: documented calls about windows, with values that outlive them.
        unsafe {
            let active = GetForegroundWindow();
            show(&recording(Kind::Clip, 30_000), false);
            std::thread::sleep(std::time::Duration::from_millis(800));
            let window = FindWindowW(w!("openclip saved"), std::ptr::null());
            assert!(!window.is_null() && IsWindowVisible(window) != 0);
            assert_eq!(GetForegroundWindow(), active, "the keyboard stays where it was");
            let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
            assert_eq!(style & WS_EX_TRANSPARENT, WS_EX_TRANSPARENT, "clicks go through it");
            let mut hidden = 0;
            GetWindowDisplayAffinity(window, &mut hidden);
            assert_eq!(hidden, WDA_EXCLUDEFROMCAPTURE, "it isn't in recordings");
            // A second clip takes its place.
            show(&recording(Kind::Clip, 15_000), false);
            std::thread::sleep(std::time::Duration::from_millis(400));
            assert_eq!(IsWindow(window), 0);
            std::thread::sleep(std::time::Duration::from_millis(3000));
            assert!(FindWindowW(w!("openclip saved"), std::ptr::null()).is_null());
        }
    }
}
