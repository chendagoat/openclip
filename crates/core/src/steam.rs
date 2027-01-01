//! Finds games in Steam's folders.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// Where a game is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub folder: PathBuf,
    /// Steam has a time at which it was last played.
    pub played: bool,
}

/// Looks for the game with this number in every library that this Steam folder knows of. `is_whole`
/// passes over what is left of one that was moved to another library.
pub fn find(steam: &Path, id: u32, is_whole: impl Fn(&Install) -> bool) -> Option<Install> {
    let text = |path: PathBuf| fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned());
    let libraries = text(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    std::iter::once(steam.to_owned()).chain(values(&libraries, "path").map(PathBuf::from)).find_map(
        |library| {
            let apps = library.join("steamapps");
            let about = text(apps.join(format!("appmanifest_{id}.acf"))).ok()?;
            let folder = apps.join("common").join(values(&about, "installdir").next()?);
            let played = values(&about, "LastPlayed").any(|t| t.parse().is_ok_and(|t: u64| t > 0));
            let game = Install { folder, played };
            (game.folder.is_dir() && is_whole(&game)).then_some(game)
        },
    )
}

/// Every value with this name in one of Steam's own text files, at any depth.
pub(crate) fn values<'a>(text: &str, name: &'a str) -> impl Iterator<Item = String> + 'a {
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
