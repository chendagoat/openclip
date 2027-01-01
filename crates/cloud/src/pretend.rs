//! A pretend Google on this computer, which can fail the way a real one and its network do.

use crate::{
    files::hex,
    sign_in::{unescape, Addresses},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use md5::{Digest, Md5};
use serde_json::{json, Value};
use sha2::Sha256;
use std::{
    collections::{BTreeMap, VecDeque},
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Mutex, MutexGuard,
    },
    time::Duration,
};

/// Much longer than openclip waits in the tests.
const LONG: Duration = Duration::from_secs(8);

const STEP: usize = 256 * 1024;

/// What goes wrong with the next part that is sent.
pub enum Fault {
    /// The line breaks after this many bytes.
    CutAfter(usize),
    /// It arrives, but the answer doesn't.
    NoAnswer,
    Status(u16, &'static str),
    /// Google forgets the upload.
    Forget,
    /// The line is there, but nothing moves on it after this many bytes.
    Silent(usize),
    /// Nothing of it is kept.
    Ignore,
}

#[derive(Default, Clone)]
pub struct Stored {
    pub about: Value,
    pub data: Vec<u8>,
    pub trashed: bool,
    pub shared: bool,
}

#[derive(Default)]
pub struct State {
    pub files: BTreeMap<String, Stored>,
    sessions: BTreeMap<String, (Value, usize, Vec<u8>)>,
    pub faults: VecDeque<Fault>,
    /// Breaks off the next download after this many bytes.
    pub cut_download: Option<usize>,
    /// How often an upload was begun, and the bytes of files that came in.
    pub begun: usize,
    pub came_in: usize,
    pub withdrawn: bool,
    pub silent_token: bool,
    pub silent_download: bool,
    /// How many parts came in, and whether the program should stop at the next one.
    pub parts: usize,
    pub stop: Option<Arc<AtomicBool>>,
    pub page: usize,
    pub account: String,
    challenge: String,
    tokens: usize,
    ids: usize,
}

#[derive(Clone)]
pub struct Google {
    pub address: String,
    state: Arc<Mutex<State>>,
}

struct Request {
    how: String,
    path: String,
    query: String,
    headers: BTreeMap<String, String>,
    from: BufReader<TcpStream>,
}

impl Google {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let google = Self {
            address,
            state: Arc::new(Mutex::new(State {
                page: 1000,
                account: "me".into(),
                ..State::default()
            })),
        };
        let all = google.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let google = all.clone();
                std::thread::spawn(move || google.answer(stream));
            }
        });
        google
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub fn sign_in(&self) -> Addresses {
        let at = |path| format!("{}{path}", self.address);
        Addresses { sign_in: at("/sign-in"), token: at("/token") }
    }

    /// Does what a browser would: goes back to the program with `answer`.
    pub fn browser(&self, url: &str, answer: &str) {
        let (_, query) = url.split_once('?').unwrap();
        let back = value(query, "redirect_uri").unwrap();
        assert_eq!(value(query, "scope").unwrap(), "https://www.googleapis.com/auth/drive.file");
        self.lock().challenge = value(query, "code_challenge").unwrap();
        let state = value(query, "state").unwrap();
        if answer.is_empty() {
            return;
        }
        let answer = answer.to_owned();
        std::thread::spawn(move || {
            // Somebody else knocks first.
            let knock = |query: String| ureq::get(format!("{back}/?{query}")).call();
            assert!(knock("code=evil&state=guessed".into()).is_err());
            let _ = knock(format!("{answer}&state={state}"));
        });
    }

    fn answer(&self, stream: TcpStream) -> Option<()> {
        let mut r = Request::read(stream)?;
        let token = r.headers.get("authorization").cloned().unwrap_or_default();
        let needs_token = r.path != "/token" && !r.path.starts_with("/session/");
        if needs_token && token != format!("Bearer token {}", self.lock().tokens) {
            return r.reply(401, "", &error("authError"));
        }
        let path = r.path.clone();
        let parts: Vec<_> = path.split('/').skip(1).collect();
        let how = r.how.clone();
        match (how.as_str(), parts.as_slice()) {
            ("POST", ["token"]) => self.give_token(r),
            ("PUT", ["session", id]) => self.part(r, id),
            ("POST", ["upload", "drive", "v3", "files"]) => {
                let about: Value = serde_json::from_slice(&r.body()).unwrap();
                let bytes = r.headers["x-upload-content-length"].parse().unwrap();
                let mut state = self.lock();
                let id = about["id"].as_str().unwrap().to_owned();
                if state.files.contains_key(&id) {
                    return r.reply(409, "", &error("fileIdInUse"));
                }
                state.begun += 1;
                let session = format!("{id}-{}", state.begun);
                state.sessions.insert(session.clone(), (about, bytes, Vec::new()));
                r.reply(200, &format!("Location: {}/session/{session}\r\n", self.address), b"{}")
            }
            ("GET", ["drive", "v3", "about"]) => r.json(json!({
                "user": { "emailAddress": "player@example.com", "permissionId": self.lock().account },
                "storageQuota": { "limit": "15000000000", "usage": "5000000000" }
            })),
            ("GET", ["drive", "v3", "files", "generateIds"]) => {
                let mut state = self.lock();
                state.ids += 1;
                r.json(json!({ "ids": [format!("file{}", state.ids)] }))
            }
            ("GET", ["drive", "v3", "files"]) => {
                let query = value(&r.query, "q").unwrap();
                let from = value(&r.query, "pageToken").map_or(0, |t| t.parse().unwrap());
                let state = self.lock();
                let found: Vec<_> = state.files.iter().filter(|(_, f)| fits(f, &query)).collect();
                let some = found.iter().skip(from).take(state.page).map(|(id, f)| shown(id, f));
                let mut answer = json!({ "files": some.collect::<Vec<_>>() });
                if from + state.page < found.len() {
                    answer["nextPageToken"] = json!((from + state.page).to_string());
                }
                r.json(answer)
            }
            ("POST", ["drive", "v3", "files"]) => {
                let about = serde_json::from_slice(&r.body()).unwrap();
                let mut state = self.lock();
                state.ids += 1;
                let id = format!("folder{}", state.ids);
                state.files.insert(id.clone(), Stored { about, ..Stored::default() });
                r.json(json!({ "id": id }))
            }
            (how, ["drive", "v3", "files", id, rest @ ..]) => {
                let body = r.body();
                let mut state = self.lock();
                let cut = if how == "GET" { state.cut_download.take() } else { None };
                let Some(file) = state.files.get_mut(*id) else {
                    return r.reply(404, "", &error("notFound"));
                };
                match (how, rest) {
                    ("GET", []) if r.query == "alt=media" => {
                        if std::mem::take(&mut state.silent_download) {
                            drop(state);
                            r.silent_download();
                            return None;
                        }
                        let file = &state.files[*id];
                        let at: usize =
                            r.headers["range"][6..].trim_end_matches('-').parse().unwrap();
                        r.download(&file.data[at..], cut)
                    }
                    ("GET", []) => r.json(shown(id, file)),
                    ("PATCH", []) => {
                        let wish: Value = serde_json::from_slice(&body).unwrap();
                        file.trashed = wish["trashed"].as_bool().unwrap();
                        r.json(json!({ "id": id }))
                    }
                    ("POST", ["permissions"]) => {
                        file.shared = true;
                        r.json(json!({ "id": "anyoneWithLink" }))
                    }
                    ("DELETE", ["permissions", "anyoneWithLink"]) if file.shared => {
                        file.shared = false;
                        r.reply(204, "", b"")
                    }
                    _ => r.reply(404, "", &error("notFound")),
                }
            }
            _ => r.reply(404, "", &error("unknown")),
        }
    }

    fn give_token(&self, mut r: Request) -> Option<()> {
        let body = String::from_utf8(r.body()).unwrap();
        if std::mem::take(&mut self.lock().silent_token) {
            std::thread::sleep(LONG);
            return None;
        }
        let mut state = self.lock();
        assert_eq!(value(&body, "client_id").unwrap(), "the app");
        let good = match value(&body, "grant_type").unwrap().as_str() {
            "refresh_token" => value(&body, "refresh_token").unwrap() == "renew",
            _ => {
                let verifier = value(&body, "code_verifier").unwrap();
                value(&body, "code").unwrap() == "the code"
                    && URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)) == state.challenge
            }
        };
        if !good || state.withdrawn {
            return r.reply(400, "", br#"{"error":"invalid_grant","error_description":"no"}"#);
        }
        state.tokens += 1;
        let token = format!("token {}", state.tokens);
        r.json(json!({ "access_token": token, "expires_in": 3600, "refresh_token": "renew" }))
    }

    fn part(&self, mut r: Request, session: &str) -> Option<()> {
        let range = r.headers["content-range"].clone();
        let length: usize = r.headers["content-length"].parse().expect("a length");
        let asks = range.starts_with("bytes */");
        let fault = if asks { None } else { self.lock().faults.pop_front() };
        if !asks {
            self.lock().parts += 1;
        }
        let mut body = vec![
            0;
            match fault {
                Some(Fault::CutAfter(n) | Fault::Silent(n)) => n.min(length),
                _ => length,
            }
        ];
        let mut got = 0;
        while got < body.len() {
            match r.from.read(&mut body[got..]) {
                Ok(n) if n > 0 => got += n,
                _ => break, // the program broke off
            }
        }
        body.truncate(got);
        if matches!(fault, Some(Fault::Silent(_))) {
            if let Some(stop) = &self.lock().stop {
                stop.store(true, Relaxed);
            }
            std::thread::sleep(LONG);
            return None;
        }
        if matches!(fault, Some(Fault::Ignore)) {
            body.clear();
        }
        let mut state = self.lock();
        state.came_in += body.len();
        if let Some(Fault::Status(status, reason)) = fault {
            return r.reply(status, "", &error(reason));
        }
        if matches!(fault, Some(Fault::Forget)) {
            state.sessions.remove(session);
        }
        let Some((about, bytes, data)) = state.sessions.get_mut(session) else {
            return r.reply(404, "", b"");
        };
        if !asks {
            let at: usize = range[6..].split_once('-').unwrap().0.parse().unwrap();
            assert_eq!(at, data.len(), "sends what is missing, and nothing else");
            data.extend_from_slice(&body);
        }
        if data.len() == *bytes {
            let id = about["id"].as_str().unwrap().to_owned();
            let file =
                Stored { about: about.clone(), data: std::mem::take(data), ..Stored::default() };
            state.sessions.remove(session);
            state.files.insert(id, file);
            return if matches!(fault, Some(Fault::NoAnswer)) {
                None
            } else {
                r.reply(200, "", b"{}")
            };
        }
        data.truncate(data.len() / STEP * STEP);
        if matches!(fault, Some(Fault::CutAfter(_) | Fault::NoAnswer)) || got < length {
            return None;
        }
        let range = match data.len() {
            0 => String::new(),
            n => format!("Range: bytes=0-{}\r\n", n - 1),
        };
        r.reply(308, &range, b"")
    }
}

impl Request {
    fn read(stream: TcpStream) -> Option<Self> {
        let mut from = BufReader::new(stream);
        let mut line = || {
            let mut line = String::new();
            from.read_line(&mut line).ok()?;
            Some(line.trim_end().to_owned())
        };
        let first = line()?;
        let mut words = first.split(' ');
        let (how, url) = (words.next()?.to_owned(), words.next()?.to_owned());
        let mut headers = BTreeMap::new();
        loop {
            let line = line()?;
            let Some((name, value)) = line.split_once(':') else { break };
            headers.insert(name.to_lowercase(), value.trim().to_owned());
        }
        let (path, query) = url.split_once('?').unwrap_or((&url, ""));
        Some(Self { how, path: path.into(), query: query.into(), headers, from })
    }

    fn body(&mut self) -> Vec<u8> {
        let length = self.headers.get("content-length").map_or(0, |n| n.parse().unwrap());
        let mut body = vec![0; length];
        self.from.read_exact(&mut body).unwrap();
        body
    }

    fn json(self, answer: Value) -> Option<()> {
        self.reply(200, "", answer.to_string().as_bytes())
    }

    fn reply(mut self, status: u16, headers: &str, body: &[u8]) -> Option<()> {
        let length = body.len();
        let head = format!(
            "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n{headers}\r\n"
        );
        self.from.get_mut().write_all(&[head.as_bytes(), body].concat()).ok()
    }

    fn silent_download(mut self) {
        let head = "HTTP/1.1 206 X\r\nContent-Length: 1000000\r\n\r\n";
        let _ = self.from.get_mut().write_all(head.as_bytes());
        std::thread::sleep(LONG);
    }

    fn download(mut self, data: &[u8], cut: Option<usize>) -> Option<()> {
        let length = data.len();
        let head =
            format!("HTTP/1.1 206 X\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
        let sent = &data[..cut.unwrap_or(length).min(length)];
        self.from.get_mut().write_all(&[head.as_bytes(), sent].concat()).ok()
    }
}

/// The few questions that openclip asks.
fn fits(file: &Stored, query: &str) -> bool {
    let is_folder = file.about["mimeType"].is_string();
    query.split(" and ").all(|part| match part {
        "trashed=false" => !file.trashed,
        p if p.starts_with("mimeType='") => is_folder,
        p if p.starts_with("mimeType!='") => !is_folder,
        p if p.starts_with("name='") => {
            let name = p[6..p.len() - 1].replace("\\'", "'").replace("\\\\", "\\");
            file.about["name"] == json!(name)
        }
        p => p
            .strip_suffix(" in parents")
            .is_some_and(|p| file.about["parents"] == json!([p.trim_matches('\'')])),
    })
}

fn shown(id: &str, file: &Stored) -> Value {
    let mut shown = json!({
        "id": id, "name": file.about["name"], "trashed": file.trashed,
        "webViewLink": format!("https://drive.example/{id}"),
    });
    if !file.about["mimeType"].is_string() {
        shown["size"] = json!(file.data.len().to_string());
        shown["md5Checksum"] = json!(hex(&Md5::digest(&file.data)));
        shown["appProperties"] = file.about["appProperties"].clone();
    }
    shown
}

fn error(reason: &str) -> Vec<u8> {
    json!({ "error": { "errors": [{ "reason": reason }] } }).to_string().into_bytes()
}

fn value(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|pair| unescape(pair.strip_prefix(name)?.strip_prefix('=')?))
}
