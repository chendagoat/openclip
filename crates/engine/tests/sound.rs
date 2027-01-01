//! Records the computer's sound and a microphone on tracks of their own. Plays a quiet tone, and
//! needs ffplay and OBS's libraries. The microphone isn't a real one, so nobody is overheard.
//! Run with `cargo test -p openclip-engine --test sound -- --ignored`.
#![cfg(windows)]

use openclip_core::{
    controller::Recorder,
    settings::{CaptureMode, Microphone, Settings},
};
use openclip_engine::{ObsRecorder, RecorderConfig};
use std::{
    path::Path,
    process::{Command, Stdio},
    thread::sleep,
    time::Duration,
};

/// The loudest moment of each sound track, in decibels.
fn tracks(path: &Path) -> Vec<f32> {
    let loudest = |n: u32| {
        let out = Command::new("ffmpeg")
            .args(["-hide_banner", "-sseof", "-2", "-i"])
            .arg(path)
            .args(["-map", &format!("0:a:{n}"), "-af", "volumedetect", "-f", "null", "-"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stderr).into_owned();
        let value = text.split("max_volume: ").nth(1)?.split(' ').next()?.to_owned();
        value.parse().ok()
    };
    (0..).map_while(loudest).collect()
}

#[test]
#[ignore = "needs a display and OBS"]
fn game_and_microphone_can_be_told_apart() {
    env_logger::init();
    let dir = tempfile::tempdir().unwrap();
    let recordings_dir = dir.path().join("videos");
    let nobody = Microphone { id: "{no such microphone}".into(), name: "Nobody".into() };
    let settings = Settings {
        buffer_seconds: 5,
        capture: CaptureMode::Screen,
        microphone: true,
        microphone_device: Some(nobody),
        ..Default::default()
    };
    let mut rec = ObsRecorder::new(RecorderConfig {
        settings: settings.clone(),
        recordings_dir: recordings_dir.clone(),
        plugin_config_dir: dir.path().join("plugins"),
    })
    .unwrap();
    let mut tone = Command::new("ffplay")
        .args(["-loglevel", "error", "-volume", "8", "-nodisp", "-f", "lavfi", "-i", "sine=f=440"])
        .stdin(Stdio::null())
        .spawn()
        .expect("ffplay");
    rec.start().unwrap();
    rec.start_session().unwrap();
    sleep(Duration::from_secs(5));
    let clip = rec.save_clip().unwrap().0;
    let session = rec.stop().unwrap().unwrap();

    // Without a microphone there is nothing to tell apart.
    rec.configure(&Settings { microphone: false, ..settings }, &recordings_dir);
    rec.start().unwrap();
    sleep(Duration::from_secs(3));
    let plain = rec.save_clip().unwrap().0;
    rec.stop().unwrap();
    let _ = tone.kill();
    let _ = tone.wait();

    for file in [&clip, &session] {
        let loud = tracks(file);
        println!("{loud:?}");
        assert_eq!(loud.len(), 3);
        assert!(loud[0] > -60.0 && loud[1] > -60.0, "everything, and the game");
        assert!(loud[2] < -80.0, "the microphone heard the game");
    }
    assert_eq!(tracks(&plain).len(), 1);
}
