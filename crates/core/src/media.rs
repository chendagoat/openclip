use crate::{Error, Result};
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

    /// Copies `start_ms..end_ms` of `input` into a new file without re-encoding.
    pub fn trim(&self, input: &Path, output: &Path, start_ms: u64, end_ms: u64) -> Result<()> {
        if end_ms <= start_ms {
            return Err(Error::BadTrim);
        }
        self.write_output(output, |cmd, tmp| {
            cmd.args(["-ss", &seconds(start_ms)])
                .arg("-i")
                .arg(input)
                .args(["-t", &seconds(end_ms - start_ms)])
                .args(["-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero"])
                .args(["-movflags", "+faststart"])
                .arg(tmp);
        })
    }

    /// Writes a small JPEG of the frame at `at_ms`.
    pub fn thumbnail(&self, input: &Path, output: &Path, at_ms: u64) -> Result<()> {
        self.write_output(output, |cmd, tmp| {
            // The nearest keyframe will do, and is the only frame that has to be decoded.
            cmd.args(["-threads", "1", "-skip_frame", "nokey", "-noaccurate_seek"])
                .args(["-ss", &seconds(at_ms)])
                .arg("-i")
                .arg(input)
                .args(["-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "4"])
                .arg(tmp);
        })
    }

    /// Runs ffmpeg into a temporary file, so a failure never leaves half an output behind.
    fn write_output(&self, output: &Path, build: impl FnOnce(&mut Command, &Path)) -> Result<()> {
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
        fs::rename(&tmp, output)?;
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
    }
}
