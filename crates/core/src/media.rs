use crate::{cloud::files, Error, Result};
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// The ffmpeg command line tool: the one that came with openclip if there is one, else the system's.
#[derive(Debug, Clone)]
pub struct Ffmpeg {
    program: PathBuf,
}

/// How loud the sounds of a recording should be, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Levels {
    /// Or everything, in a recording where the microphone has no track of its own.
    pub game: f32,
    pub microphone: f32,
}

impl Default for Levels {
    fn default() -> Self {
        Self { game: 1.0, microphone: 1.0 }
    }
}

/// What becomes of the sound in a copy.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Sound {
    Same,
    Silent,
    /// Mixed anew, by this filter.
    Mixed(String),
}

impl Sound {
    /// For a recording with this many sound tracks.
    pub(crate) fn new(levels: Levels, tracks: usize) -> Self {
        let level = |l: f32| if l.is_finite() { l.clamp(0.0, 1.0) } else { 1.0 };
        let all = if tracks == SPLIT {
            vec![(1, level(levels.game)), (2, level(levels.microphone))]
        } else {
            vec![(0, level(levels.game))]
        };
        let heard: Vec<_> = all.iter().filter(|(_, l)| *l > 0.0).collect();
        if tracks == 0 || all.iter().all(|(_, l)| *l == 1.0) {
            return Self::Same;
        }
        if heard.is_empty() {
            return Self::Silent;
        }
        let one = |(track, l): &&(i32, f32)| format!("[0:a:{track}]volume={l:.3}");
        Self::Mixed(match heard.as_slice() {
            [only] => format!("{}[sound]", one(only)),
            both => {
                let each = both.iter().map(|s| format!("{}[s{}];", one(s), s.0));
                let names = both.iter().map(|(track, _)| format!("[s{track}]"));
                let mix = "amix=inputs=2:normalize=0[sound]";
                format!("{}{}{mix}", each.collect::<String>(), names.collect::<String>())
            }
        })
    }
}

/// As many tracks as a recording has if the game and the microphone can be told apart: everything,
/// the game, and the microphone.
const SPLIT: usize = 3;

impl Ffmpeg {
    pub fn find() -> Result<Self> {
        let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
        let exe = std::env::current_exe().unwrap_or_default();
        let folder = exe.parent().unwrap_or(Path::new(""));
        [folder.join("tools").join(name), folder.join(name)]
            .into_iter()
            .filter(|p| p.is_file())
            .chain([PathBuf::from(name)])
            .chain(cfg!(target_os = "macos").then(|| PathBuf::from("/opt/homebrew/bin/ffmpeg")))
            .chain(cfg!(target_os = "macos").then(|| PathBuf::from("/usr/local/bin/ffmpeg")))
            .map(|program| Self { program })
            .find(|f| {
                // One that came along is known to work; starting it only to ask takes a while.
                f.program.is_absolute() && f.program.starts_with(folder) && f.program.is_file()
                    || f.command().arg("-version").output().is_ok_and(|o| o.status.success())
            })
            .ok_or(Error::NoFfmpeg)
    }

    /// What ffmpeg has to say about a file: its length, size, and so on.
    pub(crate) fn describe(&self, path: &Path) -> Result<String> {
        // With no output file ffmpeg exits with an error after describing the input.
        let out = self.command().arg("-hide_banner").arg("-i").arg(path).output()?;
        Ok(String::from_utf8_lossy(&out.stderr).into_owned())
    }

    pub fn duration_ms(&self, path: &Path) -> Result<u64> {
        let text = self.describe(path)?;
        parse_duration(&text).ok_or_else(|| Error::Ffmpeg(last_line(&text)))
    }

    /// How many sound tracks a file has.
    pub(crate) fn sound_tracks(&self, path: &Path) -> Result<usize> {
        Ok(count_sounds(&self.describe(path)?))
    }

    /// Whether the game and the microphone can be told apart.
    pub fn is_split(&self, path: &Path) -> Result<bool> {
        Ok(self.sound_tracks(path)? == SPLIT)
    }

    /// Copies one sound track into a file of its own.
    pub(crate) fn extract_sound(&self, input: &Path, output: &Path, track: usize) -> Result<()> {
        self.write_output(output, |cmd, tmp| {
            cmd.arg("-i").arg(input);
            cmd.args(["-map", &format!("0:a:{track}"), "-c", "copy", "-movflags", "+faststart"]);
            cmd.arg(tmp);
        })
    }

    /// Copies `start_ms..end_ms` of `input` into a new file without re-encoding the picture. A copy
    /// has to begin at a keyframe, up to a second earlier. What comes before `start_ms` is marked as
    /// not to be shown, which every common player respects.
    pub fn trim(&self, input: &Path, output: &Path, start_ms: u64, end_ms: u64) -> Result<()> {
        self.cut(input, output, (start_ms, end_ms), &Sound::Same)
    }

    pub(crate) fn cut(
        &self,
        input: &Path,
        output: &Path,
        (start_ms, end_ms): (u64, u64),
        sound: &Sound,
    ) -> Result<()> {
        if end_ms <= start_ms {
            return Err(Error::BadTrim);
        }
        // This is somebody's video, and so may be whatever has taken the name in the meantime.
        let name = |tmp: &Path, output: &Path| files::take_name(tmp, output);
        self.write_named(output, name, |cmd, tmp| {
            cmd.args(["-ss", &seconds(start_ms)])
                .arg("-i")
                .arg(input)
                .args(["-t", &seconds(end_ms - start_ms)]);
            match sound {
                Sound::Same => cmd.args(["-map", "0", "-c", "copy"]),
                Sound::Silent => cmd.args(["-map", "0:v", "-c", "copy"]),
                Sound::Mixed(filter) => cmd
                    .args(["-filter_complex", filter, "-map", "0:v", "-map", "[sound]"])
                    // Always stereo: ffmpeg 9.1 never ends with quiet mono sound at this bitrate.
                    .args(["-c:v", "copy", "-c:a", "aac", "-ac", "2", "-b:a", "192k"]),
            };
            cmd.args(["-movflags", "+faststart"]).arg(tmp);
        })
    }

    /// Writes a small JPEG of about what is seen at `at_ms`.
    pub fn thumbnail(&self, input: &Path, output: &Path, at_ms: u64) -> Result<()> {
        // The next keyframe will do, and is the only frame that has to be decoded. Very short clips
        // may not have one.
        self.draw(input, output, at_ms, true).or_else(|_| self.draw(input, output, at_ms, false))
    }

    fn draw(&self, input: &Path, output: &Path, at_ms: u64, quick: bool) -> Result<()> {
        self.write_output(output, |cmd, tmp| {
            cmd.args(["-threads", "1"]);
            if quick {
                cmd.args(["-skip_frame", "nokey", "-noaccurate_seek"]);
            }
            cmd.args(["-ss", &seconds(at_ms)])
                .arg("-i")
                .arg(input)
                .args(["-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "4"])
                .arg(tmp);
        })
    }

    /// Writes a file that can be made again at any time, and so replaces an older one.
    fn write_output(&self, output: &Path, build: impl FnOnce(&mut Command, &Path)) -> Result<()> {
        self.write_named(output, |tmp, output| fs::rename(tmp, output), build)
    }

    /// Runs ffmpeg into a temporary file, so a failure never leaves half an output behind. `name`
    /// then gives it its own.
    fn write_named(
        &self,
        output: &Path,
        name: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
        build: impl FnOnce(&mut Command, &Path),
    ) -> Result<()> {
        let ext = output.extension().unwrap_or_default().to_string_lossy();
        let tmp = output.with_extension(format!("part.{ext}"));
        let mut cmd = self.background_command();
        cmd.args(["-hide_banner", "-loglevel", "error", "-y"]);
        build(&mut cmd, &tmp);
        let out = cmd.output()?;
        let written = fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        if !out.status.success() || written == 0 {
            let _ = fs::remove_file(&tmp);
            return Err(Error::Ffmpeg(last_line(&String::from_utf8_lossy(&out.stderr))));
        }
        name(&tmp, output).inspect_err(|_| drop(fs::remove_file(&tmp)))?;
        Ok(())
    }

    fn command(&self) -> Command {
        #[allow(unused_mut)]
        let mut cmd = Command::new(&self.program);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        quiet(cmd)
    }

    /// For anything that decodes or copies video: only takes the processor time that a game leaves over.
    pub(crate) fn background_command(&self) -> Command {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
            let mut cmd = Command::new(&self.program);
            cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
            quiet(cmd)
        }
        #[cfg(not(windows))]
        {
            let mut cmd = Command::new("nice");
            cmd.args(["-n", "10"]).arg(&self.program);
            quiet(cmd)
        }
    }
}

fn quiet(mut cmd: Command) -> Command {
    cmd.stdin(Stdio::null());
    cmd
}

pub(crate) fn seconds(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

pub(crate) fn last_line(text: &str) -> String {
    text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no output").trim().to_owned()
}

/// Counts the sound tracks in ffmpeg's description of a file.
fn count_sounds(text: &str) -> usize {
    text.lines()
        .filter(|l| l.trim_start().starts_with("Stream #") && l.contains(": Audio: "))
        .count()
}

/// Reads `Duration: 01:02:03.45` out of ffmpeg's description of a file.
fn parse_duration(text: &str) -> Option<u64> {
    let value = text.split("Duration: ").nth(1)?.split(',').next()?;
    let mut parts = value.trim().split(':');
    let hours: f64 = parts.next()?.parse().ok()?;
    let minutes: f64 = parts.next()?.parse().ok()?;
    let secs: f64 = parts.next()?.parse().ok()?;
    Some(((hours * 3600.0 + minutes * 60.0 + secs) * 1000.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(dir: &Path) -> (Ffmpeg, PathBuf) {
        let ff = Ffmpeg::find().expect("these tests need ffmpeg");
        let path = dir.join("in.mp4");
        let ok = ff
            .command()
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=6:s=320x240:r=30"])
            .args(["-f", "lavfi", "-i", "sine=d=6", "-c:v", "mpeg4", "-g", "30", "-c:a", "aac"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(ok.success());
        (ff, path)
    }

    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration("  Duration: 01:02:03.45, start: 0"), Some(3_723_450));
        assert_eq!(parse_duration("  Duration: N/A, start: 0"), None);
        assert_eq!(parse_duration("no such file"), None);
    }

    #[test]
    fn trims_to_the_chosen_range_and_leaves_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let (ff, input) = sample(dir.path());
        let before = fs::read(&input).unwrap();
        let out = dir.path().join("out.mp4");
        ff.trim(&input, &out, 2_000, 4_000).unwrap();
        let ms = ff.duration_ms(&out).unwrap();
        assert!((1_900..=2_200).contains(&ms), "{ms}");
        assert_eq!(fs::read(&input).unwrap(), before);
    }

    #[test]
    fn a_trim_starts_on_the_very_frame() {
        let dir = tempfile::tempdir().unwrap();
        let (ff, input) = sample(dir.path());
        let out = dir.path().join("out.mp4");
        ff.trim(&input, &out, 2_700, 4_000).unwrap(); // keyframes are at 2 and 3 seconds
        let pictures = |path: &Path| {
            let mut cmd = ff.command();
            let out = cmd.arg("-i").arg(path).args(["-map", "0:v", "-f", "framemd5", "-"]).output();
            let text = String::from_utf8(out.unwrap().stdout).unwrap();
            let lines = text.lines().filter(|l| !l.starts_with('#'));
            lines.map(|l| l.rsplit(',').next().unwrap().to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(pictures(&out)[0], pictures(&input)[81]);
    }

    #[test]
    fn says_how_to_mix() {
        let sound = |game, microphone, tracks| Sound::new(Levels { game, microphone }, tracks);
        assert_eq!(sound(1.0, 1.0, 3), Sound::Same);
        assert_eq!(sound(1.0, 0.0, 1), Sound::Same); // there is no microphone to turn down
        assert_eq!(sound(0.5, 1.0, 0), Sound::Same);
        assert_eq!(sound(0.0, 1.0, 1), Sound::Silent);
        assert_eq!(sound(0.0, 0.0, 3), Sound::Silent);
        assert_eq!(sound(1.0, 0.0, 3), Sound::Mixed("[0:a:1]volume=1.000[sound]".into()));
        assert_eq!(sound(f32::NAN, 2.0, 3), Sound::Same);
    }

    /// A game at 440 Hz that only starts after 3 seconds, and a microphone at 3000 Hz.
    fn split_sample(dir: &Path) -> (Ffmpeg, PathBuf) {
        let (ff, plain) = sample(dir);
        let path = dir.join("split.mp4");
        let sounds = "sine=f=440:d=6,volume=enable='lt(t,3)':volume=0,asplit[g][a];\
                      sine=f=3000:d=6,asplit[m][b];[a][b]amix=normalize=0[all]";
        let ok = ff
            .command()
            .args(["-loglevel", "error", "-i"])
            .arg(plain)
            .args(["-filter_complex", sounds, "-map", "0:v", "-map", "[all]", "-map", "[g]"])
            .args(["-map", "[m]", "-c:v", "copy", "-c:a", "aac", "-ac", "2"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(ok.success());
        (ff, path)
    }

    /// What one of ffmpeg's filters says about a file's sound.
    fn listen(ff: &Ffmpeg, path: &Path, filter: &str) -> String {
        let mut cmd = ff.command();
        let out = cmd.arg("-i").arg(path).args(["-vn", "-af", filter, "-f", "null", "-"]).output();
        String::from_utf8_lossy(&out.unwrap().stderr).into_owned()
    }

    fn loudness(ff: &Ffmpeg, path: &Path, tone: u32) -> f32 {
        let text = listen(ff, path, &format!("bandpass=f={tone}:w=40,volumedetect"));
        let value = text.split("mean_volume: ").nth(1).unwrap();
        value.split(' ').next().unwrap().parse().unwrap()
    }

    #[test]
    fn game_and_microphone_get_the_loudness_that_was_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        let (ff, input) = split_sample(dir.path());
        assert!(ff.is_split(&input).unwrap());
        let out = dir.path().join("out.mp4");
        let cut = |game, microphone| {
            let sound = Sound::new(Levels { game, microphone }, SPLIT);
            let _ = fs::remove_file(&out);
            ff.cut(&input, &out, (2_700, 5_000), &sound).unwrap();
            assert!((2_250..=2_350).contains(&ff.duration_ms(&out).unwrap()));
            (ff.sound_tracks(&out).unwrap(), loudness(&ff, &out, 440), loudness(&ff, &out, 3_000))
        };
        let (tracks, game, microphone) = cut(1.0, 1.0);
        assert_eq!(tracks, SPLIT); // can be changed again later
        let (tracks, same, quiet) = cut(1.0, 0.1);
        assert_eq!(tracks, 1);
        assert!((game - same).abs() < 1.0, "{game} {same}");
        assert!((18.0..22.0).contains(&(microphone - quiet)), "{microphone} {quiet}");
        // A microphone that is off isn't anywhere in the file.
        let (tracks, _, gone) = cut(1.0, 0.0);
        assert_eq!(tracks, 1);
        assert!(gone < microphone - 40.0, "{gone}");
        // The sound that begins at 3 s still does so with the picture of that moment.
        let text = listen(&ff, &out, "silencedetect=noise=-40dB:d=0.1");
        let begins = text.split("silence_end: ").nth(1).unwrap().split(' ').next().unwrap();
        assert!((begins.parse::<f32>().unwrap() - 0.3).abs() < 0.03, "{begins}");
        let before = fs::read(&out).unwrap();
        ff.cut(&input, &out, (0, 1_000), &Sound::Silent).unwrap_err();
        assert!(fs::read(&out).unwrap() == before, "a cut never replaces a file");
        fs::remove_file(&out).unwrap();
        ff.cut(&input, &out, (0, 1_000), &Sound::Silent).unwrap();
        assert_eq!(ff.sound_tracks(&out).unwrap(), 0);

        // The editor plays each on its own, which has to last as long as the picture.
        let alone = dir.path().join("game.m4a");
        ff.extract_sound(&input, &alone, 1).unwrap();
        assert!((5_900..=6_100).contains(&ff.duration_ms(&alone).unwrap()));
        // And it fits in a copy for Discord.
        let sound = Sound::new(Levels { game: 0.0, microphone: 1.0 }, SPLIT);
        let cancel = crate::shrink::Cancel::default();
        ff.shrink(&input, &out, ((2_700, 5_000), &sound), 400_000, &cancel, |_| {}).unwrap();
        assert!(loudness(&ff, &out, 440) < game - 40.0);
    }

    #[test]
    fn rejects_an_empty_or_reversed_range() {
        let dir = tempfile::tempdir().unwrap();
        let (ff, input) = sample(dir.path());
        let out = dir.path().join("out.mp4");
        assert!(matches!(ff.trim(&input, &out, 3_000, 3_000), Err(Error::BadTrim)));
        assert!(matches!(ff.trim(&input, &out, 3_000, 1_000), Err(Error::BadTrim)));
        assert!(!out.exists());
    }

    #[test]
    fn failure_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let (ff, _) = sample(dir.path());
        let bad = dir.path().join("bad.mp4");
        fs::write(&bad, "not a video").unwrap();
        assert!(ff.trim(&bad, &dir.path().join("out.mp4"), 0, 1_000).is_err());
        assert!(ff.duration_ms(&bad).is_err());
        let mut names: Vec<_> =
            fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        names.sort();
        assert_eq!(names, ["bad.mp4", "in.mp4"]);
    }

    #[test]
    fn makes_a_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let (ff, input) = sample(dir.path());
        let out = dir.path().join("t.jpg");
        ff.thumbnail(&input, &out, 1_000).unwrap();
        assert!(fs::read(&out).unwrap().starts_with(&[0xFF, 0xD8]));
        // There is a keyframe every second, so none after the middle of this.
        let short = dir.path().join("short.mp4");
        ff.trim(&input, &short, 2_100, 2_800).unwrap();
        ff.thumbnail(&short, &out, 350).unwrap();
    }
}
