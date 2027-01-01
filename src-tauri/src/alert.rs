//! A sound for trouble that nobody would see, because a game covers the window.

/// Plays the system's own sound for errors.
pub fn sound() {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBeep(kind: u32) -> i32;
        }
        const ERROR: u32 = 0x10;
        // SAFETY: a documented call that takes one of Windows' own constants, and doesn't wait.
        if unsafe { MessageBeep(ERROR) } == 0 {
            log::warn!("the alert could not be played");
        }
    }
    #[cfg(not(windows))]
    std::thread::spawn(|| {
        let (player, sound) = if cfg!(target_os = "macos") {
            ("afplay", "/System/Library/Sounds/Basso.aiff")
        } else {
            ("canberra-gtk-play", "--id=dialog-error")
        };
        if let Err(e) = std::process::Command::new(player).arg(sound).status() {
            log::warn!("the alert could not be played: {e}");
        }
    });
}
