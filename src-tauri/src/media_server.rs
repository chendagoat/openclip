//! Plays recordings in the window. WebKit on Linux can't play video from a custom protocol, so
//! this is a small web server that only this computer can reach. Its address holds a random
//! token, and it knows recordings by id only, so it can't be asked for any other file.

use openclip_core::controller::Controller;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

pub struct MediaServer {
    url: String,
    thumbnails_url: String,
}

impl MediaServer {
    /// Listens in two places. The window opens only a few connections to each, and a hundred
    /// thumbnails that are still being made must not keep a video waiting.
    pub fn start(controller: Arc<Controller>) -> io::Result<Self> {
        Ok(Self { url: listen(controller.clone())?, thumbnails_url: listen(controller)? })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn thumbnails_url(&self) -> &str {
        &self.thumbnails_url
    }
}

fn listen(controller: Arc<Controller>) -> io::Result<String> {
    let server = Server::http("127.0.0.1:0").map_err(io::Error::other)?;
    let port = server.server_addr().to_ip().expect("bound to an IP address").port();
    let token = random_token()?;
    let url = format!("http://127.0.0.1:{port}/{token}");
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            let (controller, token) = (controller.clone(), token.clone());
            // The player keeps a connection open per video, so none may hold up the others.
            std::thread::spawn(move || {
                if let Err(e) = answer(request, &controller, &token) {
                    log::debug!("media request: {e}"); // usually the player hanging up
                }
            });
        }
    });
    Ok(url)
}

/// What another program can't guess.
pub fn random_token() -> io::Result<String> {
    let mut token = [0u8; 32];
    getrandom::fill(&mut token).map_err(io::Error::other)?;
    Ok(token.iter().map(|b| format!("{b:02x}")).collect())
}

fn answer(request: Request, controller: &Controller, token: &str) -> io::Result<()> {
    let not_found = StatusCode(404);
    if !matches!(request.method(), Method::Get | Method::Head) {
        return request.respond(Response::empty(405));
    }
    let url = request.url().to_owned();
    let mut parts = url.split('/').skip(1);
    if parts.next() != Some(token) {
        return request.respond(Response::empty(not_found));
    }
    let (kind, id) = (parts.next(), parts.next().and_then(|id| id.parse().ok()));
    let track = match parts.next() {
        Some("game") => 1,
        Some("microphone") => 2,
        _ => 0, // everything, which is what the video has
    };
    let file = match (kind, id) {
        (Some("video"), Some(id)) => controller.recording(id).map(|r| (r.path, "video/mp4")),
        (Some("thumbnail"), Some(id)) => controller.thumbnail(id).map(|p| (p, "image/jpeg")),
        (Some("sound"), Some(id)) if track > 0 => {
            controller.sound(id, track).map(|p| (p, "audio/mp4"))
        }
        _ => return request.respond(Response::empty(not_found)),
    };
    match file {
        Ok((path, mime)) if path.is_file() => send_file(request, &path, mime),
        Ok(_) => request.respond(Response::empty(not_found)),
        Err(e) => {
            log::warn!("nothing to show or play for {}: {e}", kind.unwrap_or_default());
            request.respond(Response::empty(not_found))
        }
    }
}

fn send_file(request: Request, path: &Path, mime: &str) -> io::Result<()> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let header = |name: &str, value: &str| {
        Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("plain ASCII")
    };
    let asked = request.headers().iter().find(|h| h.field.equiv("Range"));
    let range = asked.and_then(|h| parse_range(h.value.as_str(), size));
    if asked.is_some() && range.is_none() {
        let response =
            Response::empty(416).with_header(header("Content-Range", &format!("bytes */{size}")));
        return request.respond(response);
    }
    let (start, end) = range.unwrap_or((0, size));
    file.seek(SeekFrom::Start(start))?;
    let mut headers = vec![header("Content-Type", mime), header("Accept-Ranges", "bytes")];
    if range.is_some() {
        headers.push(header("Content-Range", &format!("bytes {start}-{}/{size}", end - 1)));
    }
    let length = end - start;
    let response = Response::new(
        StatusCode(if range.is_some() { 206 } else { 200 }),
        headers,
        file.take(length),
        usize::try_from(length).ok(),
        None,
    )
    // Players read the length, so never switch to chunks.
    .with_chunked_threshold(usize::MAX);
    request.respond(response)
}

/// Turns `bytes=a-b` into the half-open range `a..b+1`, or `None` if it can't be met.
fn parse_range(value: &str, size: u64) -> Option<(u64, u64)> {
    let (first, last) = value.strip_prefix("bytes=")?.split_once('-')?;
    let (start, end) = if first.is_empty() {
        (size.saturating_sub(last.parse().ok()?), size)
    } else if last.is_empty() {
        (first.parse().ok()?, size)
    } else {
        (first.parse().ok()?, last.parse::<u64>().ok()?.saturating_add(1).min(size))
    };
    (start < end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpStream};

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-", 100), Some((0, 100)));
        assert_eq!(parse_range("bytes=10-19", 100), Some((10, 20)));
        assert_eq!(parse_range("bytes=90-500", 100), Some((90, 100)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 100)));
        for bad in ["bytes=100-", "bytes=20-10", "bytes=a-b", "lines=1-2", "bytes=0-1,5-6"] {
            assert_eq!(parse_range(bad, 100), None, "{bad}");
        }
        assert_eq!(parse_range("bytes=0-", 0), None);
    }

    /// Sends one request and returns the status line and the body.
    fn get(url: &str, range: Option<&str>) -> (String, Vec<u8>) {
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_once('/').unwrap();
        let mut socket = TcpStream::connect(host).unwrap();
        let range = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
        write!(socket, "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{range}\r\n")
            .unwrap();
        let mut reply = Vec::new();
        socket.read_to_end(&mut reply).unwrap();
        let split = reply.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8(reply[..split].to_vec()).unwrap();
        (head.lines().next().unwrap().to_owned(), reply[split + 4..].to_vec())
    }

    #[test]
    fn serves_known_recordings_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        // Known to the library through its index, the way a relaunch finds it.
        let video = dir.path().join("Clip 2026-01-01 00-00-00.mp4");
        std::fs::write(&video, b"0123456789").unwrap();
        let index = serde_json::json!({"next_id": 8, "recordings": [{
            "id": 7, "path": video, "title": "a", "kind": "clip",
            "created_at": "2026-01-01T00:00:00Z", "duration_ms": 1, "size_bytes": 10
        }]});
        std::fs::write(dir.path().join("library.json"), index.to_string()).unwrap();
        let controller = Controller::open(dir.path(), dir.path()).unwrap();
        let server = MediaServer::start(Arc::new(controller)).unwrap();
        let url = server.url();

        let (status, body) = get(&format!("{url}/video/7"), None);
        assert!(status.contains("200"), "{status}");
        assert_eq!(body, b"0123456789");
        let (status, body) = get(&format!("{url}/video/7"), Some("bytes=2-4"));
        assert!(status.contains("206"), "{status}");
        assert_eq!(body, b"234");
        assert!(get(&format!("{url}/video/7"), Some("bytes=50-")).0.contains("416"));

        let base = &url[..url.rfind('/').unwrap()];
        for bad in [
            format!("{url}/video/8"),
            format!("{url}/video/../library.json"),
            format!("{url}/library.json"),
            format!("{base}/video/7"),
            format!("{base}/wrong-token/video/7"),
        ] {
            assert!(get(&bad, None).0.contains("404"), "{bad}");
        }
    }
}
