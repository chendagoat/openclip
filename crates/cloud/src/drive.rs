//! Google Drive, as far as openclip needs it.

use crate::{
    agent,
    files::{self, contents, folder_name, Contents},
    sign_in::{escape, SignIn},
    wait, Error, Result,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    cmp::Ordering::{Equal, Greater, Less},
    fmt,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        OnceLock,
    },
    time::{Duration, Instant},
};
use ureq::{http::Response, Body, SendBody};

const FOLDER: &str = "application/vnd.google-apps.folder";
const TRASHED: &str = "it's in the trash";
const FIELDS: &str = "id,name,size,md5Checksum,trashed,appProperties";
/// Google takes parts of a file only in multiples of this.
const STEP: u64 = 256 * 1024;

/// How patiently to send.
#[derive(Debug, Clone)]
pub struct Pace {
    pub part: u64,
    /// Before the second try. Each one after it waits twice as long, up to a minute.
    pub first_wait: Duration,
    /// How long to keep trying without getting anywhere.
    pub patience: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            part: 32 * STEP,
            first_wait: Duration::from_secs(1),
            patience: Duration::from_secs(15 * 60),
        }
    }
}

pub struct Drive {
    sign_in: SignIn,
    agent: ureq::Agent,
    /// Without a slash at the end.
    address: String,
    pace: Pace,
    /// What Google calls the account. It doesn't change, and there is one for each sign-in.
    account: OnceLock<String>,
}

/// A file in the cloud.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Remote {
    pub id: String,
    pub name: String,
    #[serde(default, deserialize_with = "number")]
    pub size: Option<u64>,
    pub md5_checksum: Option<String>,
    #[serde(default)]
    pub trashed: bool,
    #[serde(default)]
    app_properties: Properties,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
struct Properties {
    openclip: Option<String>,
    /// What the file was meant to be.
    md5: Option<String>,
}

impl Remote {
    /// The permanent ID of the clip.
    pub fn clip(&self) -> Option<&str> {
        self.app_properties.openclip.as_deref()
    }

    /// Whether it's what it was meant to be, as far as the cloud alone can tell.
    pub fn is_whole(&self) -> bool {
        let meant = self.app_properties.md5.as_ref();
        meant.is_some() && meant == self.md5_checksum.as_ref()
    }

    /// Whether the cloud has exactly this. The same size alone proves nothing.
    pub fn is(&self, contents: &Contents) -> Result<()> {
        if self.trashed {
            Err(Error::Different(TRASHED))
        } else if self.size != Some(contents.bytes) {
            Err(Error::Different("another size"))
        } else if self.md5_checksum.as_deref() != Some(&contents.md5) {
            Err(Error::Different("another checksum"))
        } else {
            Ok(())
        }
    }
}

/// Google writes large numbers as text.
fn number<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<u64>, D::Error> {
    let text = Option::<String>::deserialize(d)?;
    text.map(|t| t.parse().map_err(serde::de::Error::custom)).transpose()
}

/// An upload, whole enough to go on with it after openclip was closed.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Upload {
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    /// The permanent ID of the clip.
    pub clip: String,
    pub bytes: u64,
    pub md5: String,
    /// What the file in the cloud is or will be. Google gives it out before the upload, so sending
    /// again can't make a second file.
    pub file: String,
    /// Where to send it, for a week. Whoever has it can send, so it's a secret.
    session: Option<String>,
    account: String,
}

/// Without the path and the address to send to.
impl fmt::Debug for Upload {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Upload of {} bytes to {}", self.bytes, self.file)
    }
}

/// Needed to stop sharing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Share {
    pub file: String,
    permission: String,
    pub link: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub name: String,
    /// None if there is no limit.
    pub free: Option<u64>,
}

/// What is known about a part that was sent.
enum Sent {
    UpTo(u64),
    Done,
    /// Google has forgotten this upload.
    Lost,
}

impl Drive {
    pub fn new(sign_in: SignIn) -> Self {
        Self::at("https://www.googleapis.com", sign_in, Pace::default())
    }

    pub fn at(address: &str, sign_in: SignIn, pace: Pace) -> Self {
        assert!(pace.part > 0 && pace.part.is_multiple_of(STEP));
        Self { sign_in, agent: agent(), address: address.into(), pace, account: OnceLock::new() }
    }

    pub fn account(&self) -> Result<Account> {
        let about: Value = self.get("/drive/v3/about?fields=user(emailAddress),storageQuota")?;
        let bytes = |name: &str| about["storageQuota"][name].as_str()?.parse::<u64>().ok();
        let free = bytes("limit").map(|all| all.saturating_sub(bytes("usage").unwrap_or(0)));
        let name = about["user"]["emailAddress"].as_str().unwrap_or_default().into();
        Ok(Account { name, free })
    }

    /// The folder `openclip / game / month`, made if it isn't there. `month` is like "2027-01".
    pub fn folder(&self, game: Option<&str>, month: &str) -> Result<String> {
        let mut parent = "root".to_owned();
        for name in ["openclip", &folder_name(game), month] {
            let query = format!(
                "mimeType='{FOLDER}' and trashed=false and name='{}' and '{parent}' in parents",
                quote(name)
            );
            parent = match self.search(&query)?.into_iter().next() {
                Some(folder) => folder.id,
                None => {
                    let folder = json!({ "name": name, "mimeType": FOLDER, "parents": [parent] });
                    let made: Value =
                        self.send("POST", "/drive/v3/files?fields=id", Some(&folder))?;
                    made["id"].as_str().ok_or_else(|| odd("no ID"))?.to_owned()
                }
            };
        }
        Ok(parent)
    }

    /// Everything that openclip has in this cloud, also what is in the trash.
    pub fn clips(&self) -> Result<Vec<Remote>> {
        let mut all = self.search(&format!("mimeType!='{FOLDER}'"))?;
        all.retain(|file| file.clip().is_some());
        Ok(all)
    }

    /// The file with this ID. None if this account has none. Another one still may, see
    /// [`Error::OtherAccount`].
    pub fn look_up(&self, file: &str) -> Result<Option<Remote>> {
        match self.get(&format!("/drive/v3/files/{}?fields={FIELDS}", escape(file))) {
            Ok(remote) => Ok(Some(remote)),
            Err(Error::Refused(404, _)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether the cloud has exactly what is in the file on this computer now. Asks the cloud last,
    /// because reading a long session takes a while.
    pub fn prove(&self, upload: &Upload, path: &Path, stop: &AtomicBool) -> Result<()> {
        self.same_account(upload)?;
        let here = contents(path, stop)?;
        let remote = self.look_up(&upload.file)?.ok_or(Error::Different("it isn't there"))?;
        remote.is(&here)
    }

    /// Reads the file, and has Google say what its ID will be. Nothing is sent yet.
    pub fn prepare(
        &self,
        path: &Path,
        name: &str,
        folder: &str,
        clip: &str,
        stop: &AtomicBool,
    ) -> Result<Upload> {
        let Contents { bytes, md5 } = contents(path, stop)?;
        if bytes == 0 {
            return Err(Error::File(io::Error::new(io::ErrorKind::InvalidData, "an empty file")));
        }
        let ids: Value = self.get("/drive/v3/files/generateIds?count=1&space=drive")?;
        Ok(Upload {
            path: path.into(),
            name: name.into(),
            folder: folder.into(),
            clip: clip.into(),
            bytes,
            md5,
            file: ids["ids"][0].as_str().ok_or_else(|| odd("no ID"))?.into(),
            session: None,
            account: self.account_id()?,
        })
    }

    /// Sends it, or what is missing of it, and proves that it arrived. `note` gets the bytes that
    /// arrived, and the upload to keep for going on with it later.
    pub fn upload(
        &self,
        upload: &mut Upload,
        stop: &AtomicBool,
        mut note: impl FnMut(&Upload, u64),
    ) -> Result<Remote> {
        self.same_account(upload)?;
        let mut file = File::open(&upload.path)?;
        let (mut at, mut asked, mut forgotten) = (0, false, 0);
        // Only what never arrived before counts as getting somewhere.
        let (mut best, mut pause, mut since) = (0, self.pace.first_wait, Instant::now());
        loop {
            wait(Duration::ZERO, stop)?;
            let result = match &upload.session {
                None => self.open_session(upload),
                Some(_) if !asked => self.arrived(upload),
                Some(_) => self.send_part(upload, &mut file, at, stop),
            };
            let why = match result {
                Ok(Sent::Done) => break,
                Ok(Sent::UpTo(arrived)) => {
                    let only_asked = !asked;
                    (at, asked) = (arrived, true);
                    note(upload, at);
                    if arrived > best {
                        (best, pause, since) = (arrived, self.pace.first_wait, Instant::now());
                        continue;
                    }
                    if only_asked {
                        continue;
                    }
                    "nothing of it arrives".into()
                }
                Ok(Sent::Lost) => {
                    // It may be because everything arrived.
                    if self.patiently(stop, || self.look_up(&upload.file))?.is_some() {
                        break;
                    }
                    (upload.session, asked, at, best) = (None, false, 0, 0);
                    note(upload, 0);
                    forgotten += 1;
                    if forgotten > 3 {
                        return Err(Error::Unreachable("it keeps forgetting the upload".into()));
                    }
                    "it forgot the upload".into()
                }
                Err(Error::Unreachable(why)) => {
                    asked = false; // nobody knows what arrived
                    why
                }
                Err(e @ (Error::Full | Error::Refused(..))) => {
                    // Google wants a new start after these, for example once there is room again.
                    upload.session = None;
                    note(upload, 0);
                    return Err(e);
                }
                Err(e) => return Err(e),
            };
            if since.elapsed() >= self.pace.patience {
                return Err(Error::Unreachable(why));
            }
            wait(pause, stop)?;
            pause = (pause * 2).min(Duration::from_secs(60));
        }
        note(upload, upload.bytes);
        let remote = self.patiently(stop, || self.look_up(&upload.file))?;
        let remote = remote.ok_or(Error::Different("it isn't there"))?;
        if remote.trashed {
            return Err(Error::Different(TRASHED));
        }
        if remote.is(&Contents { bytes: upload.bytes, md5: upload.md5.clone() }).is_err() {
            // Otherwise another PC would take it for the clip. This is the file that was just sent,
            // and the one on this computer stays.
            self.patiently(stop, || self.trash(&upload.file))?;
            return Err(Error::Changed);
        }
        Ok(remote)
    }

    /// Gets a file back under `wanted`, or the next free name, and says which. It has that name only
    /// once it's whole.
    pub fn download(
        &self,
        remote: &Remote,
        wanted: &Path,
        stop: &AtomicBool,
        note: impl FnMut(u64),
    ) -> Result<PathBuf> {
        if !remote.is_whole() {
            return Err(Error::Different("it arrived damaged"));
        }
        let temporary = files::temporary(wanted)?;
        let result = self.fetch(remote, &temporary, stop, note).and_then(|()| {
            remote.is(&contents(&temporary, stop)?)?;
            Ok(files::place(&temporary, wanted)?)
        });
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }

    /// Google keeps it for 30 days.
    pub fn trash(&self, file: &str) -> Result<()> {
        let path = format!("/drive/v3/files/{}?fields=id", escape(file));
        self.send::<Value>("PATCH", &path, Some(&json!({ "trashed": true }))).map(drop)
    }

    /// Anyone with the link can see it from now on.
    pub fn share(&self, file: &str) -> Result<Share> {
        let path = format!("/drive/v3/files/{}", escape(file));
        let anyone = json!({ "type": "anyone", "role": "reader" });
        let given: Value =
            self.send("POST", &format!("{path}/permissions?fields=id"), Some(&anyone))?;
        let shared: Value = self.get(&format!("{path}?fields=webViewLink"))?;
        let text = |value: &Value| value.as_str().map(str::to_owned).ok_or_else(|| odd("no link"));
        Ok(Share {
            file: file.into(),
            permission: text(&given["id"])?,
            link: text(&shared["webViewLink"])?,
        })
    }

    pub fn stop_sharing(&self, share: &Share) -> Result<()> {
        let (file, permission) = (escape(&share.file), escape(&share.permission));
        match self.ask("DELETE", &format!("/drive/v3/files/{file}/permissions/{permission}"), None)
        {
            Ok(_) => Ok(()),
            // It may be stopped already. But if this account can't see the file, nobody knows.
            Err(Error::Refused(404, _)) => match self.look_up(&share.file)? {
                Some(_) => Ok(()),
                None => Err(Error::Different("it isn't there, or another account has it")),
            },
            Err(e) => Err(e),
        }
    }

    fn account_id(&self) -> Result<String> {
        if let Some(id) = self.account.get() {
            return Ok(id.clone());
        }
        let about: Value = self.get("/drive/v3/about?fields=user(permissionId)")?;
        let id = about["user"]["permissionId"].as_str().ok_or_else(|| odd("no account"))?;
        Ok(self.account.get_or_init(|| id.into()).clone())
    }

    fn same_account(&self, upload: &Upload) -> Result<()> {
        if self.account_id()? == upload.account {
            Ok(())
        } else {
            Err(Error::OtherAccount)
        }
    }

    fn open_session(&self, upload: &mut Upload) -> Result<Sent> {
        let about = json!({
            "id": upload.file,
            "name": upload.name,
            "parents": [upload.folder],
            "appProperties": { "openclip": upload.clip, "md5": upload.md5 },
        });
        let path = "/upload/drive/v3/files?uploadType=resumable";
        let size = [("X-Upload-Content-Length", upload.bytes.to_string())];
        let answer = match self.ask_with("POST", path, Some(&about), &size) {
            Ok(answer) => answer,
            // There is a file with this ID, so an earlier upload did arrive.
            Err(Error::Refused(409, _)) => return Ok(Sent::Done),
            Err(e) => return Err(e),
        };
        let session = answer.headers().get("Location").and_then(|v| v.to_str().ok());
        upload.session = Some(session.ok_or_else(|| odd("no session"))?.into());
        Ok(Sent::UpTo(0))
    }

    /// Asks how much of it has arrived.
    fn arrived(&self, upload: &Upload) -> Result<Sent> {
        let range = format!("bytes */{}", upload.bytes);
        self.put(upload, &range, 0, SendBody::none())
    }

    fn send_part(
        &self,
        upload: &Upload,
        file: &mut File,
        at: u64,
        stop: &AtomicBool,
    ) -> Result<Sent> {
        let length = self.pace.part.min(upload.bytes - at);
        // Read before sending, so that a problem with the file isn't taken for one of the network.
        let mut part = vec![0; length as usize];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut part)?;
        let range = format!("bytes {at}-{}/{}", at + length - 1, upload.bytes);
        let mut part = Stoppable { rest: &part, stop };
        let result = self.put(upload, &range, length, SendBody::from_reader(&mut part));
        // Stopping breaks the connection off, which looks like the network did.
        if result.is_err() && stop.load(Relaxed) {
            return Err(Error::Stopped);
        }
        result
    }

    /// The session itself is the permission here, so there is no token.
    fn put(&self, upload: &Upload, range: &str, length: u64, body: SendBody) -> Result<Sent> {
        let session = upload.session.as_deref().expect("opened before");
        let request = self.agent.put(session).header("Content-Range", range);
        let mut answer =
            request.header("Content-Length", length.to_string()).send(body).map_err(unreachable)?;
        match answer.status().as_u16() {
            200 | 201 => Ok(Sent::Done),
            308 => {
                // "bytes=0-1023", or nothing if nothing arrived.
                let range = answer.headers().get("Range").and_then(|v| v.to_str().ok());
                let last = range.and_then(|r| r.rsplit_once('-')?.1.parse::<u64>().ok());
                let arrived = last.map_or(0, |last| last + 1);
                match arrived.cmp(&upload.bytes) {
                    Less => Ok(Sent::UpTo(arrived)),
                    Equal => Err(Error::Unreachable("it isn't done with the file yet".into())),
                    Greater => Err(odd("more than was sent")),
                }
            }
            // It can't go on with any of these. A new start can.
            400 | 401 | 404 | 410 => Ok(Sent::Lost),
            _ => Err(problem(&mut answer)),
        }
    }

    fn fetch(
        &self,
        remote: &Remote,
        to: &Path,
        stop: &AtomicBool,
        mut note: impl FnMut(u64),
    ) -> Result<()> {
        let path = format!("/drive/v3/files/{}?alt=media", escape(&remote.id));
        let mut file = File::options().write(true).create_new(true).open(to)?;
        let (mut at, mut buffer) = (0, vec![0; 1 << 20]);
        let (mut pause, mut since) = (self.pace.first_wait, Instant::now());
        // Goes on from where it was after a cut.
        while remote.size != Some(at) {
            let before = at;
            let range = [("Range", format!("bytes={at}-"))];
            let result = (|| {
                let mut answer = self.ask_with("GET", &path, None, &range)?;
                if at > 0 && answer.status() != 206 {
                    return Err(odd("it can't go on with a download"));
                }
                let mut body = answer.body_mut().as_reader();
                loop {
                    wait(Duration::ZERO, stop)?;
                    let n =
                        body.read(&mut buffer).map_err(|e| Error::Unreachable(e.to_string()))?;
                    if n == 0 {
                        return Ok(());
                    }
                    file.write_all(&buffer[..n])?;
                    at += n as u64;
                    if remote.size.is_some_and(|size| at > size) {
                        return Err(Error::Different("another size"));
                    }
                    note(at);
                }
            })();
            match result {
                Ok(()) | Err(Error::Unreachable(_)) => {}
                Err(e) => return Err(e),
            }
            if at > before {
                (pause, since) = (self.pace.first_wait, Instant::now());
            } else if since.elapsed() >= self.pace.patience {
                return Err(Error::Unreachable("the download stopped".into()));
            }
            if remote.size != Some(at) {
                wait(pause, stop)?;
                pause = (pause * 2).min(Duration::from_secs(60));
            }
        }
        Ok(file.sync_all()?)
    }

    fn patiently<T>(&self, stop: &AtomicBool, ask: impl Fn() -> Result<T>) -> Result<T> {
        let (mut pause, since) = (self.pace.first_wait, Instant::now());
        loop {
            match ask() {
                Err(Error::Unreachable(_)) if since.elapsed() < self.pace.patience => {}
                result => return result,
            }
            wait(pause, stop)?;
            pause = (pause * 2).min(Duration::from_secs(60));
        }
    }

    fn search(&self, query: &str) -> Result<Vec<Remote>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Page {
            files: Vec<Remote>,
            next_page_token: Option<String>,
        }
        let path = format!(
            "/drive/v3/files?pageSize=1000&fields=nextPageToken,files({FIELDS})&q={}",
            escape(query)
        );
        let (mut all, mut next) = (Vec::new(), String::new());
        loop {
            let page: Page = self.get(&format!("{path}{next}"))?;
            all.extend(page.files);
            match page.next_page_token {
                Some(token) => next = format!("&pageToken={}", escape(&token)),
                None => return Ok(all),
            }
        }
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.send("GET", path, None)
    }

    fn send<T: DeserializeOwned>(&self, how: &str, path: &str, body: Option<&Value>) -> Result<T> {
        self.ask(how, path, body)?.body_mut().read_json().map_err(unreachable)
    }

    fn ask(&self, how: &str, path: &str, body: Option<&Value>) -> Result<Response<Body>> {
        self.ask_with(how, path, body, &[])
    }

    /// Asks once more if the sign-in had to be renewed.
    fn ask_with(
        &self,
        how: &str,
        path: &str,
        body: Option<&Value>,
        headers: &[(&str, String)],
    ) -> Result<Response<Body>> {
        let mut renewed = false;
        loop {
            let token = self.sign_in.token()?;
            let mut request = ureq::http::Request::builder()
                .method(how)
                .uri(format!("{}{path}", self.address))
                .header("Authorization", format!("Bearer {token}"));
            for (name, value) in headers {
                request = request.header(*name, value);
            }
            let odd_request = |e: ureq::http::Error| odd(&e.to_string());
            let result = match body {
                Some(body) => {
                    let request = request.header("Content-Type", "application/json; charset=UTF-8");
                    self.agent.run(request.body(body.to_string()).map_err(odd_request)?)
                }
                None => self.agent.run(request.body(()).map_err(odd_request)?),
            };
            let mut answer = result.map_err(unreachable)?;
            match answer.status().as_u16() {
                200..300 => return Ok(answer),
                401 if !renewed => {
                    self.sign_in.refused(&token);
                    renewed = true;
                }
                _ => return Err(problem(&mut answer)),
            }
        }
    }
}

/// Breaks off when openclip wants the line for itself, in the middle of a part too.
struct Stoppable<'a> {
    rest: &'a [u8],
    stop: &'a AtomicBool,
}

impl Read for Stoppable<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.stop.load(Relaxed) {
            return Err(io::Error::other("stopped"));
        }
        let n = buffer.len().min(64 * 1024);
        self.rest.read(&mut buffer[..n])
    }
}

fn unreachable(e: ureq::Error) -> Error {
    Error::Unreachable(e.to_string())
}

/// An answer that Google isn't known to give.
fn odd(what: &str) -> Error {
    Error::Refused(0, what.into())
}

/// Inside a question to Google.
fn quote(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\'', "\\'")
}

fn problem(answer: &mut Response<Body>) -> Error {
    let status = answer.status().as_u16();
    let body: Value = answer.body_mut().read_json().unwrap_or_default();
    let reason = body["error"]["errors"][0]["reason"].as_str().unwrap_or_default();
    match (status, reason) {
        (401, _) => Error::SignIn(reason.into()),
        (_, "storageQuotaExceeded") => Error::Full,
        (408 | 429 | 500.., _) | (_, "rateLimitExceeded" | "userRateLimitExceeded") => {
            Error::Unreachable(format!("{status} {reason}"))
        }
        _ => Error::Refused(status, reason.into()),
    }
}

#[cfg(test)]
#[path = "drive_tests.rs"]
mod tests;
