//! Gives the sound its turns on a computer that draws slowly.
//!
//! OBS holds a lock while it draws, and mixes sound in steps of 21 ms that each need the same lock
//! (libobs 32.1, `output_frames` and `audio_callback`). Without a graphics card a picture can take a
//! second. OBS then starts on the next one right away, and the sound gets further and further behind.
//! A clip is only saved once its sound is there, so that took longer than openclip waits.
//!
//! Before each picture OBS calls [`wait`] without that lock.

use libobs_wrapper::sys as libobs;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    thread::sleep,
    time::{Duration, Instant},
};

/// OBS may hold back sound for a little under a second by itself, to wait for a slow device.
const LATE: Duration = Duration::from_millis(1_200);
/// The longest wait for one picture.
const LONGEST: Duration = Duration::from_millis(250);
/// Waiting doesn't help if nothing at all comes in this time.
const NOTHING: Duration = Duration::from_millis(50);

// OBS exists once in a process, and so do these. Nothing that OBS still uses can be gone this way.
/// The time of the last sound that was mixed, on OBS's clock. 0 before the first.
static MIXED: AtomicU64 = AtomicU64::new(0);
/// The same when waiting for more was in vain.
static STUCK: AtomicU64 = AtomicU64::new(0);

/// Begins, for as long as the recorder is on. OBS has to run.
pub(crate) fn begin() {
    end(); // if it began already
    MIXED.store(0, Relaxed);
    STUCK.store(0, Relaxed);
    // SAFETY: OBS runs. Both functions stay, and use nothing but what is above.
    unsafe {
        libobs::obs_add_raw_audio_callback(0, null(), Some(mixed), null_mut());
        libobs::obs_add_tick_callback(Some(wait), null_mut());
    }
}

/// Ends it. Does nothing if it hasn't begun.
pub(crate) fn end() {
    // SAFETY: as above. OBS ignores what it doesn't have.
    unsafe {
        libobs::obs_remove_tick_callback(Some(wait), null_mut());
        libobs::obs_remove_raw_audio_callback(0, Some(mixed), null_mut());
    }
}

unsafe extern "C" fn mixed(_: *mut c_void, _: usize, sound: *mut libobs::audio_data) {
    // SAFETY: OBS passes sound that is there until this returns.
    MIXED.store(unsafe { (*sound).timestamp }, Relaxed);
}

unsafe extern "C" fn wait(_: *mut c_void, _: f32) {
    // SAFETY: OBS runs, or it wouldn't call this.
    let now = unsafe { libobs::obs_get_video_frame_time() };
    let mut last = MIXED.load(Relaxed);
    if !is_late(last, now) || last == STUCK.load(Relaxed) {
        return;
    }
    let (since, mut came) = (Instant::now(), Instant::now());
    while is_late(last, now) && since.elapsed() < LONGEST {
        sleep(Duration::from_millis(1));
        let mixed = MIXED.load(Relaxed);
        if mixed != last {
            (last, came) = (mixed, Instant::now());
        } else if came.elapsed() > NOTHING {
            STUCK.store(last, Relaxed);
            return;
        }
    }
}

fn is_late(mixed: u64, now: u64) -> bool {
    mixed != 0 && u128::from(now.saturating_sub(mixed)) > LATE.as_nanos()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sound_that_is_far_behind_is_late() {
        let now = 50_000_000_000;
        assert!(!is_late(0, now), "there hasn't been any");
        assert!(!is_late(now - 1_000_000_000, now));
        assert!(is_late(now - 1_300_000_000, now));
        assert!(!is_late(now + 1, now));
    }
}
