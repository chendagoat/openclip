//! What openclip knows about Counter-Strike 2. The game reports its state to programs on the same
//! computer that ask for it with a small file in its folder. This reads those reports, and finds
//! that folder.

use crate::highlights::Kill;
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

/// The number that Steam knows the game by.
const STEAM_ID: u32 = 730;
/// The file openclip adds to the game's `cfg` folder. The game only reads ones that start like this.
pub const CONFIG_NAME: &str = "gamestate_integration_openclip.cfg";
/// What the library calls the game.
pub const NAME: &str = "Counter-Strike 2";
/// The mode that openclip asks about before it keeps the highlights.
pub const DEATHMATCH: &str = "deathmatch";

/// The parts of a report that matter here. Any of them may be missing, as in the game's menu.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Report {
    auth: Auth,
    /// The account that the game runs under.
    provider: Account,
    map: Option<Map>,
    /// Whoever is on screen, which is someone else while spectating.
    player: Option<Player>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Auth {
    token: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Account {
    steamid: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Map {
    name: String,
    phase: String,
    mode: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Player {
    steamid: String,
    match_stats: Option<Stats>,
}

#[derive(Debug, Deserialize)]
struct Stats {
    kills: i64,
}

impl Report {
    /// Reads a report, or returns `None` if it's damaged or doesn't carry openclip's own secret.
    pub fn read(body: &[u8], secret: &str) -> Option<Self> {
        let report: Self = serde_json::from_slice(body).ok()?;
        (!secret.is_empty() && report.auth.token == secret).then_some(report)
    }

    /// The map and the player's own kills, if this is about them in a match that counts.
    fn own_kills(&self) -> Option<(&Map, i64)> {
        let (map, player) = (self.map.as_ref()?, self.player.as_ref()?);
        let own = !player.steamid.is_empty() && player.steamid == self.provider.steamid;
        // The kill that ends a match can arrive together with its end.
        let counts = matches!(map.phase.as_str(), "live" | "intermission" | "gameover");
        (own && counts).then_some((map, player.match_stats.as_ref()?.kills))
    }
}

/// Finds kills by comparing each report's count with the one before. The game never says "a kill".
#[derive(Debug, Default)]
pub struct Detector {
    /// The map and the kills on it. `None` while there is nothing to compare with.
    last: Option<(String, i64)>,
}

impl Detector {
    /// The kills that happened since the last report. `at` is when this one arrived.
    pub fn kills(&mut self, report: &Report, at: Instant) -> Vec<Kill> {
        let Some((map, now)) = report.own_kills() else {
            // Also while spectating: a grenade that kills after the player has died shows up only
            // when they are back, and by then nobody knows when that was.
            self.last = None;
            return Vec::new();
        };
        let before = self.last.replace((map.name.clone(), now));
        let new = match before {
            Some((name, before)) if name == map.name => now.saturating_sub(before).max(0),
            _ => 0,
        };
        // More than a whole lobby between two reports isn't a count of kills.
        let new = usize::try_from(new).unwrap_or(0).min(64);
        vec![Kill { at, map: map_title(&map.name), mode: map.mode.clone() }; new]
    }
}

/// Turns the game's name for a map into the one people use: "de_mirage" into "Mirage".
fn map_title(name: &str) -> String {
    // Maps from the workshop come as "workshop/123456/de_cache".
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let name = match name.split_once('_') {
        Some((kind, rest)) if kind.len() == 2 && !rest.is_empty() => rest,
        _ => name,
    };
    if name == "dust2" {
        return "Dust II".into();
    }
    let word = |w: &str| {
        let mut letters = w.chars();
        letters.next().map(|first| first.to_uppercase().chain(letters).collect::<String>())
    };
    name.split('_').filter_map(word).collect::<Vec<_>>().join(" ")
}

/// What goes into [`CONFIG_NAME`]: where to report to, and only what openclip needs to hear.
pub fn config(port: u16, secret: &str) -> String {
    format!(
        r#""openclip"
{{
    "uri" "http://127.0.0.1:{port}/"
    "timeout" "5.0"
    "buffer" "0.1"
    "throttle" "0.1"
    "heartbeat" "10.0"
    "auth"
    {{
        "token" "{secret}"
    }}
    "data"
    {{
        "provider" "1"
        "map" "1"
        "player_id" "1"
        "player_match_stats" "1"
    }}
}}
"#
    )
}

/// Where the game is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    /// The folder it reads its settings from.
    pub cfg: PathBuf,
    /// Steam has a time at which it was last played.
    pub played: bool,
}

/// Looks for the game in every library that this Steam folder knows of.
pub fn find(steam: &Path) -> Option<Game> {
    let text = |path: PathBuf| fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned());
    let libraries = text(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    std::iter::once(steam.to_owned()).chain(values(&libraries, "path").map(PathBuf::from)).find_map(
        |library| {
            let apps = library.join("steamapps");
            let about = text(apps.join(format!("appmanifest_{STEAM_ID}.acf"))).ok()?;
            let folder = values(&about, "installdir").next()?;
            let cfg = apps.join("common").join(folder).join("game/csgo/cfg");
            let played = values(&about, "LastPlayed").any(|t| t.parse().is_ok_and(|t: u64| t > 0));
            cfg.is_dir().then_some(Game { cfg, played })
        },
    )
}

/// Every value with this name in one of Steam's own text files, at any depth.
fn values<'a>(text: &str, name: &'a str) -> impl Iterator<Item = String> + 'a {
    let mut pairs = Vec::new();
    let mut key: Option<String> = None;
    let mut letters = text.chars();
    while let Some(c) = letters.next() {
        match c {
            '"' => {
                let mut word = String::new();
                while let Some(c) = letters.next().filter(|&c| c != '"') {
                    word.extend(if c == '\\' { letters.next() } else { Some(c) });
                }
                match key.take() {
                    Some(key) => pairs.push((key, word)),
                    None => key = Some(word),
                }
            }
            // What came before was the name of a section.
            '{' | '}' => key = None,
            _ => {}
        }
    }
    pairs.into_iter().filter(move |(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "76561190000000001";
    const FRIEND: &str = "76561190000000002";

    fn on(map: &str, phase: &str, who: &str, kills: i64) -> String {
        format!(
            r#"{{"provider":{{"name":"Counter-Strike: Global Offensive","appid":730,"steamid":"{ME}"}},
            "map":{{"mode":"competitive","name":"{map}","phase":"{phase}","round":3}},
            "player":{{"steamid":"{who}","name":"someone","match_stats":{{"kills":{kills},"deaths":1}}}},
            "auth":{{"token":"secret"}}}}"#
        )
    }

    fn live(kills: i64) -> String {
        on("de_mirage", "live", ME, kills)
    }

    /// How many kills each of these reports brings.
    fn kills(reports: &[String]) -> Vec<usize> {
        let mut detector = Detector::default();
        let read = |r: &String| Report::read(r.as_bytes(), "secret").unwrap();
        reports.iter().map(|r| detector.kills(&read(r), Instant::now()).len()).collect()
    }

    #[test]
    fn counts_the_players_own_kills() {
        assert_eq!(kills(&[live(6), live(7), live(7), live(9)]), [0, 1, 0, 2]);
    }

    #[test]
    fn a_kill_says_when_and_where() {
        let (mut detector, at) = (Detector::default(), Instant::now());
        let mut hear =
            |r: String| detector.kills(&Report::read(r.as_bytes(), "secret").unwrap(), at);
        hear(live(0));
        let kill = Kill { at, map: "Mirage".into(), mode: "competitive".into() };
        assert_eq!(hear(live(1)), [kill]);
    }

    #[test]
    fn spectating_brings_no_kills() {
        let friend = |kills| on("de_mirage", "live", FRIEND, kills);
        assert_eq!(kills(&[live(7), friend(15), friend(16), live(7), live(8)]), [0, 0, 0, 0, 1]);
        // A grenade got one in the meantime, but nobody knows when.
        assert_eq!(kills(&[live(7), friend(15), live(8), live(9)]), [0, 0, 0, 1]);
    }

    #[test]
    fn warmup_does_not_count() {
        let warmup = |kills| on("de_mirage", "warmup", ME, kills);
        assert_eq!(kills(&[warmup(4), warmup(5), live(0), live(1)]), [0, 0, 0, 1]);
        assert_eq!(kills(&[warmup(5), live(5), live(6)]), [0, 0, 1]);
    }

    #[test]
    fn the_first_count_of_a_match_is_where_it_starts() {
        assert_eq!(kills(&[live(12), live(13)]), [0, 1]);
        assert_eq!(kills(&[live(20), live(0), live(1)]), [0, 0, 1]);
        let other = |kills| on("de_nuke", "live", ME, kills);
        assert_eq!(kills(&[live(3), other(5), other(6)]), [0, 0, 1]);
    }

    #[test]
    fn breaks_and_the_end_of_a_match_count() {
        let at = |phase: &str, kills| on("de_mirage", phase, ME, kills);
        assert_eq!(kills(&[live(1), at("intermission", 2), at("gameover", 3)]), [0, 1, 1]);
        assert_eq!(kills(&[live(1), at("something new", 2), live(2)]), [0, 0, 0]);
    }

    #[test]
    fn the_menu_and_missing_parts_are_no_trouble() {
        for report in [
            r#"{"auth":{"token":"secret"}}"#.to_owned(),
            format!(r#"{{"auth":{{"token":"secret"}},"provider":{{"steamid":"{ME}"}},"player":{{"steamid":"{ME}"}}}}"#),
            r#"{"auth":{"token":"secret"},"map":{"name":"de_nuke","phase":"live"},"player":{"match_stats":{"kills":3}}}"#.to_owned(),
        ] {
            assert_eq!(kills(&[live(1), report, live(2), live(3)]), [0, 0, 0, 1]);
        }
    }

    #[test]
    fn absurd_counts_do_no_harm() {
        assert_eq!(kills(&[live(i64::MIN), live(i64::MAX), live(-5), live(1)]), [0, 64, 0, 6]);
    }

    #[test]
    fn only_reports_with_the_secret_are_read() {
        let report = live(1);
        assert!(Report::read(report.as_bytes(), "secret").is_some());
        assert!(Report::read(report.as_bytes(), "another").is_none());
        assert!(Report::read(b"{}", "secret").is_none());
        assert!(Report::read(b"{}", "").is_none());
        for damaged in [&b"{"[..], b"", b"[]", b"\xff\xfe", br#"{"auth":{"token":5}}"#] {
            assert!(Report::read(damaged, "secret").is_none());
        }
    }

    #[test]
    fn maps_read_the_way_people_say_them() {
        for (name, title) in [
            ("de_mirage", "Mirage"),
            ("de_dust2", "Dust II"),
            ("cs_office", "Office"),
            ("ar_pool_day", "Pool Day"),
            ("workshop/3070284539/de_cache", "Cache"),
            ("aim_redline", "Aim Redline"),
            ("somewhere", "Somewhere"),
            ("de_", "De"),
            ("", ""),
        ] {
            assert_eq!(map_title(name), title, "{name}");
        }
    }

    #[test]
    fn asks_the_game_for_no_more_than_it_needs() {
        let text = config(31730, "abc");
        assert!(text.contains(r#""uri" "http://127.0.0.1:31730/""#));
        assert_eq!(values(&text, "token").collect::<Vec<_>>(), ["abc"]);
        let asked = text.split("\"data\"").nth(1).unwrap();
        assert_eq!(asked.matches("\"1\"").count(), 4);
        for part in ["provider", "map", "player_id", "player_match_stats"] {
            assert_eq!(values(asked, part).collect::<Vec<_>>(), ["1"]);
        }
    }

    /// Installs the game into a Steam library the way Steam does.
    fn install(library: &Path, last_played: &str) -> PathBuf {
        let cfg = library.join("steamapps/common/Counter-Strike Global Offensive/game/csgo/cfg");
        fs::create_dir_all(&cfg).unwrap();
        let about = format!(
            "\"AppState\"\n{{\n\t\"appid\"\t\t\"730\"\n\t\"installdir\"\t\t\"Counter-Strike Global Offensive\"\n\t\"LastPlayed\"\t\t\"{last_played}\"\n}}\n"
        );
        fs::write(library.join("steamapps/appmanifest_730.acf"), about).unwrap();
        cfg
    }

    fn know(steam: &Path, library: &Path) {
        fs::create_dir_all(steam.join("steamapps")).unwrap();
        let path = library.to_str().unwrap().replace('\\', "\\\\");
        let text = format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{path}\"\n\t\t\"label\"\t\t\"path\"\n\t\t\"apps\"\n\t\t{{\n\t\t\t\"730\"\t\t\"1\"\n\t\t}}\n\t}}\n}}\n");
        fs::write(steam.join("steamapps/libraryfolders.vdf"), text).unwrap();
    }

    #[test]
    fn finds_the_game_in_any_library() {
        let dir = tempfile::tempdir().unwrap();
        let (steam, other) = (dir.path().join("Steam"), dir.path().join("Jeux vidéo"));
        assert_eq!(find(&steam), None);
        know(&steam, &other);
        assert_eq!(find(&steam), None);
        let cfg = install(&other, "1767200000");
        assert_eq!(find(&steam), Some(Game { cfg, played: true }));
        let cfg = install(&steam, "0");
        assert_eq!(find(&steam), Some(Game { cfg, played: false }));
    }

    #[test]
    fn damaged_steam_files_mean_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("steamapps");
        install(dir.path(), "1767200000");
        for about in ["", "\"installdir", "{{{\"\\", "\"installdir\" { \"LastPlayed\" }"] {
            fs::write(apps.join("appmanifest_730.acf"), about).unwrap();
            assert_eq!(find(dir.path()), None);
        }
        // Left behind when the game was removed.
        install(dir.path(), "1767200000");
        fs::remove_dir_all(apps.join("common")).unwrap();
        assert_eq!(find(dir.path()), None);
    }
}
