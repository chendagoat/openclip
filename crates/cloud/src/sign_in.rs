//! Signing in to Google in the system's own browser. openclip never sees the password, and asks only
//! for the files that it makes itself.

use crate::{agent, files::hex, random, wait, Error, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fmt,
    sync::{atomic::AtomicBool, Mutex},
    time::{Duration, Instant},
};
use tiny_http::{Header, Response, Server};

/// Files that openclip made, and no others.
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
/// Before it really ends, so that it can't end on the way.
const EARLY: Duration = Duration::from_secs(60);

/// What openclip is to Google. The secret isn't one: every copy of a program on a computer has it.
#[derive(Debug, Clone, Deserialize)]
pub struct Client {
    pub client_id: String,
    pub client_secret: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Addresses {
    pub sign_in: String,
    pub token: String,
}

impl Default for Addresses {
    fn default() -> Self {
        Self {
            sign_in: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
        }
    }
}

pub struct SignIn {
    client: Client,
    addresses: Addresses,
    agent: ureq::Agent,
    /// What the sign-in is renewed with.
    refresh: String,
    access: Mutex<Access>,
}

/// Tokens stay out of every message.
impl fmt::Debug for SignIn {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("SignIn")
    }
}

#[derive(Clone)]
struct Access {
    token: String,
    until: Instant,
}

#[derive(Deserialize)]
struct Answer {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
}

#[derive(Deserialize, Default)]
struct Problem {
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
}

impl SignIn {
    /// Opens the browser with `open` and waits until the player is done there.
    pub fn start(
        client: Client,
        addresses: Addresses,
        patience: Duration,
        stop: &AtomicBool,
        open: impl FnOnce(&str),
    ) -> Result<Self> {
        let server = Server::http("127.0.0.1:0").map_err(std::io::Error::other)?;
        let port = server.server_addr().to_ip().expect("bound to an IP address").port();
        let back = format!("http://127.0.0.1:{port}");
        let verifier = URL_SAFE_NO_PAD.encode(random::<32>()?);
        let state = hex(&random::<16>()?);
        open(&format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={state}\
             &code_challenge={}&code_challenge_method=S256&access_type=offline&prompt=consent",
            addresses.sign_in,
            escape(&client.client_id),
            escape(&back),
            escape(SCOPE),
            URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier)),
        ));
        let code = wait_for_code(&server, &state, patience, stop)?;
        let form = [
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("code_verifier", &verifier),
            ("redirect_uri", &back),
        ];
        let agent = agent();
        let answer = ask(&agent, &client, &addresses, &form)?;
        let refresh = answer.refresh_token.clone();
        let refresh = refresh.ok_or_else(|| Error::SignIn("it can't be renewed".into()))?;
        Ok(Self { client, addresses, agent, refresh, access: Mutex::new(answer.into()) })
    }

    /// What to show the cloud, renewed if it has to be.
    pub fn token(&self) -> Result<String> {
        let mut access = self.access.lock().unwrap();
        if access.until <= Instant::now() {
            let form = [("grant_type", "refresh_token"), ("refresh_token", self.refresh.as_str())];
            *access = ask(&self.agent, &self.client, &self.addresses, &form)?.into();
        }
        Ok(access.token.clone())
    }

    /// The cloud didn't take this one. Another thread may have renewed it since.
    pub fn refused(&self, token: &str) {
        let mut access = self.access.lock().unwrap();
        if access.token == token {
            access.until = Instant::now();
        }
    }
}

impl From<Answer> for Access {
    fn from(answer: Answer) -> Self {
        let lasts = Duration::from_secs(answer.expires_in).saturating_sub(EARLY);
        Self { token: answer.access_token, until: Instant::now() + lasts }
    }
}

fn ask(
    agent: &ureq::Agent,
    client: &Client,
    addresses: &Addresses,
    form: &[(&str, &str)],
) -> Result<Answer> {
    let mut form = form.to_vec();
    form.push(("client_id", &client.client_id));
    if let Some(secret) = &client.client_secret {
        form.push(("client_secret", secret));
    }
    let unreachable = |e: ureq::Error| Error::Unreachable(e.to_string());
    let mut answer = agent.post(&addresses.token).send_form(form).map_err(unreachable)?;
    match answer.status().as_u16() {
        200 => answer.body_mut().read_json().map_err(unreachable),
        429 | 500.. => Err(Error::Unreachable(answer.status().to_string())),
        _ => {
            let problem: Problem = answer.body_mut().read_json().unwrap_or_default();
            Err(Error::SignIn(format!("{} {}", problem.error, problem.error_description)))
        }
    }
}

fn wait_for_code(
    server: &Server,
    state: &str,
    patience: Duration,
    stop: &AtomicBool,
) -> Result<String> {
    let until = Instant::now() + patience;
    while Instant::now() < until {
        wait(Duration::ZERO, stop)?;
        let Some(request) = server.recv_timeout(Duration::from_millis(100))? else { continue };
        let url = request.url().to_owned();
        let value = |name: &str| {
            let (_, query) = url.split_once('?')?;
            query.split('&').find_map(|pair| unescape(pair.strip_prefix(name)?.strip_prefix('=')?))
        };
        // Anything on this computer can knock here. Only the page that openclip opened knows this.
        if value("state").as_deref() != Some(state) {
            let _ = request.respond(Response::empty(404));
            continue;
        }
        let (text, result) = match (value("code"), value("error")) {
            (Some(code), None) => ("openclip is connected. You can close this page.", Ok(code)),
            (_, error) => (
                "openclip isn't connected. You can close this page.",
                Err(Error::SignIn(error.unwrap_or_else(|| "no answer".into()))),
            ),
        };
        let html = Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap();
        let _ = request.respond(Response::from_string(text).with_header(html));
        return result;
    }
    Err(Error::SignIn("nobody signed in".into()))
}

pub(crate) fn escape(text: &str) -> String {
    let plain = |b: &u8| b.is_ascii_alphanumeric() || b"-._~".contains(b);
    text.bytes()
        .map(|b| if plain(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

pub(crate) fn unescape(text: &str) -> Option<String> {
    let (mut bytes, mut rest) = (Vec::new(), text.as_bytes());
    while let [first, more @ ..] = rest {
        rest = more;
        bytes.push(match first {
            b'+' => b' ',
            b'%' => {
                let code = std::str::from_utf8(rest.get(..2)?).ok()?;
                rest = &rest[2..];
                u8::from_str_radix(code, 16).ok()?
            }
            b => *b,
        });
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pretend::Google;

    fn client() -> Client {
        Client { client_id: "the app".into(), client_secret: None }
    }

    fn sign_in(google: &Google, answer: &'static str) -> Result<SignIn> {
        let patience = Duration::from_secs(if answer.is_empty() { 1 } else { 10 });
        SignIn::start(client(), google.sign_in(), patience, &AtomicBool::new(false), |url| {
            google.browser(url, answer);
        })
    }

    #[test]
    fn signs_in_and_renews() {
        let google = Google::start();
        let sign_in = sign_in(&google, "code=the+c%6Fde").unwrap();
        let first = sign_in.token().unwrap();
        assert_eq!(sign_in.token().unwrap(), first);
        sign_in.refused("an older one");
        assert_eq!(sign_in.token().unwrap(), first);
        sign_in.refused(&first);
        assert_ne!(sign_in.token().unwrap(), first);
        assert_eq!(format!("{sign_in:?}"), "SignIn");
    }

    #[test]
    fn says_why_nobody_is_signed_in() {
        let google = Google::start();
        for (answer, why) in [
            ("error=access_denied", "access_denied"),
            ("", "nobody"),
            ("code=wrong", "invalid_grant"),
        ] {
            let error = sign_in(&google, answer).unwrap_err();
            assert!(matches!(&error, Error::SignIn(e) if e.contains(why)), "{error}");
        }
    }

    #[test]
    fn a_withdrawn_sign_in_asks_for_a_new_one() {
        let google = Google::start();
        let sign_in = sign_in(&google, "code=the+code").unwrap();
        google.lock().withdrawn = true;
        sign_in.refused(&sign_in.token().unwrap());
        assert!(matches!(sign_in.token(), Err(Error::SignIn(_))));
    }

    #[test]
    fn stops_waiting_when_told() {
        let google = Google::start();
        let stop = AtomicBool::new(true);
        let result =
            SignIn::start(client(), google.sign_in(), Duration::from_secs(9), &stop, |_| {});
        assert!(matches!(result, Err(Error::Stopped)));
    }

    #[test]
    fn escapes_both_ways() {
        let text = "a b/ü&=%+~";
        assert_eq!(escape(text), "a%20b%2F%C3%BC%26%3D%25%2B~");
        assert_eq!(unescape(&escape(text)).as_deref(), Some(text));
        assert!(unescape("%4").is_none() && unescape("%zz").is_none() && unescape("%FF").is_none());
    }
}
