//! A computer without a graphics card takes up to a second to draw one picture. That must not hold
//! up the sound, because a clip is only saved once its sound is there.
//! Run with `cargo test -p openclip-engine --test slow_drawing -- --ignored`.

use libobs_wrapper::sys as libobs;
use openclip_core::{
    media::Ffmpeg,
    settings::{CaptureMode, Settings},
};
use openclip_engine::{ObsRecorder, RecorderConfig};
use std::{
    ffi::c_void,
    ptr::null_mut,
    thread::sleep,
    time::{Duration, Instant},
};

/// OBS calls this while it draws.
unsafe extern "C" fn draw_slowly(_: *mut c_void, _: u32, _: u32) {
    sleep(Duration::from_millis(600));
}

#[test]
#[ignore = "needs a display and OBS"]
fn saves_a_clip_soon_while_drawing_is_slow() {
    let dir = tempfile::tempdir().unwrap();
    let mut recorder = ObsRecorder::new(RecorderConfig {
        settings: Settings {
            capture: CaptureMode::Screen,
            buffer_seconds: 15,
            output_height: Some(720),
            fps: 30,
            ..Settings::default()
        },
        recordings_dir: dir.path().join("videos"),
        plugin_config_dir: dir.path().join("plugins"),
    })
    .unwrap();
    let ff = Ffmpeg::find().unwrap();
    // The second time shows that turning it off and on again changes nothing.
    for round in 1..=2 {
        recorder.start().unwrap();
        // SAFETY: OBS runs, and the function needs nothing that could be gone.
        unsafe { libobs::obs_add_main_render_callback(Some(draw_slowly), null_mut()) };
        sleep(Duration::from_secs(20));
        for clip in 1..=2 {
            let asked = Instant::now();
            let (path, _) = recorder.save_clip().unwrap();
            let took = asked.elapsed();
            let ms = ff.duration_ms(&path).unwrap();
            println!("round {round}, clip {clip}: {ms} ms long, saved in {took:?}");
            assert!(took < Duration::from_secs(10));
            assert!((12_000..20_000).contains(&ms));
            sleep(Duration::from_secs(3));
        }
        let asked = Instant::now();
        recorder.stop().unwrap();
        println!("turned off in {:?}", asked.elapsed());
        assert!(asked.elapsed() < Duration::from_secs(10));
        // SAFETY: as above.
        unsafe { libobs::obs_remove_main_render_callback(Some(draw_slowly), null_mut()) };
    }
}
