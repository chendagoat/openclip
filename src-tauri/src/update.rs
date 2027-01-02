//! Looks for a newer openclip on GitHub, in the background, and installs it when the person says so.
//! The requests say nothing about this computer or its clips.

use crate::{
    alert,
    app::{self, AppState},
    commands,
    install::{Ready, Way},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};

/// Only for trying out updates: openclip has to be built with it, and then takes releases from there.
const TRIAL: Option<&str> = option_env!("OPENCLIP_TRY_UPDATES_FROM");
const LATEST: &str = match TRIAL {
    Some(trial) => trial,
    None => "https://api.github.com/repos/chendagoat/openclip/releases/latest",
};
const PAGES: &str = match TRIAL {
    Some(trial) => trial,
    None => "https://github.com/chendagoat/openclip/releases/",
};
/// Much more than any of them, so that something broken can't fill the drive.
const LARGEST: u64 = 1_000_000_000;
/// Long enough after opening to stay out of the way of whatever is starting.
const FIRST: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(12 * 60 * 60);
/// After a check that failed. A laptop may only just be looking for its network.
const AGAIN: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Update {
    pub version: String,
    /// The page to get it from.
    #[serde(skip)]
    pub url: String,
    /// What to install, if openclip can do that by itself here.
    #[serde(rename = "installs", serialize_with = "is_some")]
    package: Option<Package>,
}

impl Update {
    pub fn installs(&self) -> bool {
        self.package.is_some()
    }

    /// What the tray's menu calls it, the same as the button in the window.
    pub fn offer(&self) -> String {
        let what = if self.installs() { "Update to" } else { "Get openclip" };
        format!("{what} {}", self.version)
    }
}

/// A file of a release.
#[derive(Debug, Clone, PartialEq)]
struct Package {
    url: String,
    bytes: u64,
    /// Its SHA-256, as GitHub worked it out.
    hash: String,
}

fn is_some<S: serde::Serializer>(package: &Option<Package>, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_bool(package.is_some())
}

/// The parts of GitHub's answer that matter here.
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    /// Older releases have none.
    digest: Option<String>,
}

type Anyhow<T> = Result<T, Box<dyn std::error::Error>>;

pub fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(FIRST);
        // By now the installer that may have opened openclip is done with it.
        let state = app.state::<AppState>();
        let updating = state.updating.lock().unwrap();
        if let (None, Ok(folder)) = (*updating, folder(&app)) {
            let _ = fs::remove_dir_all(folder);
        }
        drop(updating);
        loop {
            app.state::<AppState>().controller.drop_old_copies();
            let mut wait = EVERY;
            if app.state::<AppState>().controller.settings().check_updates {
                if let Err(e) = check(&app) {
                    log::info!("could not check for updates: {e}"); // offline, most likely
                    wait = AGAIN;
                }
            }
            std::thread::sleep(wait);
        }
    });
}

/// Asks once, and returns whether there is a newer version.
pub fn check(app: &AppHandle) -> Anyhow<bool> {
    let way = Way::find();
    let package = way.as_ref().map(Way::package);
    let found = latest()?.and_then(|r| newer(r, env!("CARGO_PKG_VERSION"), package));
    let state = app.state::<AppState>();
    let is_new = found.is_some();
    let changed = {
        let mut known = state.update.lock().unwrap();
        std::mem::replace(&mut *known, found.clone()) != found
    };
    if changed {
        app::changed(app);
    }
    Ok(is_new)
}

/// The latest release, or `None` while there hasn't been one.
fn latest() -> Anyhow<Option<Release>> {
    let agent = agent(|c| c.timeout_global(Some(Duration::from_secs(20))));
    match agent.get(LATEST).header("Accept", "application/vnd.github+json").call() {
        Ok(mut answer) => Ok(Some(answer.body_mut().read_json()?)),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

type Config = ureq::config::ConfigBuilder<ureq::typestate::AgentScope>;

fn agent(set: impl FnOnce(Config) -> Config) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(TRIAL.is_none())
        .user_agent("openclip");
    set(config).build().into()
}

/// For downloads: however long it takes, as long as something arrives.
fn patient() -> ureq::Agent {
    agent(|c| {
        c.timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_per_read(Some(Duration::from_secs(30)))
    })
}

/// Downloads the update, gets it ready, and closes openclip, which then opens as the new one. Sends
/// "updating" with how much has arrived, from 0 to 1.
pub fn install(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let update = state.update.lock().unwrap().clone().ok_or("there is no update")?;
    let (Some(package), Some(way)) = (update.package, Way::find()) else {
        return Err("this openclip can't update itself".into());
    };
    {
        let mut updating = state.updating.lock().unwrap();
        if updating.is_some() {
            return Err("the update is already on its way".into());
        }
        busy(&state)?;
        *updating = Some(0.0);
    }
    app::changed(app);
    let result = get(app, &package).and_then(|file| {
        busy(&state)?;
        *state.updating.lock().unwrap() = Some(1.0);
        let _ = app.emit("updating", 1.0);
        way.prepare(&file)
    });
    let result = result.and_then(|ready| {
        // Once a package is installed there is no way back, so what began meanwhile may end first.
        while matches!(ready, Ready::Done(_)) && busy(&state).is_err() {
            std::thread::sleep(Duration::from_secs(1));
        }
        busy(&state).map(|()| ready)
    });
    match result {
        Ok(ready) => {
            log::info!("closing to become {}", update.version);
            *state.ready.lock().unwrap() = Some(ready);
            app.exit(0);
            Ok(())
        }
        Err(e) => {
            log::warn!("could not update: {e}");
            *state.updating.lock().unwrap() = None;
            app::changed(app);
            Err(e)
        }
    }
}

/// For the tray: installs the update with the window open to show how far it is, or opens the page
/// where openclip can't install it.
pub fn take(app: &AppHandle) {
    let Some(update) = app.state::<AppState>().update.lock().unwrap().clone() else { return };
    if update.installs() {
        app::show_window(app);
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let result =
            if update.installs() { install(&app) } else { commands::open_update(app.clone()) };
        if let Err(e) = result {
            log::warn!("the update from the tray: {e}");
            alert::sound();
            let _ = app.emit("failed", e);
        }
    });
}

/// Puts the new one in place. To be called as openclip closes, once everything is saved.
pub fn finish(ready: Ready, recording: bool) {
    if let Err(e) = ready.finish(recording) {
        log::error!("could not finish the update: {e}");
    }
}

/// What an update must not cut off.
fn busy(state: &AppState) -> Result<(), String> {
    if state.controller.status().session {
        return Err("end your session first, then update".into());
    }
    if state.has_jobs() {
        return Err("something is still being saved or moved. Try again in a moment".into());
    }
    Ok(())
}

fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("update"))
}

/// The downloaded file. One that is there from before is used again.
fn get(app: &AppHandle, package: &Package) -> Result<PathBuf, String> {
    let folder = folder(app)?;
    fs::create_dir_all(&folder).map_err(|e| format!("couldn't make room for it: {e}"))?;
    let file = folder.join(package.url.rsplit('/').next().unwrap_or("update"));
    if is_right(&file, package) {
        return Ok(file);
    }
    let state = app.state::<AppState>();
    download(&patient(), package, &file, |done| {
        *state.updating.lock().unwrap() = Some(done);
        let _ = app.emit("updating", done);
    })?;
    Ok(file)
}

fn is_right(file: &Path, package: &Package) -> bool {
    let hash = || -> io::Result<String> {
        let mut hash = Sha256::new();
        io::copy(&mut File::open(file)?, &mut HashWriter(&mut hash))?;
        Ok(hex(hash))
    };
    fs::metadata(file).is_ok_and(|m| m.len() == package.bytes)
        && hash().is_ok_and(|hash| hash == package.hash)
}

struct HashWriter<'a>(&'a mut Sha256);

impl Write for HashWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Writes the file piece by piece, and leaves nothing behind if it isn't the one that was released.
/// Calls `progress` for every whole percent.
fn download(
    agent: &ureq::Agent,
    package: &Package,
    file: &Path,
    mut progress: impl FnMut(f64),
) -> Result<(), String> {
    let lost = |e: &dyn std::fmt::Display| {
        log::warn!("downloading {}: {e}", package.url);
        "the download stopped. Check your connection and try again".to_owned()
    };
    let mut body = agent.get(&package.url).call().map_err(|e| lost(&e))?.into_body().into_reader();
    let mut fetch = || -> Result<(), String> {
        let full = |e: io::Error| format!("the update couldn't be saved: {e}");
        let mut out = File::create(file).map_err(full)?;
        let (mut hash, mut done, mut percent) = (Sha256::new(), 0, 0);
        let mut piece = vec![0; 64 * 1024];
        loop {
            let n = body.read(&mut piece).map_err(|e| lost(&e))?;
            if n == 0 {
                break;
            }
            done += n as u64;
            if done > package.bytes {
                break; // it can't be the right one
            }
            hash.update(&piece[..n]);
            out.write_all(&piece[..n]).map_err(full)?;
            if done * 100 / package.bytes > percent {
                percent = done * 100 / package.bytes;
                progress(percent as f64 / 100.0);
            }
        }
        out.sync_all().map_err(full)?;
        if done < package.bytes {
            return Err(lost(&"it ended early"));
        }
        if done > package.bytes || hex(hash) != package.hash {
            return Err(
                "the download isn't the file that was released, so nothing was installed".into()
            );
        }
        Ok(())
    };
    let result = fetch();
    if result.is_err() {
        let _ = fs::remove_file(file);
    }
    result
}

/// Only a higher version counts, and only openclip's own releases are ever opened or installed.
fn newer(release: Release, current: &str, package: Option<&str>) -> Option<Update> {
    let version = release.tag_name.trim_start_matches('v').to_owned();
    let is_newer = parse(&version)? > parse(current)?;
    if !is_newer || !release.html_url.starts_with(PAGES) {
        return None;
    }
    let package = release.assets.iter().find(|a| Some(a.name.as_str()) == package).and_then(|a| {
        let hash = a.digest.as_deref()?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let is_whole = hash.len() == 64 && (1..=LARGEST).contains(&a.size);
        let url = format!("{PAGES}download/{}/{}", release.tag_name, a.name);
        is_whole.then_some(Package { url, bytes: a.size, hash })
    });
    Some(Update { version, url: release.html_url, package })
}

fn parse(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let parsed = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(tag: &str, url: &str) -> Option<String> {
        let release = Release { tag_name: tag.into(), html_url: url.into(), assets: Vec::new() };
        newer(release, "0.9.1", Some("a.exe")).map(|u| u.version)
    }

    fn package(answer: &str) -> Option<Package> {
        newer(serde_json::from_str(answer).unwrap(), "0.9.1", Some("a.exe")).unwrap().package
    }

    #[test]
    fn only_a_file_that_can_be_checked_is_installed() {
        let hash = "AB".repeat(32);
        let answer = |digest: &str, name: &str, size: u64| {
            format!(
                r#"{{"tag_name":"v1.0.0","html_url":"{PAGES}tag/v1.0.0",
                "assets":[{{"name":"b.dmg","size":1,"digest":null}},
                {{"name":"{name}","size":{size},"digest":{digest},
                "browser_download_url":"https://example.com/a.exe"}}]}}"#
            )
        };
        let good = format!(r#""sha256:{hash}""#);
        let found = package(&answer(&good, "a.exe", 9)).unwrap();
        // GitHub's own link isn't even read.
        assert_eq!(found.url, format!("{PAGES}download/v1.0.0/a.exe"));
        assert_eq!((found.bytes, found.hash), (9, hash.to_lowercase()));
        for bad in [
            answer("null", "a.exe", 9),
            answer(r#""md5:00""#, "a.exe", 9),
            answer(r#""sha256:00""#, "a.exe", 9),
            answer(&good, "a.exe", 0),
            answer(&good, "a.exe", LARGEST + 1),
            answer(&good, "c.exe", 9),
            format!(r#"{{"tag_name":"v1.0.0","html_url":"{PAGES}tag/v1.0.0"}}"#),
        ] {
            assert_eq!(package(&bad), None, "{bad}");
        }
    }

    #[test]
    fn the_window_only_hears_whether_it_can_be_installed() {
        let package = Package { url: "u".into(), bytes: 1, hash: "h".into() };
        let update = |package| Update { version: "1.0.0".into(), url: "u".into(), package };
        let json = |u: &Update| serde_json::to_string(u).unwrap();
        assert_eq!(json(&update(Some(package))), r#"{"version":"1.0.0","installs":true}"#);
        assert_eq!(json(&update(None)), r#"{"version":"1.0.0","installs":false}"#);
    }

    #[test]
    fn the_tray_installs_whatever_the_window_would() {
        let package = Package { url: "u".into(), bytes: 1, hash: "h".into() };
        let update = |package| Update { version: "1.0.0".into(), url: "u".into(), package };
        let (can, cannot) = (update(Some(package)), update(None));
        assert!(can.installs() && !cannot.installs());
        assert_eq!(can.offer(), "Update to 1.0.0");
        assert_eq!(cannot.offer(), "Get openclip 1.0.0");
    }

    #[test]
    fn a_download_is_whole_and_right_or_gone() {
        let content: Vec<u8> = (0..300_000u32).map(|n| n as u8).collect();
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let address = server.server_addr().to_ip().unwrap();
        let sent = content.clone();
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let answer = match request.url() {
                    "/whole" => tiny_http::Response::from_data(sent.clone()),
                    "/short" => tiny_http::Response::from_data(&sent[..1000]),
                    "/long" => tiny_http::Response::from_data([&sent[..], b"more"].concat()),
                    _ => tiny_http::Response::from_data(vec![0; sent.len()]),
                };
                let _ = request.respond(answer);
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.exe");
        let hash = hex(Sha256::new_with_prefix(&content));
        let try_it = |name: &str| {
            let url = format!("http://{address}/{name}");
            let package = Package { url, bytes: content.len() as u64, hash: hash.clone() };
            let mut steps = Vec::new();
            let result = download(&ureq::agent(), &package, &file, |done| steps.push(done));
            (result, steps, is_right(&file, &package))
        };
        let (result, steps, right) = try_it("whole");
        assert_eq!((result, right, steps.last()), (Ok(()), true, Some(&1.0)));
        assert!(steps.len() <= 100 && steps.is_sorted());
        assert_eq!(fs::read(&file).unwrap(), content);
        for bad in ["short", "long", "other"] {
            let (result, _, right) = try_it(bad);
            assert!(result.is_err() && !right && !file.exists(), "{bad}");
        }
    }

    /// The whole way up to starting the installer, as an older openclip would go it.
    #[test]
    #[ignore = "downloads the latest release from GitHub"]
    fn gets_the_real_release() {
        let update = newer(latest().unwrap().unwrap(), "0.0.1", Some(crate::install::PACKAGE));
        let package = update.unwrap().package.expect("a file for this system");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update");
        download(&patient(), &package, &file, |_| {}).unwrap();
        assert!(is_right(&file, &package));
    }

    #[test]
    fn only_a_higher_version_counts() {
        let page = "https://github.com/chendagoat/openclip/releases/tag/x";
        assert_eq!(found("v0.10.0", page).as_deref(), Some("0.10.0"));
        assert_eq!(found("0.9.2", page).as_deref(), Some("0.9.2"));
        for old in ["v0.9.1", "v0.9.0", "v0.8.9", "nightly", "v1.0", "v1.0.0-beta", ""] {
            assert_eq!(found(old, page), None, "{old}");
        }
    }

    #[test]
    fn never_links_anywhere_else() {
        assert_eq!(found("v2.0.0", "https://example.com/openclip.exe"), None);
        assert_eq!(
            found("v2.0.0", "https://github.com/someone/openclip/releases/tag/v2.0.0"),
            None
        );
    }
}
