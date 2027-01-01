//! What openclip knows about Geometry Dash. The game tells nobody what happens in it, so a small mod
//! for Geode, its mod loader, does. The mod's source is in `mods/geometry-dash`. This reads what it
//! reports, and finds where it goes.

use crate::{
    games::Game,
    highlights::{Around, Moment, What, AFTER},
    steam::{self, Install},
};
use serde::Deserialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The number that Steam knows the game by.
const STEAM_ID: u32 = 322170;
/// What the library calls the game.
pub const NAME: &str = "Geometry Dash";
/// By which Geode knows the mod. The same as in its `mod.json`.
const MOD_ID: &str = "chendagoat.openclip";
/// Early deaths are a new best too, and nobody wants to see those.
const WORTH_KEEPING: u32 = 50;
/// The game allows 20 letters.
const LONGEST_NAME: usize = 60;

/// What the mod says. It reports every 10 seconds that the game is open, and right away when
/// something happened.
#[derive(Debug, Deserialize)]
pub struct Report {
    token: String,
    event: Event,
    #[serde(default)]
    level: String,
    #[serde(default)]
    percent: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Event {
    Open,
    Best,
    Complete,
    /// From a newer mod.
    #[serde(other)]
    Unknown,
}

impl Report {
    /// Reads a report, or returns `None` if it's damaged or doesn't carry openclip's own secret.
    pub fn read(body: &[u8], secret: &str) -> Option<Self> {
        let report: Self = serde_json::from_slice(body).ok()?;
        (!secret.is_empty() && report.token == secret).then_some(report)
    }

    /// What is worth keeping of it. `at` is when it arrived.
    pub fn moment(&self, at: Instant) -> Option<Moment> {
        let what = match self.event {
            Event::Complete => What::Complete,
            Event::Best if (WORTH_KEEPING..100).contains(&self.percent) => What::Best(self.percent),
            _ => return None,
        };
        let place = self.level.trim().chars().filter(|c| !c.is_control()).take(LONGEST_NAME);
        Some(Moment {
            at,
            game: Game::GeometryDash,
            what,
            place: place.collect(),
            ask: false,
            // The way there is what makes the end of a level worth watching.
            around: Around { before: Duration::from_secs(15), after: AFTER },
            at_least: 1,
        })
    }
}

/// Looks for the game in every library that this Steam folder knows of.
pub fn find(steam: &Path) -> Option<Install> {
    // One without Geode is still worth finding, to say that it's missing.
    steam::find(steam, STEAM_ID, |game| geode(game).is_some())
        .or_else(|| steam::find(steam, STEAM_ID, |_| true))
}

/// Geode's own folder, next to the game's program. `None` if Geode isn't installed.
pub fn geode(game: &Install) -> Option<PathBuf> {
    let mac = game.folder.join("Geometry Dash.app/Contents");
    let folder = if mac.is_dir() { mac } else { game.folder.clone() }.join("geode");
    folder.is_dir().then_some(folder)
}

fn mod_file(geode: &Path) -> PathBuf {
    geode.join("mods").join(format!("{MOD_ID}.geode"))
}

/// Tells the mod where to report to. It looks here before every report.
fn address_file(geode: &Path) -> PathBuf {
    geode.join("config").join(MOD_ID).join("address.txt")
}

/// Adds the mod, or replaces another version of it. A game that is open
/// only notices it once it is restarted.
pub fn add_mod(geode: &Path, packed: &[u8], port: u16, secret: &str) -> Result<(), String> {
    let write = |path: &Path, bytes: &[u8]| {
        if fs::read(path).is_ok_and(|old| old == bytes) {
            return Ok(());
        }
        let folder = path.parent().unwrap_or(geode);
        fs::create_dir_all(folder)
            .and_then(|()| fs::write(path, bytes))
            .map_err(|e| format!("{} couldn't be written: {e}", path.display()))
    };
    write(&address_file(geode), format!("{port} {secret}\n").as_bytes())?;
    write(&mod_file(geode), packed)
}

/// Removes what [`add_mod`] added, and nothing else.
pub fn remove_mod(geode: &Path) -> Result<(), String> {
    let address = address_file(geode);
    for path in [&address, &mod_file(geode)] {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                return Err(format!("{} couldn't be removed: {e}", path.display()));
            }
            _ => {}
        }
    }
    // Only if it's empty.
    let _ = address.parent().map(fs::remove_dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(body: &str) -> Option<(What, String)> {
        let report = Report::read(body.as_bytes(), "secret").unwrap();
        report.moment(Instant::now()).map(|m| (m.what, m.place))
    }

    #[test]
    fn keeps_what_is_worth_it() {
        let best = |percent: u32| {
            moment(&format!(
                r#"{{"token":"secret","event":"best","level":"Bloodbath","percent":{percent}}}"#
            ))
        };
        assert_eq!(best(49), None);
        assert_eq!(best(50), Some((What::Best(50), "Bloodbath".into())));
        // Completing a level is reported by itself.
        assert_eq!(best(100), None);
        let complete = r#"{"token":"secret","event":"complete","level":" Stereo\nMadness "}"#;
        assert_eq!(moment(complete), Some((What::Complete, "StereoMadness".into())));
        assert_eq!(moment(r#"{"token":"secret","event":"open"}"#), None);
        assert_eq!(moment(r#"{"token":"secret","event":"coin","coins":3}"#), None);
        let long =
            format!(r#"{{"token":"secret","event":"complete","level":"{}"}}"#, "é".repeat(99));
        assert_eq!(moment(&long).unwrap().1.chars().count(), LONGEST_NAME);
    }

    #[test]
    fn only_reports_with_the_secret_are_read() {
        let open = br#"{"token":"secret","event":"open"}"#;
        assert!(Report::read(open, "secret").is_some());
        for (body, secret) in [
            (&open[..], "other"),
            (br#"{"token":"","event":"open"}"#, ""),
            (b"", "secret"),
            (br#"{"event":"open"}"#, "secret"),
            (br#"{"token":"secret","event":"best","percent":-1}"#, "secret"),
        ] {
            assert!(Report::read(body, secret).is_none());
        }
    }

    #[test]
    fn the_mod_comes_and_goes() {
        let dir = tempfile::tempdir().unwrap();
        let game = Install { folder: dir.path().join("Geometry Dash"), played: true };
        fs::create_dir_all(&game.folder).unwrap();
        assert_eq!(geode(&game), None);
        fs::create_dir(game.folder.join("geode")).unwrap();
        let geode = geode(&game).unwrap();
        fs::create_dir(geode.join("mods")).unwrap();
        fs::write(geode.join("mods/another.geode"), "theirs").unwrap();

        add_mod(&geode, b"one", 1234, "def").unwrap();
        add_mod(&geode, b"two", 1234, "abc").unwrap();
        assert_eq!(fs::read(mod_file(&geode)).unwrap(), b"two");
        let address = geode.join("config/chendagoat.openclip/address.txt");
        assert_eq!(fs::read_to_string(&address).unwrap(), "1234 abc\n");
        for _ in 0..2 {
            remove_mod(&geode).unwrap();
            assert!(!address.parent().unwrap().exists());
            assert_eq!(fs::read_dir(geode.join("mods")).unwrap().count(), 1);
        }
    }

    #[test]
    fn on_a_mac_geode_is_inside_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let game = Install { folder: dir.path().to_owned(), played: true };
        let inside = dir.path().join("Geometry Dash.app/Contents/geode");
        fs::create_dir_all(&inside).unwrap();
        assert_eq!(geode(&game), Some(inside));
    }
}
