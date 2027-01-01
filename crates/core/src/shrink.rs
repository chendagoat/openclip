//! Makes a copy of a recording that fits under a file size limit, for sharing.

use crate::{
    media::{last_line, seconds, Ffmpeg, Sound},
    Error, Result,
};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
};

/// Below this many kilobits per second, video turns to mush.
const LEAST_VIDEO_KBPS: u64 = 200;
const AUDIO_KBPS: u64 = 96;
/// What the encoder aims for, out of 100, leaving room for the container and for misjudging.
const AIM: u64 = 95;

/// How to encode to fit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub video_kbps: u64,
    pub audio_kbps: u64,
    /// `None` keeps the recording's own.
    pub height: Option<u32>,
    pub fps: Option<u32>,
}

/// The size and pace of a recording's picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

/// Fits `duration_ms` of video into `bytes`, or `None` if it's too long to look like anything.
pub fn plan(duration_ms: u64, bytes: u64, from: Picture) -> Option<Plan> {
    let total_kbps = bytes * 8 * AIM / 100 / duration_ms.max(1);
    // Short clips can afford better sound.
    let audio_kbps = if total_kbps > 2_000 { 160 } else { AUDIO_KBPS };
    let video_kbps =
        total_kbps.checked_sub(audio_kbps).filter(|&k| k >= LEAST_VIDEO_KBPS)?.min(20_000);

    // Fewer, cleaner pixels look better than many smeared ones.
    let bits_per_pixel = |height: u32, fps: f64| {
        let width = f64::from(from.width) * f64::from(height) / f64::from(from.height.max(1));
        video_kbps as f64 * 1000.0 / (width * f64::from(height) * fps)
    };
    let slower = from.fps.min(30.0);
    let choices = [1440, 1080, 720].map(|h| (h, from.fps)).into_iter().chain([
        (720, slower),
        (540, slower),
        (480, slower),
        (360, slower),
    ]);
    let (height, fps) = std::iter::once((from.height, from.fps))
        .chain(choices)
        .filter(|&(h, _)| h <= from.height)
        .find(|&(h, fps)| bits_per_pixel(h, fps) >= 0.035)
        .unwrap_or((from.height.min(360), slower));
    Some(Plan {
        video_kbps,
        audio_kbps,
        height: (height < from.height).then_some(height),
        fps: (fps < from.fps).then_some(fps.round() as u32),
    })
}

/// Lets another thread stop a job that is running.
#[derive(Debug, Default)]
pub struct Cancel(AtomicBool);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub(crate) fn check(&self) -> Result<()> {
        if self.0.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

impl Ffmpeg {
    /// Writes `range` of `input`, in milliseconds, to `output` in at most `bytes`. `progress` gets
    /// how much is done, from 0 to 1.
    pub(crate) fn shrink(
        &self,
        input: &Path,
        output: &Path,
        (range, sound): ((u64, u64), &Sound),
        bytes: u64,
        cancel: &Cancel,
        progress: impl Fn(f64),
    ) -> Result<()> {
        let length = range.1.checked_sub(range.0).filter(|&l| l > 0).ok_or(Error::BadTrim)?;
        let picture = self.picture(input)?;
        // The encoder rarely misses, and then only slightly, so aiming lower once or twice is enough.
        let mut aim = bytes;
        for _ in 0..3 {
            let plan = plan(length, aim, picture).ok_or(Error::TooLong)?;
            let tmp = output.with_extension("part.mp4");
            let done =
                self.encode(input, &tmp, (range.0, length), (plan, sound), cancel, &progress);
            let size = fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
            if done.is_ok() && size > 0 && size <= bytes {
                fs::rename(&tmp, output).inspect_err(|_| drop(fs::remove_file(&tmp)))?;
                return Ok(());
            }
            let _ = fs::remove_file(&tmp);
            done?;
            if size == 0 {
                return Err(Error::Ffmpeg("it wrote an empty file".into()));
            }
            log::info!("{size} bytes is over {bytes}, trying again");
            aim = aim * bytes / size * 97 / 100;
        }
        Err(Error::TooLong)
    }

    /// Two passes: the first finds out where the detail is, the second spends the bits there.
    fn encode(
        &self,
        input: &Path,
        output: &Path,
        (start, length): (u64, u64),
        (plan, sound): (Plan, &Sound),
        cancel: &Cancel,
        progress: &impl Fn(f64),
    ) -> Result<()> {
        let notes = PassNotes(output.with_extension("pass"));
        // The encoder gives up if the passes don't have exactly the same frames. An even pace, and
        // passing every frame on as it is, makes sure they do.
        let mut filters = vec![match plan.fps {
            Some(fps) => format!("fps={fps}"),
            None => "fps=source_fps".into(),
        }];
        if let Some(height) = plan.height {
            filters.push(format!("scale=-2:{height}"));
        }
        filters.push("format=yuv420p".into());
        // Half the time on a small processor, and a little softer.
        let small = std::thread::available_parallelism().is_ok_and(|n| n.get() <= 4);
        let preset = if small { "faster" } else { "medium" };
        for pass in 1..=2 {
            let mut cmd = self.background_command();
            cmd.args(["-hide_banner", "-loglevel", "error", "-nostats", "-y"])
                .args(["-progress", "pipe:1", "-ss", &seconds(start), "-t", &seconds(length)])
                .arg("-i")
                .arg(input)
                .args(["-map", "0:v:0", "-vf", &filters.join(","), "-fps_mode", "passthrough"])
                .args(["-c:v", "libx264", "-preset", preset, "-profile:v", "high"])
                .args(["-b:v", &format!("{}k", plan.video_kbps)])
                // Only the picture has notes. Newer ffmpegs look for the sound's too.
                .args(["-pass:v", &pass.to_string(), "-passlogfile:v"])
                .arg(&notes.0);
            if pass == 1 {
                cmd.args(["-an", "-f", "null", "-"]);
            } else {
                match sound {
                    Sound::Same => cmd.args(["-map", "0:a:0?"]),
                    Sound::Silent => cmd.arg("-an"),
                    Sound::Mixed(filter) => {
                        cmd.args(["-filter_complex", filter, "-map", "[sound]"])
                    }
                };
                cmd.args(["-c:a", "aac", "-ac", "2", "-b:a", &format!("{}k", plan.audio_kbps)])
                    .args(["-movflags", "+faststart"])
                    .arg(output);
            }
            // The first pass skips the slow parts and takes about a third of the time.
            let (from, share) = if pass == 1 { (0.0, 0.33) } else { (0.33, 0.67) };
            run(cmd, cancel, |ms| {
                progress(from + share * (ms as f64 / length as f64).clamp(0.0, 1.0));
            })?;
        }
        Ok(())
    }

    fn picture(&self, path: &Path) -> Result<Picture> {
        let text = self.describe(path)?;
        parse_picture(&text).ok_or_else(|| Error::Ffmpeg(last_line(&text)))
    }
}

/// Runs ffmpeg, passing on how many milliseconds it has written. Stops it if cancelled.
fn run(mut cmd: std::process::Command, cancel: &Cancel, step: impl Fn(u64)) -> Result<()> {
    cancel.check()?;
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Read apart from the progress, so neither can fill up and hold ffmpeg.
    let mut errors = child.stderr.take().expect("piped");
    let errors = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = errors.read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    });
    // ffmpeg reports twice a second, which is also how soon it hears about a cancel.
    for line in BufReader::new(child.stdout.take().expect("piped")).lines() {
        if let Some(us) = line?.strip_prefix("out_time_us=").and_then(|v| v.parse::<u64>().ok()) {
            step(us / 1000);
        }
        if let Err(e) = cancel.check() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    }
    let ok = child.wait()?.success();
    let errors = errors.join().unwrap_or_default();
    if ok {
        Ok(())
    } else {
        Err(Error::Ffmpeg(last_line(&errors)))
    }
}

/// The encoder's notes between the passes, thrown away afterwards.
struct PassNotes(PathBuf);

impl Drop for PassNotes {
    fn drop(&mut self) {
        for end in ["-0.log", "-0.log.mbtree", "-0.log.temp", "-0.log.mbtree.temp"] {
            let mut name = self.0.clone().into_os_string();
            name.push(end);
            let _ = fs::remove_file(PathBuf::from(name));
        }
    }
}

/// Reads `1920x1080` and `59.94 fps` out of ffmpeg's description of a file.
fn parse_picture(text: &str) -> Option<Picture> {
    let line = text.lines().find(|l| l.contains(" Video: "))?;
    let (width, height) = line.split([' ', ',']).find_map(|word| {
        let (w, h) = word.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?)).filter(|&(w, h): &(u32, u32)| w > 0 && h > 0)
    })?;
    let fps = line.split(", ").find_map(|part| part.strip_suffix(" fps")?.trim().parse().ok());
    Some(Picture { width, height, fps: fps.filter(|&f: &f64| f > 0.0).unwrap_or(60.0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: u64 = 19_000_000;
    const HD: Picture = Picture { width: 1920, height: 1080, fps: 60.0 };

    #[test]
    fn short_clips_keep_their_size_and_long_ones_shrink() {
        let at = |secs: u64| plan(secs * 1000, LIMIT, HD);
        assert_eq!(at(30).map(|p| (p.height, p.fps)), Some((None, None)));
        assert_eq!(at(60).map(|p| (p.height, p.fps)), Some((Some(720), None)));
        assert_eq!(at(180).map(|p| (p.height, p.fps)), Some((Some(540), Some(30))));
        assert!(at(8 * 60).is_some());
        assert_eq!(at(3600), None);
        // An ultrawide screen has more pixels for the same height.
        let wide = Picture { width: 3440, height: 1440, fps: 60.0 };
        assert_eq!(plan(30_000, LIMIT, wide).unwrap().height, Some(720));
    }

    #[test]
    fn every_plan_fits() {
        for secs in 1..=480 {
            let Some(p) = plan(secs * 1000, LIMIT, HD) else { continue };
            assert!((p.video_kbps + p.audio_kbps) * 125 * secs < LIMIT, "{secs} s");
        }
    }

    #[test]
    fn reads_the_picture() {
        let line = "  Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, \
                    bt709, progressive), 1920x1080 [SAR 1:1 DAR 16:9], 20013 kb/s, 59.94 fps, 60 tbr";
        let picture = Picture { width: 1920, height: 1080, fps: 59.94 };
        assert_eq!(parse_picture(line), Some(picture));
        assert_eq!(parse_picture("  Stream #0:1: Audio: aac, 48000 Hz"), None);
    }

    fn sample(dir: &Path) -> (Ffmpeg, PathBuf) {
        let ff = Ffmpeg::find().expect("these tests need ffmpeg");
        let path = dir.join("in.mp4");
        // Noise, because nothing is harder to compress.
        let ok = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i"])
            .arg("testsrc=d=6:s=640x360:r=30,noise=alls=60:allf=t")
            .args(["-f", "lavfi", "-i", "sine=d=6", "-c:v", "mpeg4", "-q:v", "3", "-c:a", "aac"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(ok.success());
        (ff, path)
    }

    #[test]
    fn fits_the_limit_and_leaves_no_scraps() {
        let dir = tempfile::tempdir().unwrap();
        let (ff, input) = sample(dir.path());
        let out = dir.path().join("out.mp4");
        let seen = std::cell::Cell::new(0.0);
        let limit = 400_000;
        assert!(fs::metadata(&input).unwrap().len() > 3 * limit);
        ff.shrink(&input, &out, ((1_000, 5_000), &Sound::Same), limit, &Cancel::default(), |f| {
            assert!((0.0..=1.0).contains(&f));
            seen.set(f);
        })
        .unwrap();
        let size = fs::metadata(&out).unwrap().len();
        assert!((limit / 2..=limit).contains(&size), "{size}");
        assert!((3_900..=4_200).contains(&ff.duration_ms(&out).unwrap()));
        assert!(seen.get() > 0.9);

        // Right up to the end, where the sound may outlast the picture.
        let whole = ff.duration_ms(&input).unwrap();
        ff.shrink(&input, &out, ((0, whole), &Sound::Silent), limit, &Cancel::default(), |_| {})
            .unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn stops_when_cancelled_and_says_when_it_cannot_fit() {
        let dir = tempfile::tempdir().unwrap();
        let (ff, input) = sample(dir.path());
        let out = dir.path().join("out.mp4");
        let cancel = Cancel::default();
        cancel.cancel();
        let result = ff.shrink(&input, &out, ((0, 6_000), &Sound::Same), 400_000, &cancel, |_| {});
        assert!(matches!(result, Err(Error::Cancelled)));
        let result =
            ff.shrink(&input, &out, ((0, 6_000), &Sound::Same), 9_000, &Cancel::default(), |_| {});
        assert!(matches!(result, Err(Error::TooLong)));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
