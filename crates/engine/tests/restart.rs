//! Turns the recorder on and off many times, as games opening and closing do.
//! Run with `cargo test -p openclip-engine --test restart -- --ignored`.

use openclip_core::settings::{CaptureMode, Settings};
use openclip_engine::{ObsRecorder, RecorderConfig};
use std::{
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    thread::sleep,
    time::Duration,
};

/// OBS has said that it keeps a second eye on the source of the computer's sound.
static WATCHED: AtomicBool = AtomicBool::new(false);

struct Listen;

impl log::Log for Listen {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        if record.args().to_string().contains("Deduplication logic") {
            WATCHED.store(true, SeqCst);
        }
    }
    fn flush(&self) {}
}

#[test]
#[ignore = "needs a display and OBS"]
fn survives_being_turned_on_and_off() {
    log::set_logger(&Listen).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    let dir = tempfile::tempdir().unwrap();
    let mut rec = ObsRecorder::new(RecorderConfig {
        settings: Settings {
            buffer_seconds: 5,
            capture: CaptureMode::Screen,
            ..Default::default()
        },
        recordings_dir: dir.path().join("videos"),
        plugin_config_dir: dir.path().join("plugins"),
    })
    .unwrap();
    for _ in 0..15 {
        rec.start().unwrap();
        sleep(Duration::from_millis(250));
        assert!(rec.is_healthy());
        rec.stop().unwrap();
    }
    // The crash itself is too rare to wait for, but it can only happen after this.
    assert!(!WATCHED.load(SeqCst), "OBS may read a source that is gone, and crash");
}
