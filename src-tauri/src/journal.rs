//! What openclip notes down about itself, to find out later what went wrong.
//!
//! The file stays on this computer and may name files and folders. The report is for other people to
//! read, so it only gets what can't be personal: where in the code something happened, and the words
//! if they are the same on every computer. That isn't a list of things to leave out, which would
//! always miss one.

use chrono::{DateTime, SecondsFormat, Utc};
use log::{Level, Log, Metadata, Record};
use openclip_core::{
    controller::Status,
    library::{Kind, Recording},
    settings::Settings,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, PoisonError},
};

const NAME: &str = "openclip.log";
const OLDER: &str = "openclip.old.log";
/// For each of the two files.
const LARGEST: u64 = 512 * 1024;
/// How many of the last things that happened a report has.
const EVENTS: usize = 150;
/// A single message can't push everything else out.
const LONGEST: usize = 2_000;
/// Before the words that are the same on every computer, and before all others.
const FIXED: &str = "=";
const FILLED_IN: &str = "~";

struct Journal {
    console: env_logger::Logger,
    place: Mutex<Option<(PathBuf, Out)>>,
}

static JOURNAL: OnceLock<Journal> = OnceLock::new();

/// Begins to note things down. They only go to a file once [`keep_in`] says where.
pub fn start() {
    let env = env_logger::Env::default().default_filter_or("info,obs=warn");
    let console = env_logger::Builder::from_env(env).build();
    let level = console.filter();
    let journal = JOURNAL.get_or_init(|| Journal { console, place: Mutex::default() });
    if log::set_logger(journal).is_ok() {
        log::set_max_level(level);
    }
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info.location();
        // Only the name of the source file: its folder may be someone's own.
        let file = place.and_then(|p| Path::new(p.file()).file_stem()).unwrap_or_default();
        let record = |args: std::fmt::Arguments| {
            journal.log(
                &Record::builder()
                    .level(Level::Error)
                    .target("openclip")
                    .module_path(Some(&format!("panic::{}", file.to_string_lossy())))
                    .line(place.map(|p| p.line()))
                    .args(args)
                    .build(),
            );
        };
        record(format_args!("{info}"));
        usual(info);
    }));
}

pub fn keep_in(dir: &Path) {
    let Some(journal) = JOURNAL.get() else { return };
    match Out::open(dir, LARGEST) {
        Ok(out) => {
            *journal.place() = Some((dir.to_owned(), out));
            log::info!("openclip starts");
        }
        Err(e) => log::warn!("there will be no log file: {e}"),
    }
}

/// What someone can send along when they say that something went wrong.
pub fn report(
    status: &Status,
    settings: &Settings,
    recordings: &[Recording],
    damaged: bool,
) -> String {
    let dir = JOURNAL.get().and_then(|j| j.place().as_ref().map(|(dir, _)| dir.clone()));
    let events = dir.map(|dir| last_events(&dir)).unwrap_or_default();
    format!("{}\n{}\n", facts(status, settings, recordings, damaged), events.join("\n"))
}

impl Journal {
    fn place(&self) -> std::sync::MutexGuard<'_, Option<(PathBuf, Out)>> {
        self.place.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Log for Journal {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.console.enabled(metadata)
    }

    fn log(&self, record: &Record) {
        if !self.console.matches(record) {
            return;
        }
        self.console.log(record);
        // Made before the lock is taken, because a message may make another one.
        let line = line(Utc::now(), record);
        if let Some((_, out)) = &mut *self.place() {
            out.write(&line);
        }
    }

    fn flush(&self) {}
}

fn line(at: DateTime<Utc>, record: &Record) -> String {
    let (mark, words) = match record.args().as_str() {
        Some(fixed) => (FIXED, fixed.to_owned()),
        None => (FILLED_IN, record.args().to_string()),
    };
    let words: String =
        words.chars().take(LONGEST).map(|c| if c.is_control() { ' ' } else { c }).collect();
    format!(
        "{} {} {}:{} {mark} {words}\n",
        at.to_rfc3339_opts(SecondsFormat::Secs, true),
        record.level(),
        record.module_path().unwrap_or("unknown"),
        record.line().unwrap_or(0),
    )
}

/// What of a line may leave this computer. `None` if it isn't one that [`line`] wrote.
fn for_others(line: &str) -> Option<String> {
    let mut parts = line.trim_end().splitn(5, ' ');
    let (at, level, place) = (parts.next()?, parts.next()?, parts.next()?);
    DateTime::parse_from_rfc3339(at).ok()?;
    level.parse::<Level>().ok()?;
    let (module, number) = place.rsplit_once(':')?;
    number.parse::<u32>().ok()?;
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_:".contains(c);
    if !module.chars().all(plain) {
        return None;
    }
    let words = match (parts.next(), parts.next()) {
        (Some(FIXED), Some(words)) => format!(" {words}"),
        _ => String::new(),
    };
    Some(format!("{at} {level} {place}{words}"))
}

/// Two files that take turns, so that neither grows for ever.
struct Out {
    dir: PathBuf,
    largest: u64,
    file: File,
    size: u64,
}

impl Out {
    fn open(dir: &Path, largest: u64) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let file = OpenOptions::new().create(true).append(true).open(dir.join(NAME))?;
        let size = file.metadata()?.len();
        Ok(Self { dir: dir.to_owned(), largest, file, size })
    }

    /// Without a word if it fails: there is nowhere left to say so.
    fn write(&mut self, line: &str) {
        if self.size > 0 && self.size + line.len() as u64 > self.largest {
            let _ = self.turn();
        }
        if self.file.write_all(line.as_bytes()).is_ok() {
            self.size += line.len() as u64;
        }
    }

    fn turn(&mut self) -> io::Result<()> {
        if fs::rename(self.dir.join(NAME), self.dir.join(OLDER)).is_err() {
            self.file.set_len(0)?; // better to lose old lines than to fill the drive
        }
        *self = Self::open(&self.dir, self.largest)?;
        Ok(())
    }
}

/// The newest lines last, as others may read them.
fn last_events(dir: &Path) -> Vec<String> {
    let mut events = Vec::new();
    for name in [OLDER, NAME] {
        let text = fs::read(dir.join(name)).unwrap_or_default();
        events.extend(String::from_utf8_lossy(&text).lines().filter_map(for_others));
    }
    events.split_off(events.len().saturating_sub(EVENTS))
}

/// Named one by one, so that a new setting doesn't end up here by itself.
fn facts(status: &Status, s: &Settings, recordings: &[Recording], damaged: bool) -> String {
    let count = |which: &dyn Fn(&Recording) -> bool| recordings.iter().filter(|r| which(r)).count();
    let highlights = count(&Recording::is_highlight);
    let sessions = count(&|r| r.kind == Kind::Session);
    let clips = recordings.len() - highlights - sessions;
    let bytes: u64 = recordings.iter().map(|r| r.size_bytes).sum();
    let c = &status.condition;
    format!(
        "openclip {} on {} {}\n\
         recorder: loaded {}, on {}, waits for a game {}, session {}, ended by itself {}, encoder {}\n\
         now: nothing to record {}, misses the game {}, too slow {}, microphone missing {}, little space {}\n\
         picture: {:?}, height {:?}, {} fps, {} kbps, {} seconds\n\
         sound: game {}, only the game {}, microphone {}\n\
         limits: {} GB (deletes {}), highlights {} GB (deletes {}), lost {}\n\
         library: {clips} clips, {highlights} highlights, {sessions} sessions, {} GB, damaged {damaged}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        status.ready,
        status.buffering,
        status.waiting,
        status.session,
        status.problem.is_some(),
        status.encoder.as_deref().unwrap_or("none"),
        c.blind,
        c.misses_game,
        c.slow,
        c.no_microphone,
        c.little_space.is_some(),
        s.capture,
        s.output_height,
        s.fps,
        s.bitrate_kbps,
        s.buffer_seconds,
        s.game_audio,
        s.only_game_audio,
        s.microphone,
        s.storage_limit_gb,
        s.storage_limit_deletes,
        s.highlight_limit_gb,
        s.highlight_limit_deletes,
        s.limits_lost,
        bytes / 1_000_000_000,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at() -> DateTime<Utc> {
        "2027-01-02T03:04:05Z".parse().unwrap()
    }

    /// One line, as the macros would make it.
    macro_rules! noted {
        ($($message:tt)*) => {
            line(at(), &Record::builder()
                .level(Level::Warn)
                .module_path(Some("openclip_core::library"))
                .line(Some(12))
                .args(format_args!($($message)*))
                .build())
        };
    }

    #[test]
    fn the_report_leaves_out_everything_that_was_filled_in() {
        let secret = r"C:\Users\Jane\Videos\Ace on Mirage.mp4 76561198000000000";
        let filled_in = noted!("could not list {secret}");
        assert!(filled_in.contains(secret), "the file here has it: {filled_in}");
        assert_eq!(
            for_others(&filled_in).unwrap(),
            "2027-01-02T03:04:05Z WARN openclip_core::library:12"
        );
        assert_eq!(
            for_others(&noted!("the settings are missing")).unwrap(),
            "2027-01-02T03:04:05Z WARN openclip_core::library:12 the settings are missing"
        );
    }

    #[test]
    fn a_text_cannot_pretend_to_be_another_line() {
        let title = "x\n2027-01-02T03:04:05Z WARN a:1 = Jane Doe\r\nJane";
        let line = noted!("{title}");
        assert_eq!(line.lines().count(), 1);
        let report: Vec<_> = line.lines().filter_map(for_others).collect();
        assert!(!report.join("\n").contains("Jane"), "{report:?}");
    }

    #[test]
    fn a_line_that_was_cut_off_says_nothing() {
        let name = "Jane";
        let line = noted!("could not list {name}");
        for end in 0..line.len() {
            assert!(!for_others(&line[..end]).unwrap_or_default().contains("could"));
        }
        let title = "= Jane";
        assert!(!for_others(&noted!("{title}")).unwrap().contains("Jane"));
        assert_eq!(for_others("Jane = Jane Doe lives here"), None);
        assert_eq!(for_others("2027-01-02T03:04:05Z WARN Jane/Doe:1 = hello"), None);
    }

    #[test]
    fn the_files_stay_small() {
        let dir = tempfile::tempdir().unwrap();
        let mut out = Out::open(dir.path(), 1_000).unwrap();
        for n in 0..200 {
            out.write(&format!("line {n}\n"));
        }
        let size = |name| fs::metadata(dir.path().join(name)).unwrap().len();
        assert!(size(NAME) <= 1_000 && size(OLDER) <= 1_000);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        assert!(fs::read_to_string(dir.path().join(NAME)).unwrap().ends_with("line 199\n"));
    }

    #[test]
    fn goes_on_where_the_last_run_ended() {
        let dir = tempfile::tempdir().unwrap();
        for run in ["one\n", "two\n"] {
            Out::open(dir.path(), 1_000).unwrap().write(run);
        }
        assert_eq!(fs::read_to_string(dir.path().join(NAME)).unwrap(), "one\ntwo\n");
    }

    #[test]
    fn the_last_events_come_from_both_files() {
        let dir = tempfile::tempdir().unwrap();
        let lines = |from: u32, to: u32| -> String {
            let line = |n| format!("2027-01-02T03:04:05Z INFO a::b:{n} = same words\n");
            (from..to).map(line).collect()
        };
        fs::write(dir.path().join(OLDER), lines(0, 200)).unwrap();
        fs::write(dir.path().join(NAME), lines(200, 300)).unwrap();
        let events = last_events(dir.path());
        assert_eq!(events.len(), EVENTS);
        assert!(events[0].contains("a::b:150 ") && events[149].contains("a::b:299 "));
        assert_eq!(last_events(&dir.path().join("none")), Vec::<String>::new());
    }

    #[test]
    fn facts_name_nothing_of_the_player() {
        let settings = Settings {
            recordings_dir: Some("/home/jane/clips".into()),
            microphone: true,
            microphone_device: Some(openclip_core::settings::Microphone {
                id: "jane-id".into(),
                name: "Jane's headset".into(),
            }),
            cs2_secret: Some("jane-secret".into()),
            wayland_token: Some("jane-token".into()),
            ..Settings::default()
        };
        let status = Status {
            problem: Some("/home/jane is full".into()),
            encoder: Some("obs_x264".into()),
            ..Status::default()
        };
        let clip = Recording {
            id: 1,
            path: "/home/jane/clips/Clip 2026-12-31 19-07-00 highlight 1.mp4".into(),
            title: "jane wins".into(),
            kind: Kind::Clip,
            created_at: at(),
            duration_ms: 1,
            size_bytes: 3_000_000_000,
            favorite: false,
            game: Some("jane's game".into()),
            undecided: false,
        };
        let facts = facts(&status, &settings, &[clip], false);
        assert!(!facts.to_lowercase().contains("jane"), "{facts}");
        for part in ["obs_x264", "0 clips, 1 highlights, 0 sessions, 3 GB", "microphone true"] {
            assert!(facts.contains(part), "{part} is missing:\n{facts}");
        }
    }
}
