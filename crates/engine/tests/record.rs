//! Records the real screen, so it needs a display and OBS's libraries.
//! Run with `cargo test -p openclip-engine -- --ignored`.

use openclip_core::{
    controller::Recorder,
    media::Ffmpeg,
    settings::{CaptureMode, Settings},
};
use openclip_engine::{Error, ObsRecorder, RecorderConfig};
use std::{path::Path, process::Command, thread::sleep, time::Duration};

/// The brightest pixel of a frame one second in, 0 to 255.
fn brightest(path: &Path) -> u8 {
    let out = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-ss", "1", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "gray", "-"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    out.stdout.into_iter().max().expect("a frame")
}

/// Plays the whole file, because a garbled one can still have the right length and first frame.
fn assert_intact(path: &Path) {
    let out = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-i"])
        .arg(path)
        .args(["-f", "null", "-"])
        .output()
        .unwrap();
    assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// Without this, Windows gives OBS a black screen. The app's window library does it for the app.
#[cfg(windows)]
fn see_real_pixels() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetProcessDpiAwarenessContext(context: isize) -> i32;
    }
    const PER_MONITOR_AWARE_V2: isize = -4;
    // SAFETY: a documented call that takes one of Windows' own constants.
    assert_ne!(unsafe { SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2) }, 0);
}

/// The longest time between two frames, in seconds.
fn longest_gap(path: &Path) -> f64 {
    let out = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-i"])
        .arg(path)
        .args(["-map", "0:v", "-c", "copy", "-f", "framecrc", "-"])
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    // "#tb 0: 1/15360", and then a line for each frame: stream, decoding time, and so on.
    let unit = text.lines().find_map(|l| l.strip_prefix("#tb 0: 1/")).unwrap();
    let times = text.lines().filter(|l| !l.starts_with('#'));
    let times: Vec<i64> =
        times.map(|l| l.split(',').nth(1).unwrap().trim().parse().unwrap()).collect();
    assert!(times.len() > 1);
    let gap = times.windows(2).map(|t| t[1] - t[0]).max().unwrap();
    gap as f64 / unit.trim().parse::<f64>().unwrap()
}

/// The longest and the shortest time between two frames that follow each other, in seconds.
/// Editors only keep picture and sound together if all of them are the same.
fn frame_times(path: &Path) -> (f64, f64) {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v", "-show_entries", "packet=pts_time"])
        .args(["-of", "csv=p=0"])
        .arg(path)
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let time = |line: &str| line.trim_end_matches(',').trim().parse::<f64>().ok();
    let mut times: Vec<f64> = text.lines().filter_map(time).collect();
    times.sort_by(f64::total_cmp);
    assert!(times.len() > 30);
    // Frames are encoded slightly out of order, so the last one can be there without the two that
    // should have come before it.
    times.truncate(times.len() - 4);
    let gaps = || times.windows(2).map(|t| t[1] - t[0]);
    (gaps().fold(0.0, f64::max), gaps().fold(1.0, f64::min))
}

// One test, because OBS can only run once per process.
#[test]
#[ignore = "needs a display and OBS"]
fn records_clips_and_sessions() {
    env_logger::init();
    #[cfg(windows)]
    see_real_pixels();
    let dir = tempfile::tempdir().unwrap();
    let config = |settings| RecorderConfig {
        settings,
        recordings_dir: dir.path().join("Mes vidéos"),
        plugin_config_dir: dir.path().join("plugins"),
    };
    let settings = Settings {
        buffer_seconds: 5,
        fps: 30,
        bitrate_kbps: 4_000,
        capture: CaptureMode::Screen,
        ..Default::default()
    };
    let mut rec = ObsRecorder::new(config(settings.clone())).unwrap();
    let ff = Ffmpeg::find().unwrap();

    assert!(matches!(rec.save_clip(), Err(Error::NotRunning)));
    assert!(matches!(rec.start_session(), Err(Error::NotRunning)));

    rec.start().unwrap();
    println!("encoder: {:?}", rec.encoder());
    rec.start_session().unwrap();
    assert!(matches!(rec.start_session(), Err(Error::SessionRunning)));
    sleep(Duration::from_secs(9));
    assert!(rec.is_healthy());
    assert!(rec.sees_picture());
    println!("missed frames: {}", rec.missed_frames());

    // A clip saved while a session records is about as long as the buffer, not the session.
    let (clip, asked) = rec.save_clip().unwrap();
    let ms = ff.duration_ms(&clip).unwrap();
    assert!((4_000..=7_500).contains(&ms), "clip is {ms} ms");
    assert!(brightest(&clip) > 100, "clip is black (is the screen on?)");

    // Another one right away waits for a name of its own, and says when it really saved.
    let (soon, asked_again) = rec.save_clip().unwrap();
    assert_ne!(soon, clip);
    assert!(asked_again - asked >= Duration::from_secs(1));

    let session = rec.stop_session().unwrap();
    let ms = ff.duration_ms(&session).unwrap();
    assert!((8_000..=14_000).contains(&ms), "session is {ms} ms");
    let gap = longest_gap(&session);
    assert!(gap < 0.5, "saving clips left a gap of {gap} s in the session");
    assert!(brightest(&session) > 100, "session is black (is the screen on?)");
    assert_intact(&session);
    println!("microphones: {:?}", rec.microphones().unwrap());
    assert_intact(&clip);
    for file in [&clip, &session] {
        let (longest, shortest) = frame_times(file);
        println!("between frames: {shortest} to {longest} s");
        assert!(longest - shortest < 0.002, "the frame rate changes");
    }

    assert!(rec.is_healthy());

    // The buffer keeps going after a session, and new settings apply after a restart.
    sleep(Duration::from_secs(1));
    let (second, _) = rec.save_clip().unwrap();
    assert_ne!(second, clip);
    assert_intact(&second);
    rec.stop().unwrap();
    assert!(!rec.is_running());
    let changed = config(Settings { fps: 60, output_height: Some(360), ..settings });
    rec.configure(&changed.settings, &changed.recordings_dir);
    rec.start().unwrap();
    rec.start_session().unwrap();
    sleep(Duration::from_secs(3));
    let session = rec.stop().unwrap().expect("stopping also ends the session");
    assert!(ff.duration_ms(&session).unwrap() > 1_500);
}
