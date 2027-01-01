//! Looks for a newer openclip on GitHub, in the background. It only ever tells: downloading and
//! installing stay with the person. The request says nothing about this computer or its clips.

use crate::app::{self, AppState};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::{AppHandle, Manager};

const LATEST: &str = "https://api.github.com/repos/chendagoat/openclip/releases/latest";
const PAGES: &str = "https://github.com/chendagoat/openclip/releases/";
/// Long enough after opening to stay out of the way of whatever is starting.
const FIRST: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(12 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Update {
    pub version: String,
    /// The page to get it from.
    #[serde(skip)]
    pub url: String,
}

/// The parts of GitHub's answer that matter here.
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(FIRST);
        loop {
            app.state::<AppState>().controller.drop_old_copies();
            if app.state::<AppState>().controller.settings().check_updates {
                if let Err(e) = check(&app) {
                    log::info!("could not check for updates: {e}"); // offline, most likely
                }
            }
            std::thread::sleep(EVERY);
        }
    });
}

/// Asks once, and returns whether there is a newer version.
pub fn check(app: &AppHandle) -> Result<bool> {
    let found = latest()?.and_then(|r| newer(r, env!("CARGO_PKG_VERSION")));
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
fn latest() -> Result<Option<Release>> {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent("openclip")
        .build()
        .into();
    match agent.get(LATEST).header("Accept", "application/vnd.github+json").call() {
        Ok(mut answer) => Ok(Some(answer.body_mut().read_json()?)),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Only a higher version counts, and only a link to openclip's own releases is ever opened.
fn newer(release: Release, current: &str) -> Option<Update> {
    let version = release.tag_name.trim_start_matches('v').to_owned();
    let is_newer = parse(&version)? > parse(current)?;
    (is_newer && release.html_url.starts_with(PAGES))
        .then_some(Update { version, url: release.html_url })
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
        let release = Release { tag_name: tag.into(), html_url: url.into() };
        newer(release, "0.9.1").map(|u| u.version)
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
