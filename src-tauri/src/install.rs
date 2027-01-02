//! Puts a newer openclip in the place of this one. Every system has its own way: Windows runs the
//! installer, a Mac swaps the app, and Linux either swaps the AppImage or asks for the password that
//! installing a package takes. Where none of that is possible, the person gets the page instead.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, String>;

/// Turns the recorder on again, because it was on before the update.
pub const RECORDING: &str = "--recording";

/// The file of a release that fits this system. The names are the same for every version.
pub const PACKAGE: &str = if cfg!(windows) {
    "openclip-windows-x64-setup.exe"
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    "openclip-mac-apple-silicon.dmg"
} else if cfg!(target_os = "macos") {
    "openclip-mac-intel.dmg"
} else {
    "openclip-linux.AppImage"
};
/// For Linux that has openclip as a package.
pub const DEB: &str = "openclip-linux-ubuntu.deb";

/// How this openclip was installed. Each system only has some of these.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Way {
    /// The installer, which finds the folder by itself.
    Setup,
    /// This `.app`.
    Bundle(PathBuf),
    /// This AppImage.
    Image(PathBuf),
    Deb,
}

/// An update that is ready. What is left takes a moment and comes after openclip has closed.
#[derive(Debug)]
pub enum Ready {
    Setup(PathBuf),
    /// A new app or AppImage next to the old one.
    Swap {
        new: PathBuf,
        old: PathBuf,
    },
    Done(PathBuf),
}

impl Way {
    /// `None` if openclip can't replace itself, as when it was built by hand or someone else
    /// manages it.
    pub fn find() -> Option<Self> {
        let exe = std::env::current_exe().and_then(|exe| exe.canonicalize()).ok()?;
        Self::of(&exe)
    }

    #[cfg(windows)]
    fn of(exe: &Path) -> Option<Self> {
        exe.parent()?.join("uninstall.exe").is_file().then_some(Self::Setup)
    }

    #[cfg(target_os = "macos")]
    fn of(exe: &Path) -> Option<Self> {
        bundle(exe).filter(|app| can_write_next_to(app)).map(Self::Bundle)
    }

    #[cfg(target_os = "linux")]
    fn of(exe: &Path) -> Option<Self> {
        let var = |name| std::env::var_os(name).map(PathBuf::from);
        if let Some(image) = image(exe, var("APPIMAGE"), var("APPDIR")) {
            return can_write_next_to(&image).then_some(Self::Image(image));
        }
        let has = |program: &str| Path::new("/usr/bin").join(program).is_file();
        let packaged = exe.starts_with("/usr/lib/openclip");
        (packaged && has("pkexec") && has("apt-get")).then_some(Self::Deb)
    }

    pub fn package(&self) -> &'static str {
        if *self == Self::Deb {
            DEB
        } else {
            PACKAGE
        }
    }

    /// Does everything that takes time or can fail while openclip is still open.
    pub fn prepare(&self, package: &Path) -> Result<Ready> {
        let log = package.with_extension("log");
        match self {
            Self::Setup => Ok(Ready::Setup(package.to_owned())),
            Self::Bundle(app) => {
                let new = unpack(package, &beside(app, "new"), &log)?;
                Ok(Ready::Swap { new, old: app.clone() })
            }
            Self::Image(image) => {
                let new = beside(image, "new");
                fs::copy(package, &new).map_err(|e| format!("couldn't copy it: {e}"))?;
                allow_running(&new).map_err(|e| e.to_string())?;
                Ok(Ready::Swap { new, old: image.clone() })
            }
            Self::Deb => {
                let mut apt = Command::new("/usr/bin/pkexec");
                apt.args(["/usr/bin/env", "DEBIAN_FRONTEND=noninteractive", "/usr/bin/apt-get"]);
                run(apt.args(["install", "-y"]).arg(package), &log)?;
                Ok(Ready::Done("/usr/bin/openclip".into()))
            }
        }
    }
}

impl Ready {
    /// Puts it in place and opens it. Has to be the last thing openclip does.
    pub fn finish(self, recording: bool) -> Result<()> {
        let args = if recording { &[RECORDING][..] } else { &[] };
        match self {
            Self::Setup(setup) => {
                let mut setup = Command::new(setup);
                // Shows how far it is, asks nothing, and opens openclip again.
                setup.args(["/P", "/UPDATE", "/R"]);
                if recording {
                    setup.args(["/ARGS", RECORDING]);
                }
                setup.spawn().map(drop).map_err(|e| {
                    // As when a virus scanner has taken it away. Better the old openclip than none.
                    let old =
                        std::env::current_exe().and_then(|o| Command::new(o).args(args).spawn());
                    let old = old.err().map(|e| format!(", nor did openclip: {e}"));
                    format!("the installer didn't start: {e}{}", old.unwrap_or_default())
                })
            }
            Self::Swap { new, old } => {
                // Opens the old one if that's what is still there.
                let swapped = swap(&new, &old);
                open_later(&old, args).and(swapped)
            }
            Self::Done(program) => open_later(&program, args),
        }
    }
}

/// A name that is hidden on Mac and Linux, in the same folder, so that renaming it is all it takes.
fn beside(path: &Path, what: &str) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{what}-{name}"))
}

fn remove(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(_) => Ok(()),
    }
}

/// The old one is only gone once the new one is in its place.
fn swap(new: &Path, old: &Path) -> Result<()> {
    let aside = beside(old, "old");
    remove(&aside).and_then(|()| fs::rename(old, &aside)).map_err(|e| e.to_string())?;
    if let Err(e) = fs::rename(new, old) {
        let _ = fs::rename(&aside, old);
        return Err(e.to_string());
    }
    if let Err(e) = remove(&aside) {
        log::warn!("the old openclip is still at {}: {e}", aside.display());
    }
    Ok(())
}

/// Opens openclip once this one has ended, because two at once would be the same one.
fn open_later(program: &Path, args: &[&str]) -> Result<()> {
    const WAIT: &str = r#"n=0; while kill -0 "$1" 2>/dev/null && [ $n -lt 100 ]; do
        sleep 0.2; n=$((n + 1)); done; shift; exec "$@""#;
    let mut sh = Command::new("/bin/sh");
    sh.args(["-c", WAIT, "sh", &std::process::id().to_string()]);
    if cfg!(target_os = "macos") {
        sh.args(["/usr/bin/open", "-n"]).arg(program);
        if !args.is_empty() {
            sh.arg("--args");
        }
    } else {
        sh.arg(program);
    }
    sh.args(args);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut sh, 0);
    sh.spawn().map(drop).map_err(|e| format!("couldn't open it again: {e}"))
}

/// Takes the app out of a disk image, and makes sure that all of it arrived.
fn unpack(image: &Path, to: &Path, log: &Path) -> Result<PathBuf> {
    let mount = image.with_extension("mounted");
    let detach = || Command::new("/usr/bin/hdiutil").arg("detach").arg(&mount).output();
    let _ = detach(); // left from an update that was cut off
    remove(to).map_err(|e| e.to_string())?;
    let mut attach = Command::new("/usr/bin/hdiutil");
    attach.args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]);
    run(attach.arg(&mount).arg(image), log)?;
    let copied = run(Command::new("/usr/bin/ditto").arg(mount.join("openclip.app")).arg(to), log);
    let _ = detach();
    copied?;
    run(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(to), log)?;
    Ok(to.to_owned())
}

/// Runs a program of the system to its end. What it says goes into a file, so that it can go on if
/// openclip is closed meanwhile.
fn run(command: &mut Command, log: &Path) -> Result<()> {
    let said = fs::File::create(log).map_err(|e| e.to_string())?;
    let status = command.stdout(Stdio::null()).stderr(said).status();
    let status = status.map_err(|e| format!("{:?}: {e}", command.get_program()))?;
    if status.success() {
        return Ok(());
    }
    // The password was asked for, and the person closed that.
    if command.get_program() == "/usr/bin/pkexec" && matches!(status.code(), Some(126 | 127)) {
        return Err("installing it needs your password".into());
    }
    let said = String::from_utf8_lossy(&fs::read(log).unwrap_or_default()).into_owned();
    let why = said.trim().lines().last().unwrap_or("it gave no reason").to_owned();
    log::warn!("{:?}: {said}", command.get_program());
    Err(why)
}

fn allow_running(file: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(file, fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn can_write_next_to(path: &Path) -> bool {
    let test = beside(path, "test");
    let can = fs::write(&test, b"").is_ok();
    let _ = fs::remove_file(test);
    can
}

/// The app that holds this program. macOS runs one that was never moved out of its download from a
/// hidden copy, and replacing that changes nothing.
#[cfg(any(target_os = "macos", test))]
fn bundle(exe: &Path) -> Option<PathBuf> {
    let app = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"))?;
    let hidden = app.components().any(|c| c.as_os_str() == "AppTranslocation");
    (!hidden).then(|| app.to_owned())
}

/// The AppImage that holds this program. The variables may also come from another one that started
/// openclip, such as a terminal.
#[cfg(any(target_os = "linux", test))]
fn image(exe: &Path, image: Option<PathBuf>, folder: Option<PathBuf>) -> Option<PathBuf> {
    let folder = folder?.canonicalize().ok()?;
    image.filter(|_| exe.starts_with(folder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_one_takes_the_place_of_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("openclip.app");
        let new = beside(&old, "new");
        for (app, text) in [(&old, "old"), (&new, "new"), (&beside(&old, "old"), "older")] {
            fs::create_dir(app).unwrap();
            fs::write(app.join("version"), text).unwrap();
        }
        swap(&new, &old).unwrap();
        assert_eq!(fs::read_to_string(old.join("version")).unwrap(), "new");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn without_a_new_one_the_old_one_stays() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("openclip.AppImage");
        fs::write(&old, "old").unwrap();
        assert!(swap(&beside(&old, "new"), &old).is_err());
        assert_eq!(fs::read_to_string(&old).unwrap(), "old");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_mac_app_is_found_unless_it_runs_from_a_hidden_copy() {
        let inside = "openclip.app/Contents/MacOS/openclip";
        let found = |folder: &str| bundle(&Path::new(folder).join(inside));
        assert_eq!(found("/Applications"), Some("/Applications/openclip.app".into()));
        assert_eq!(found("/private/var/folders/x/AppTranslocation/1/d"), None);
        assert_eq!(bundle(Path::new("/usr/local/bin/openclip")), None);
    }

    #[test]
    fn another_programs_appimage_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mounted = dir.path().canonicalize().unwrap();
        let file = Some(PathBuf::from("/home/me/openclip.AppImage"));
        let ours = mounted.join("usr/bin/openclip");
        assert_eq!(image(&ours, file.clone(), Some(mounted.clone())), file);
        assert_eq!(image(Path::new("/usr/bin/openclip"), file.clone(), Some(mounted)), None);
        assert_eq!(image(&ours, file, None), None);
    }

    /// With a real disk image, named in `OPENCLIP_DMG`: the whole way but for opening the app.
    #[test]
    #[ignore = "needs a Mac and a built disk image"]
    fn replaces_a_real_mac_app() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("openclip.app");
        fs::create_dir(&app).unwrap();
        let image = dir.path().join("update.dmg");
        fs::copy(std::env::var("OPENCLIP_DMG").unwrap(), &image).unwrap();
        let ready = Way::Bundle(app.clone()).prepare(&image).unwrap();
        let log = image.with_extension("log");
        let Ready::Swap { new, old } = ready else { panic!("{ready:?}") };
        swap(&new, &old).unwrap();
        run(
            Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&app),
            &log,
        )
        .unwrap();
        assert!(app.join("Contents/MacOS/openclip").is_file());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3, "the app, the image and the log");
    }
}
