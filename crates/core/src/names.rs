//! The names of new recordings. They are by the second, in local time, and a clock can go back: every
//! autumn an hour of names comes again. So a new recording gets one that nothing has yet, because
//! whatever had it would be gone.

use crate::cloud::files;
use chrono::{Duration, NaiveDateTime};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// How times are written in names.
pub const TIME: &str = "%Y-%m-%d %H-%M-%S";
/// Follows the time while OBS still writes a clip. It can't be told to leave other files alone.
pub const SAVING: &str = " saving.part";

/// Gives a clip that OBS has finished its real name, and returns where it is now.
pub fn claim(saved: &Path) -> io::Result<PathBuf> {
    let Some(mut time) = time_of(saved) else { return Ok(saved.to_owned()) };
    loop {
        let path = saved.with_file_name(format!("Clip {}.mp4", time.format(TIME)));
        match files::take_name(saved, &path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => time += Duration::seconds(1),
            result => return result.map(|()| path),
        }
    }
}

/// Where a session that starts now goes.
pub fn for_session(folder: &Path, mut now: NaiveDateTime) -> PathBuf {
    loop {
        let path = folder.join(format!("Session {}.mp4", now.format(TIME)));
        if !path.exists() {
            return path;
        }
        now += Duration::seconds(1);
    }
}

/// Names what openclip was still saving when it was cut off.
pub(crate) fn claim_left(folder: &Path) {
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = file.path();
        if time_of(&path).is_none() {
            continue;
        }
        if let Err(e) = claim(&path) {
            log::warn!("{} keeps its name: {e}", path.display());
        }
    }
}

fn time_of(saved: &Path) -> Option<NaiveDateTime> {
    let name = saved.file_name()?.to_str()?;
    let time = name.strip_prefix("Clip ")?.strip_suffix(".mp4")?.strip_suffix(SAVING)?;
    NaiveDateTime::parse_from_str(time, TIME).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_recording_never_takes_the_place_of_an_older_one() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::write(at("Clip 2026-12-31 23-59-59.mp4"), "old").unwrap();
        fs::write(at("Clip 2026-12-31 23-59-59 saving.part.mp4"), "new").unwrap();
        let path = claim(&at("Clip 2026-12-31 23-59-59 saving.part.mp4")).unwrap();
        assert_eq!(path, at("Clip 2027-01-01 00-00-00.mp4"));
        assert_eq!(fs::read_to_string(path).unwrap(), "new");
        assert_eq!(fs::read_to_string(at("Clip 2026-12-31 23-59-59.mp4")).unwrap(), "old");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);

        let now = NaiveDateTime::parse_from_str("2026-12-31 23-59-58", TIME).unwrap();
        let first = for_session(dir.path(), now);
        assert_eq!(first, at("Session 2026-12-31 23-59-58.mp4"));
        fs::write(&first, "").unwrap();
        assert_eq!(for_session(dir.path(), now), at("Session 2026-12-31 23-59-59.mp4"));
    }

    #[test]
    fn leaves_other_files_alone() {
        let dir = tempfile::tempdir().unwrap();
        let names = ["Clip 2026-12-31 19-07-00.part.mp4", "Clip of me saving.part.mp4"];
        for name in names {
            fs::write(dir.path().join(name), "").unwrap();
        }
        claim_left(dir.path());
        assert!(names.iter().all(|name| dir.path().join(name).exists()));
    }
}
