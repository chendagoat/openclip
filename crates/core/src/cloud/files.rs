//! Names and checksums of copies.

use crate::{shrink::Cancel, stops, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
    time::Duration,
};

/// What a file holds, in the words of every cloud. All of them are worked out from the start,
/// because that can't be done any more once the file is gone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sums {
    pub bytes: u64,
    /// In hexadecimal, small letters, like the next one.
    pub sha256: String,
    /// Google Drive's.
    pub md5: String,
    /// OneDrive's, in base64.
    pub quick_xor: String,
    /// Dropbox's: the SHA-256 of the SHA-256 of each 4 MB.
    pub dropbox: String,
}

pub fn sums(path: &Path, cancel: &Cancel, mut progress: impl FnMut(u64)) -> Result<Sums> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0; BLOCK];
    let (mut sha256, mut md5, mut quick, mut blocks) =
        (Sha256::new(), Md5::new(), QuickXor::default(), Sha256::new());
    let mut bytes = 0;
    loop {
        cancel.check()?;
        // Whole blocks, which is what Dropbox counts in.
        let mut n = 0;
        while n < BLOCK {
            match file.read(&mut buffer[n..])? {
                0 => break,
                more => n += more,
            }
        }
        if n == 0 {
            break;
        }
        let block = &buffer[..n];
        sha256.update(block);
        md5.update(block);
        quick.update(block);
        blocks.update(Sha256::digest(block));
        bytes += n as u64;
        progress(n as u64);
    }
    Ok(Sums {
        bytes,
        sha256: hex(&sha256.finalize()),
        md5: hex(&md5.finalize()),
        quick_xor: STANDARD.encode(quick.finish()),
        dropbox: hex(&blocks.finalize()),
    })
}

const BLOCK: usize = 4 * 1024 * 1024;

/// Microsoft's: a ring of 160 bits, which every byte is laid over 11 bits after the one before, and
/// the length at the end.
#[derive(Default)]
struct QuickXor {
    ring: [u8; 20],
    bytes: u64,
}

impl QuickXor {
    fn update(&mut self, block: &[u8]) {
        let mut bit = (self.bytes % 160) as usize * 11 % 160;
        for byte in block {
            let wide = u16::from(*byte) << (bit % 8);
            self.ring[bit / 8] ^= wide as u8;
            self.ring[(bit / 8 + 1) % 20] ^= (wide >> 8) as u8;
            bit = (bit + 11) % 160;
        }
        self.bytes += block.len() as u64;
    }

    fn finish(mut self) -> [u8; 20] {
        for (at, byte) in self.ring[12..].iter_mut().zip(self.bytes.to_le_bytes()) {
            *at ^= byte;
        }
        self.ring
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
const ID_LENGTH: usize = 10;

/// A name for a clip that no other one gets, on any computer. Ten of these characters are 50 bits.
/// With six, one in twenty players with 10,000 clips would have the same one twice.
pub fn permanent_id() -> Result<String> {
    let mut random = [0; ID_LENGTH];
    getrandom::fill(&mut random).map_err(io::Error::from)?;
    Ok(random.iter().map(|b| LETTERS[usize::from(b % 32)] as char).collect())
}

/// The permanent ID in a file's name, as in "Clip 2027-01-01 18-07-00 [k7f3q9x2mp].mp4".
pub fn id_in(name: &str) -> Option<&str> {
    name.match_indices(" [").find_map(|(at, _)| {
        let (id, after) = name[at + 2..].split_at_checked(ID_LENGTH)?;
        let ours = id.bytes().all(|b| LETTERS.contains(&b));
        let rest = after.strip_prefix(']')?;
        (ours && (rest.starts_with(['.', ' ']) || rest.is_empty())).then_some(id)
    })
}

/// What a copy is called until all of it is there.
pub fn temporary(id: &str) -> String {
    format!(".openclip-{id}.part")
}

/// Whether openclip gave a file that name.
pub fn is_unfinished(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str());
    let id = name.and_then(|n| n.strip_prefix(".openclip-")?.strip_suffix(".part"));
    id.is_some_and(|id| id.len() == ID_LENGTH && id.bytes().all(|b| LETTERS.contains(&b)))
}

/// Whether a name from elsewhere can be used for a file as it is, and in no other folder.
pub fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 200
        && !name.starts_with(['.', ' '])
        && !name.ends_with(['.', ' '])
        && !name.chars().any(|c| c.is_control() || UNWANTED.contains(c))
}

const UNWANTED: &str = "\"*:<>?/\\|";
/// A game's name as a folder. OneDrive refuses some characters, and the window title that the name
/// may come from can hold any.
pub fn folder_name(game: Option<&str>) -> String {
    let clean: String = game
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if UNWANTED.contains(c) { ' ' } else { c })
        .collect();
    let words: Vec<_> = clean.split_whitespace().collect();
    let short: String = words.join(" ").chars().take(60).collect();
    let name = short.trim_matches([' ', '.', '~']);
    if name.is_empty() {
        "Other".into()
    } else {
        name.into()
    }
}

/// Gives a finished download its name, or the next free one, and says which. Never replaces a file.
///
/// A second name for the same file can't be made where there is one already, which is what makes this
/// safe. Drives that have no second names, such as memory cards, get [`reserve`].
pub fn place(temporary: &Path, wanted: &Path) -> io::Result<PathBuf> {
    let stem = wanted.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ending =
        wanted.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for n in 1.. {
        let path = match n {
            1 => wanted.to_owned(),
            _ => wanted.with_file_name(format!("{stem} {n}{ending}")),
        };
        match take_name(temporary, &path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!("there is always a next number")
}

/// Gives a finished file exactly this name. Fails if something else has it, and never replaces it.
pub fn take_name(temporary: &Path, path: &Path) -> io::Result<()> {
    match name(temporary, path) {
        Err(e) if !matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::NotFound) => {
            reserve(temporary, path)
        }
        result => result,
    }
}

fn name(temporary: &Path, path: &Path) -> io::Result<()> {
    stops::here();
    fs::hard_link(temporary, path)?;
    stops::here();
    // If this fails, a second name of the same file is left. The clip has its own already.
    let _ = fs::remove_file(temporary);
    Ok(())
}

/// Takes the name with an empty file, and then replaces only that.
fn reserve(temporary: &Path, path: &Path) -> io::Result<()> {
    OpenOptions::new().write(true).create_new(true).open(path)?;
    let mut tries = 0;
    loop {
        match fs::rename(temporary, path) {
            // On Windows, a virus scanner may be looking at it just now.
            Err(e) if e.kind() == ErrorKind::PermissionDenied && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => {
                let _ = fs::remove_file(path);
                return Err(e);
            }
            Ok(()) => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sums_of(bytes: &[u8]) -> Sums {
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), bytes).unwrap();
        sums(file.path(), &Cancel::default(), |_| ()).unwrap()
    }

    #[test]
    fn checksums_are_what_the_clouds_say() {
        let empty = sums_of(b"");
        assert_eq!(empty.quick_xor, "AAAAAAAAAAAAAAAAAAAAAAAAAAA=");
        let sha = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!((empty.sha256.as_str(), empty.dropbox.as_str()), (sha, sha));
        let abc = sums_of(b"abc");
        assert_eq!(abc.bytes, 3);
        assert_eq!(abc.md5, "900150983cd24fb0d6963f7d28e17f72");
        assert!(abc.sha256.starts_with("ba7816bf") && abc.sha256.ends_with("f20015ad"));
        // One that rclone tests with.
        assert_eq!(sums_of(&[0x4a]).quick_xor, "SgAAAAAAAAAAAAAAAQAAAAAAAAA=");
    }

    /// Bit by bit, as Microsoft describes it, and over the edge of a block.
    #[test]
    fn checksums_hold_over_many_blocks() {
        let bytes: Vec<u8> = (0..BLOCK as u32 + 4321).map(|n| (n * 7 % 253) as u8).collect();
        let mut ring = [false; 160];
        for (n, byte) in bytes.iter().enumerate() {
            (0..8).filter(|b| byte >> b & 1 == 1).for_each(|b| ring[(n * 11 + b) % 160] ^= true);
        }
        let length = bytes.len() as u64;
        (0..64).filter(|b| length >> b & 1 == 1).for_each(|b| ring[96 + b] ^= true);
        let slow: Vec<u8> = ring
            .chunks(8)
            .map(|bits| bits.iter().enumerate().map(|(n, &on)| u8::from(on) << n).sum())
            .collect();
        let sums = sums_of(&bytes);
        assert_eq!(sums.quick_xor, STANDARD.encode(slow));
        let (one, two) = bytes.split_at(BLOCK);
        let both = [Sha256::digest(one), Sha256::digest(two)].concat();
        assert_eq!(sums.dropbox, hex(&Sha256::digest(both)));
    }

    #[test]
    fn stops_when_told_to() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let cancel = Cancel::default();
        cancel.cancel();
        assert!(matches!(sums(file.path(), &cancel, |_| ()), Err(crate::Error::Cancelled)));
    }

    #[test]
    fn finds_the_id_in_a_name() {
        let id = permanent_id().unwrap();
        for name in ["Clip a [ID].mp4", "Clip a [ID] 2.mp4", "Clip [x] [ID].3-abcd.json"] {
            assert_eq!(id_in(&name.replace("ID", &id)), Some(id.as_str()), "{name}");
        }
        for name in ["Clip a.mp4", "Clip [k7f3q9x2m].mp4", "Clip [k7f3q9x2m0].mp4", "a[k7f3q9x2mp]"]
        {
            assert_eq!(id_in(name), None, "{name}");
        }
        assert_eq!(id_in("Clip [ünïcödé ünïcödé]"), None);
    }

    #[test]
    fn names_from_elsewhere_stay_in_their_folder() {
        assert!(is_safe_name("Clip 2027-01-01 18-07-00 highlight 1.mp4"));
        for name in ["", "..", "../a.mp4", r"..\a.mp4", "C:a.mp4", "a\0.mp4", "a.mp4 ", ".hidden"] {
            assert!(!is_safe_name(name), "{name:?}");
        }
    }

    #[test]
    fn games_become_folders_that_every_cloud_takes() {
        for (game, folder) in [
            (Some("Counter-Strike 2"), "Counter-Strike 2"),
            (Some("  Half-Life: Alyx\n"), "Half-Life Alyx"),
            (Some("a/b\\..\\c"), "a b .. c"),
            (Some("..."), "Other"),
            (Some(""), "Other"),
            (None, "Other"),
        ] {
            assert_eq!(folder_name(game), folder);
        }
        assert_eq!(folder_name(Some(&"ü".repeat(200))).chars().count(), 60);
    }

    #[test]
    fn ids_differ() {
        let ids: std::collections::HashSet<_> =
            (0..1000).map(|_| permanent_id().unwrap()).collect();
        assert!(ids.len() == 1000 && ids.iter().all(|id| id.len() == 10));
    }

    #[test]
    fn a_download_takes_the_next_free_name() {
        let dir = tempfile::tempdir().unwrap();
        let wanted = dir.path().join("Clip.mp4");
        for (n, name) in ["Clip.mp4", "Clip 2.mp4", "Clip 3.mp4"].iter().enumerate() {
            let temporary = dir.path().join("x.part");
            fs::write(&temporary, n.to_string()).unwrap();
            assert_eq!(place(&temporary, &wanted).unwrap(), dir.path().join(name));
        }
        assert_eq!(fs::read_to_string(wanted).unwrap(), "0");
    }

    #[test]
    fn a_name_is_free_again_when_the_download_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let (none, wanted) = (dir.path().join("none"), dir.path().join("Clip.mp4"));
        assert!(place(&none, &wanted).is_err() && reserve(&none, &wanted).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn drives_without_second_names_replace_nothing_either() {
        let dir = tempfile::tempdir().unwrap();
        let (temporary, wanted) = (dir.path().join("x.part"), dir.path().join("Clip.mp4"));
        fs::write(&temporary, "new").unwrap();
        reserve(&temporary, &wanted).unwrap();
        fs::write(&temporary, "newer").unwrap();
        let taken = reserve(&temporary, &wanted).unwrap_err();
        assert_eq!(taken.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(wanted).unwrap(), "new");
    }
}
