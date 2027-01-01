//! Signing in to Google in the system's own browser. openclip never sees the password, and asks only
//! for the files that it makes itself.

use crate::{agent, files::hex, random, wait, Error, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fmt,
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{atomic::AtomicBool, mpsc, Mutex},
    time::{Duration, Instant},
};

/// Files that openclip made, and no others.
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
/// Before it really ends, so that it can't end on the way.
const EARLY: Duration = Duration::from_secs(60);
/// How long someone who connects has to say what they want.
const KNOCK: Duration = Duration::from_secs(5);

/// What openclip is to Google. The secret isn't one: every copy of a program on a computer has it.
#[derive(Clone, Deserialize)]
pub struct Client {
    pub client_id: String,
    pub client_secret: Option<String>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Client")
    }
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
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let back = format!("http://{}", listener.local_addr()?);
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
        let code = wait_for_code(&listener, &state, patience, stop)?;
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
    listener: &TcpListener,
    state: &str,
    patience: Duration,
    stop: &AtomicBool,
) -> Result<String> {
    let until = Instant::now() + patience;
    let (send, answers) = mpsc::channel();
    while Instant::now() < until {
        wait(Duration::ZERO, stop)?;
        match listener.accept() {
            // Anything on this computer can knock here, and one that says nothing must not be in the
            // way of the browser.
            Ok((stream, _)) => {
                let (send, state) = (send.clone(), state.to_owned());
                std::thread::spawn(move || {
                    if let Some(answer) = answer(stream, &state) {
                        let _ = send.send(answer);
                    }
                });
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(e) => return Err(e.into()),
        }
        if let Ok(answer) = answers.recv_timeout(Duration::from_millis(50)) {
            return answer.map_err(Error::SignIn);
        }
    }
    Err(Error::SignIn("nobody signed in".into()))
}

/// What the browser brought back: the code, or why there is none. None if it isn't from the page that
/// openclip opened, which is the only one that knows `state`.
fn answer(mut stream: TcpStream, state: &str) -> Option<std::result::Result<String, String>> {
    stream.set_nonblocking(false).ok()?;
    stream.set_write_timeout(Some(KNOCK)).ok()?;
    let (until, mut head, mut buffer) = (Instant::now() + KNOCK, Vec::new(), [0; 1024]);
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        let left = until.saturating_duration_since(Instant::now());
        // No time at all would mean no limit.
        stream.set_read_timeout(Some(left.max(Duration::from_millis(1)))).ok()?;
        match stream.read(&mut buffer) {
            Ok(n) if n > 0 && head.len() < 16 * 1024 && !left.is_zero() => {
                head.extend_from_slice(&buffer[..n])
            }
            _ => return None,
        }
    }
    let head = String::from_utf8_lossy(&head);
    let query = head.strip_prefix("GET /?").and_then(|rest| rest.split(' ').next());
    let value = |name: &str| {
        query?.split('&').find_map(|pair| unescape(pair.strip_prefix(name)?.strip_prefix('=')?))
    };
    let mut reply = |status: &str, text: &str| {
        let length = text.len();
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
             Content-Length: {length}\r\nConnection: close\r\n\r\n{text}"
        );
    };
    if value("state").as_deref() != Some(state) {
        reply("404 Not Found", "");
        return None;
    }
    Some(match (value("code"), value("error")) {
        (Some(code), None) => {
            reply("200 OK", "openclip is connected. You can close this page.");
            Ok(code)
        }
        (_, error) => {
            reply("200 OK", "openclip isn't connected. You can close this page.");
            Err(error.unwrap_or_else(|| "no answer".into()))
        }
    })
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
    fn a_silent_visitor_is_not_in_the_way() {
        let google = Google::start();
        let mut visitors = Vec::new();
        let started = Instant::now();
        let patience = Duration::from_secs(20);
        let signed_in =
            SignIn::start(client(), google.sign_in(), patience, &AtomicBool::new(false), |url| {
                let back = unescape(url.split("redirect_uri=").nth(1).unwrap()).unwrap();
                let address = back.trim_start_matches("http://").split('&').next().unwrap();
                for says in ["", "POST / HTTP/1.1\r\nContent-Length: 1000000\r\n\r\n"] {
                    let mut visitor = TcpStream::connect(address).unwrap();
                    visitor.write_all(says.as_bytes()).unwrap();
                    visitors.push(visitor);
                }
                google.browser(url, "code=the+code");
            });
        assert!(signed_in.is_ok() && started.elapsed() < KNOCK);
    }

    #[test]
    fn a_silent_google_does_not_hold_everything_up() {
        let google = Google::start();
        let sign_in = sign_in(&google, "code=the+code").unwrap();
        google.lock().silent_token = true;
        sign_in.refused(&sign_in.token().unwrap());
        assert!(matches!(sign_in.token(), Err(Error::Unreachable(_))));
        sign_in.token().unwrap();
    }

    #[test]
    fn secrets_stay_out_of_messages() {
        let client = Client { client_id: "a".into(), client_secret: Some("b".into()) };
        assert_eq!(format!("{client:?}"), "Client");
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
