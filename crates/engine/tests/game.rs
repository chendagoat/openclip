//! Records a fullscreen window as if it were a game. It covers the main screen for a few seconds
//! and plays a quiet tone, and needs ffplay and OBS's libraries.
//! Run with `cargo test -p openclip-engine --test game -- --ignored`.
#![cfg(windows)]

use openclip_core::settings::Settings;
use openclip_engine::{ObsRecorder, RecorderConfig};
use std::{
    path::Path,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

const GAME_TONE: u32 = 440;
const OTHER_TONE: u32 = 3_000;

/// Closes the program even if the test fails.
struct Program(Child);

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn play(args: &[&str]) -> Program {
    let mut ffplay = Command::new("ffplay");
    ffplay.args(["-loglevel", "error", "-volume", "8"]).args(args);
    Program(ffplay.stdin(Stdio::null()).spawn().expect("ffplay"))
}

fn measure(path: &Path, args: &[&str]) -> String {
    let mut ffmpeg = Command::new("ffmpeg");
    let out = ffmpeg.args(["-sseof", "-3", "-i"]).arg(path).args(args).args(["-f", "null", "-"]);
    String::from_utf8_lossy(&out.output().unwrap().stderr).into_owned()
}

/// How loud a clip is around one tone, in decibels.
fn loudness(path: &Path, tone: u32) -> f32 {
    let band = format!("bandpass=f={tone}:w=40,bandpass=f={tone}:w=40,volumedetect");
    let text = measure(path, &["-vn", "-af", &band]);
    let value = text.split("mean_volume: ").nth(1).unwrap_or_else(|| panic!("{text}"));
    value.split(' ').next().unwrap().parse().unwrap()
}

#[test]
#[ignore = "covers the screen"]
fn records_only_the_game() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetProcessDpiAwarenessContext(context: isize) -> i32;
    }
    // SAFETY: a documented call that takes one of Windows' own constants.
    unsafe { SetProcessDpiAwarenessContext(-4) };
    env_logger::init();
    let dir = tempfile::tempdir().unwrap();
    let mut rec = ObsRecorder::new(RecorderConfig {
        settings: Settings { buffer_seconds: 5, only_game_audio: true, ..Default::default() },
        recordings_dir: dir.path().join("videos"),
        plugin_config_dir: dir.path().join("plugins"),
    })
    .unwrap();
    rec.start().unwrap();
    sleep(Duration::from_secs(2));
    assert!(!rec.sees_picture(), "something else is fullscreen");
    assert_eq!(rec.game(), None);
    rec.rest().unwrap();
    assert!(rec.is_healthy() && !rec.sees_picture() && rec.encoder().is_none());
    assert!(rec.save_clip().is_err(), "nothing is recorded");

    let sine = |tone: u32| format!("sine=f={tone}:r=48000");
    let _music = play(&["-nodisp", "-f", "lavfi", "-i", &sine(OTHER_TONE)]);
    let both = format!("testsrc2=s=1280x720:r=60[out0];{}[out1]", sine(GAME_TONE));
    let game = play(&["-fs", "-alwaysontop", "-f", "lavfi", "-i", &both]);
    let since = Instant::now();
    while !rec.sees_picture() && since.elapsed() < Duration::from_secs(12) {
        sleep(Duration::from_millis(200));
    }
    println!("seen after {:?}", since.elapsed());
    assert!(rec.sees_picture(), "the game was never seen");
    let since = Instant::now();
    rec.wake().unwrap();
    println!("awake after {:?}", since.elapsed());
    assert!(rec.sees_picture() && rec.encoder().is_some());
    sleep(Duration::from_secs(6));
    println!("missed frames: {}", rec.missed_frames());
    // Its title is too long to be a name.
    assert_eq!(rec.game().as_deref(), Some("ffplay"));
    let (clip, _) = rec.save_clip().unwrap();
    drop(game);

    let (game, other) = (loudness(&clip, GAME_TONE), loudness(&clip, OTHER_TONE));
    println!("game {game} dB, other program {other} dB");
    let black = measure(&clip, &["-an", "-vf", "blackdetect=d=0.5"]);
    assert!(!black.contains("black_start"), "{black}");
    assert!(game > other + 20.0, "the game should be heard, and the other program not");
}
