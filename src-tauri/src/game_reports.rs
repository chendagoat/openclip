//! Listens to what Counter-Strike 2 reports about the match, and has the controller record and
//! save highlights to go with it. The reports hold Steam IDs and names, so none is ever logged.

use crate::media_server::random_token;
use openclip_core::{
    controller::Controller,
    cs2::{self, Detector, Game, Report},
};
use serde::Serialize;
use std::{
    fs,
    io::Read,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use tiny_http::{Method, Request, Response, Server};

/// Always the same, because the game reads the address only when it starts. Below the ports that
/// systems hand out to other programs.
pub const PORT: u16 = 31730;
const LARGEST_REPORT: u64 = 1_000_000;
/// The game sends one report at a time. More than a few are from something else.
const MOST_AT_ONCE: usize = 16;
/// The game reports at least every 10 seconds, so after this long it has been closed.
const CLOSED_AFTER: Duration = Duration::from_secs(60);
const CHECK_EVERY: Duration = Duration::from_millis(500);

/// What the window says about the game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Connection {
    pub state: State,
    /// Why highlights can't be saved, or couldn't the last time.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Off,
    /// The game hasn't reported since openclip started.
    Waiting,
    Connected,
    Closed,
}

struct Listener {
    server: Arc<Server>,
    worker: JoinHandle<()>,
}

/// What the rest of openclip has to hear of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Something that the window shows.
    Changed,
    /// The recorder didn't start, and why.
    Failed(String),
    /// The game was closed, and there are highlights to keep or delete, or the very first ones.
    Ask,
}

type Notify = Arc<dyn Fn(Event) + Send + Sync>;

pub struct GameReports {
    controller: Arc<Controller>,
    /// Where Steam may be installed.
    steam: Vec<PathBuf>,
    port: u16,
    notify: Notify,
    listener: Mutex<Option<Listener>>,
    state: Arc<Mutex<State>>,
    problem: Mutex<Option<String>>,
}

impl GameReports {
    pub fn new(
        controller: Arc<Controller>,
        steam: Vec<PathBuf>,
        port: u16,
        notify: impl Fn(Event) + Send + Sync + 'static,
    ) -> Self {
        Self {
            controller,
            steam,
            port,
            notify: Arc::new(notify),
            listener: Mutex::default(),
            state: Arc::default(),
            problem: Mutex::default(),
        }
    }

    pub fn connection(&self) -> Connection {
        let on = self.controller.settings().cs2_highlights == Some(true);
        Connection {
            state: if on { *self.state.lock().unwrap() } else { State::Off },
            problem: self
                .problem
                .lock()
                .unwrap()
                .clone()
                .or_else(|| self.controller.highlight_problem()),
        }
    }

    /// To be called once, when openclip starts. Turns highlights on for people who play CS2 and
    /// haven't decided about it.
    pub fn set_up(&self) {
        let result = match self.controller.settings().cs2_highlights {
            Some(false) => return,
            Some(true) => self.refresh(),
            None => match self.find() {
                Some(game) if game.played && self.controller.has_ffmpeg() => self.turn_on(&game),
                _ => return,
            },
        };
        self.note(&result);
        (self.notify)(Event::Changed);
    }

    /// The player's own switch.
    pub fn switch(&self, on: bool) -> Result<(), String> {
        let result = if on { self.switch_on() } else { self.switch_off() };
        self.note(&result);
        result
    }

    /// Stops listening and waits until what has arrived is dealt with. The recorder still runs.
    pub fn close(&self) {
        let Some(Listener { server, worker }) = self.listener.lock().unwrap().take() else {
            return;
        };
        server.unblock();
        let since = Instant::now();
        while !worker.is_finished() && since.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn note(&self, result: &Result<(), String>) {
        if let Err(e) = result {
            log::warn!("CS2 highlights: {e}");
        }
        *self.problem.lock().unwrap() = result.clone().err();
    }

    fn find(&self) -> Option<Game> {
        self.steam.iter().find_map(|steam| cs2::find(steam))
    }

    fn switch_on(&self) -> Result<(), String> {
        if !self.controller.has_ffmpeg() {
            return Err("ffmpeg, which cuts the highlights, wasn't found".into());
        }
        let game = self.find().ok_or(NOT_FOUND)?;
        self.turn_on(&game)?;
        // What it does stands next to the switch.
        self.controller.set_cs2_told().map_err(|e| e.to_string())
    }

    fn turn_on(&self, game: &Game) -> Result<(), String> {
        self.listen()?;
        self.write_config(game)?;
        self.controller.set_cs2_highlights(true).map_err(|e| {
            let _ = fs::remove_file(game.cfg.join(cs2::CONFIG_NAME));
            e.to_string()
        })
    }

    /// Highlights are off whatever happens to the file, which does nothing without openclip.
    fn switch_off(&self) -> Result<(), String> {
        self.controller.set_cs2_highlights(false).map_err(|e| e.to_string())?;
        forget(&self.steam).map_err(|e| format!("highlights are off, but {e}"))
    }

    /// Highlights are on since an earlier start. They stay on even if something is missing now.
    fn refresh(&self) -> Result<(), String> {
        self.listen()?;
        self.write_config(&self.find().ok_or(NOT_FOUND)?)
    }

    fn write_config(&self, game: &Game) -> Result<(), String> {
        let secret = match self.controller.settings().cs2_secret {
            Some(secret) if !secret.is_empty() => secret,
            _ => {
                let secret = random_token().map_err(|e| e.to_string())?;
                self.controller.set_cs2_secret(&secret).map_err(|e| e.to_string())?;
                secret
            }
        };
        let (path, text) = (game.cfg.join(cs2::CONFIG_NAME), cs2::config(self.port, &secret));
        if fs::read(&path).is_ok_and(|old| old == text.as_bytes()) {
            return Ok(());
        }
        fs::write(&path, text).map_err(|e| format!("{} couldn't be written: {e}", path.display()))
    }

    /// Nothing listens on computers where this is never turned on.
    fn listen(&self) -> Result<(), String> {
        let mut listener = self.listener.lock().unwrap();
        if listener.is_some() {
            return Ok(());
        }
        let server = Server::http(("127.0.0.1", self.port)).map_err(|e| {
            format!(
                "another program may be using 127.0.0.1:{}, where CS2 reports to: {e}",
                self.port
            )
        })?;
        let server = Arc::new(server);
        *self.state.lock().unwrap() = State::Waiting;
        let (sender, reports) = mpsc::channel();
        let (from, controller) = (server.clone(), self.controller.clone());
        std::thread::spawn(move || receive(&from, &controller, &sender));
        let (controller, state) = (self.controller.clone(), self.state.clone());
        let notify = self.notify.clone();
        let worker = std::thread::spawn(move || work(&reports, &controller, &state, &notify));
        *listener = Some(Listener { server, worker });
        Ok(())
    }
}

const NOT_FOUND: &str = "Counter-Strike 2 wasn't found in your Steam libraries";

/// A report with the time it came in, or `None` once there will be no more.
type Message = Option<(Report, Instant)>;

/// Takes reports until the server is told to stop. Nothing slow may happen here, or later kills
/// would get the wrong time.
fn receive(server: &Server, controller: &Arc<Controller>, reports: &Sender<Message>) {
    let reading = Arc::new(AtomicUsize::new(0));
    for mut request in server.incoming_requests() {
        let at = Instant::now();
        if reading.fetch_add(1, SeqCst) >= MOST_AT_ONCE {
            reading.fetch_sub(1, SeqCst);
            let _ = request.respond(Response::empty(503));
            continue;
        }
        let (controller, reports, reading) = (controller.clone(), reports.clone(), reading.clone());
        // A program that connects and then says nothing must not keep the game waiting.
        std::thread::spawn(move || {
            let status = match read(&mut request, &controller) {
                Ok(report) => {
                    // Before the answer, because the game waits for that to send the next one, and
                    // so they stay in order.
                    let _ = reports.send(Some((report, at)));
                    200
                }
                Err(status) => status,
            };
            let _ = request.respond(Response::empty(status)); // the game may have gone
            reading.fetch_sub(1, SeqCst);
        });
    }
    let _ = reports.send(None);
}

/// Returns the report, or the HTTP status to refuse it with.
fn read(request: &mut Request, controller: &Controller) -> Result<Report, u16> {
    if *request.method() != Method::Post {
        return Err(405);
    }
    let mut body = Vec::new();
    let read = request.as_reader().take(LARGEST_REPORT + 1).read_to_end(&mut body);
    if read.is_err() {
        return Err(400);
    }
    if body.len() as u64 > LARGEST_REPORT {
        return Err(413);
    }
    let settings = controller.settings();
    let secret = settings.cs2_secret.filter(|_| settings.cs2_highlights == Some(true));
    Report::read(&body, &secret.unwrap_or_default()).ok_or(403)
}

/// Finds the kills in the reports, and twice a second sees to the recorder and the highlights.
fn work(
    reports: &Receiver<Message>,
    controller: &Controller,
    state: &Mutex<State>,
    notify: &Notify,
) {
    let mut detector = Detector::default();
    let mut last_report = None;
    // The player may still have to be asked about this run of the game.
    let mut ran = false;
    loop {
        let check = Instant::now() + CHECK_EVERY;
        loop {
            match reports.recv_timeout(check.saturating_duration_since(Instant::now())) {
                Ok(Some((report, at))) => {
                    controller.add_kills(detector.kills(&report, at));
                    last_report = Some(at);
                }
                Err(RecvTimeoutError::Timeout) => break,
                Ok(None) | Err(RecvTimeoutError::Disconnected) => return,
            }
            if Instant::now() >= check {
                break;
            }
        }
        let on = controller.settings().cs2_highlights == Some(true);
        let open = on && is_open(last_report, Instant::now());
        if !open && last_report.take().is_some() {
            detector = Detector::default();
        }
        let new = match (open, *state.lock().unwrap()) {
            (true, _) => State::Connected,
            (false, State::Connected) => State::Closed,
            (false, old) => old,
        };
        let problem = controller.highlight_problem();
        let mut changed = std::mem::replace(&mut *state.lock().unwrap(), new) != new;
        let followed = controller.follow_game(open, crate::hotkeys::is_wayland());
        changed |= !controller.save_highlights().is_empty();
        changed |= controller.highlight_problem() != problem;
        match followed {
            Err(e) => tell(notify, Event::Failed(e.to_string())),
            Ok(switched) if switched || changed => tell(notify, Event::Changed),
            Ok(_) => {}
        }
        // With a long buffer, the last kills are saved minutes after the game was closed.
        if open {
            ran = true;
        } else if ran && !controller.has_kills_to_save() {
            ran = false;
            if controller.has_something_to_show() {
                tell(notify, Event::Ask);
            }
        }
    }
}

/// Doesn't wait for the window and the tray. While openclip quits, they wait for the worker.
fn tell(notify: &Notify, event: Event) {
    let notify = notify.clone();
    std::thread::spawn(move || notify(event));
}

fn is_open(last_report: Option<Instant>, now: Instant) -> bool {
    last_report.is_some_and(|at| now.saturating_duration_since(at) < CLOSED_AFTER)
}

/// Removes the file that [`GameReports`] adds to the game's folder, and nothing else.
pub fn forget(steam: &[PathBuf]) -> Result<(), String> {
    for game in steam.iter().filter_map(|steam| cs2::find(steam)) {
        let path = game.cfg.join(cs2::CONFIG_NAME);
        match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{} couldn't be removed: {e}", path.display()));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The folders that Steam may be installed in. CS2 doesn't run on macOS.
pub fn steam_folders() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let steam = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Valve\Steam")
            .and_then(|key| key.get_value::<String, _>("SteamPath"));
        steam.into_iter().filter(|path| !path.is_empty()).map(PathBuf::from).collect()
    }
    #[cfg(target_os = "linux")]
    {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return Vec::new() };
        [
            ".steam/steam",
            ".local/share/Steam",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            "snap/steam/common/.local/share/Steam",
        ]
        .map(|folder| home.join(folder))
        .into()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use openclip_core::{
        controller::{Recorder, RecorderResult},
        settings::{Microphone, Settings},
    };
    use std::{io::Write, net::TcpStream, path::Path};
    use tempfile::TempDir;

    const NAME: &str = "Somebody";
    const ID: &str = "76561190000000001";

    /// A computer with CS2, and openclip on it.
    struct Pc {
        dir: TempDir,
        controller: Arc<Controller>,
        games: GameReports,
        port: u16,
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    fn pc(last_played: &str) -> Pc {
        let dir = tempfile::tempdir().unwrap();
        let steam = dir.path().join("Steam");
        fs::create_dir_all(steam.join("steamapps/common/CS/game/csgo/cfg")).unwrap();
        let about = format!(r#""AppState" {{ "installdir" "CS" "LastPlayed" "{last_played}" }}"#);
        fs::write(steam.join("steamapps/appmanifest_730.acf"), about).unwrap();
        fs::write(steam.join("steamapps/common/CS/game/csgo/cfg/autoexec.cfg"), "mine").unwrap();
        let (games, port) = start(dir.path(), free_port());
        Pc { controller: games.controller.clone(), dir, games, port }
    }

    fn start(dir: &Path, port: u16) -> (GameReports, u16) {
        let controller = Controller::open(&dir.join("data"), &dir.join("videos")).unwrap();
        let steam = vec![dir.join("nowhere"), dir.join("Steam")];
        (GameReports::new(Arc::new(controller), steam, port, |_| ()), port)
    }

    impl Pc {
        fn config(&self) -> PathBuf {
            let cfg = self.dir.path().join("Steam/steamapps/common/CS/game/csgo/cfg");
            assert_eq!(fs::read_to_string(cfg.join("autoexec.cfg")).unwrap(), "mine");
            cfg.join(cs2::CONFIG_NAME)
        }

        fn on(&self) -> Option<bool> {
            self.controller.settings().cs2_highlights
        }

        /// What the game sends, and the number that comes back.
        fn report(&self, kills: u32) -> String {
            let secret = self.controller.settings().cs2_secret.unwrap();
            post(self.port, &body(&secret, kills))
        }

        fn wait_for(&self, state: State) {
            let since = Instant::now();
            while self.games.connection().state != state {
                assert!(since.elapsed() < Duration::from_secs(5), "never {state:?}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    fn body(secret: &str, kills: u32) -> String {
        format!(
            r#"{{"auth":{{"token":"{secret}"}},"provider":{{"steamid":"{ID}"}},
            "map":{{"name":"de_mirage","phase":"live","mode":"casual"}},
            "player":{{"steamid":"{ID}","name":"{NAME}","match_stats":{{"kills":{kills}}}}}}}"#
        )
    }

    fn post(port: u16, body: &str) -> String {
        send(port, "POST", body)
    }

    fn send(port: u16, method: &str, body: &str) -> String {
        let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let head = format!("{method} / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n");
        // A body that is refused halfway may end the connection while it is still being sent.
        let _ = write!(socket, "{head}Content-Length: {}\r\n\r\n{body}", body.len());
        let mut reply = Vec::new();
        let _ = socket.read_to_end(&mut reply);
        let reply = String::from_utf8_lossy(&reply).into_owned();
        assert!(!reply.contains(NAME) && !reply.contains(ID));
        reply.split(' ').nth(1).unwrap_or_default().to_owned()
    }

    #[test]
    fn turns_on_for_people_who_play() {
        let pc = pc("1767200000");
        assert_eq!(pc.games.connection(), Connection::default());
        pc.games.set_up();
        assert_eq!(pc.on(), Some(true));
        assert!(!pc.controller.settings().cs2_told);
        let secret = pc.controller.settings().cs2_secret.unwrap();
        assert_eq!(secret.len(), 64);
        assert_eq!(fs::read_to_string(pc.config()).unwrap(), cs2::config(pc.port, &secret));
        assert_eq!(pc.games.connection(), Connection { state: State::Waiting, problem: None });
    }

    #[test]
    fn leaves_everyone_else_alone() {
        let never = pc("0");
        never.games.set_up();
        assert!(never.on().is_none() && !never.config().exists());
        // Nothing listens either.
        assert!(TcpStream::connect(("127.0.0.1", never.port)).is_err());

        let refused = pc("1767200000");
        refused.games.switch(false).unwrap();
        refused.games.set_up();
        assert!(refused.on() == Some(false) && !refused.config().exists());

        let without = tempfile::tempdir().unwrap();
        let (games, _) = start(without.path(), free_port());
        games.set_up();
        assert_eq!(games.connection(), Connection::default());
        assert_eq!(games.switch(true).unwrap_err(), NOT_FOUND);
    }

    #[test]
    fn the_switch_adds_and_removes_the_file() {
        let pc = pc("0");
        pc.games.switch(true).unwrap();
        assert!(pc.config().is_file() && pc.controller.settings().cs2_told);
        let secret = pc.controller.settings().cs2_secret;
        pc.games.switch(false).unwrap();
        assert!(!pc.config().exists() && pc.on() == Some(false));
        assert_eq!(pc.games.connection().state, State::Off);
        pc.games.switch(false).unwrap();
        pc.games.switch(true).unwrap();
        assert!(pc.config().is_file() && pc.controller.settings().cs2_secret == secret);
    }

    #[test]
    fn uninstalling_takes_the_file_and_leaves_the_switch() {
        let pc = pc("0");
        pc.games.switch(true).unwrap();
        let steam = [pc.dir.path().join("nowhere"), pc.dir.path().join("Steam")];
        forget(&steam).unwrap();
        assert!(!pc.config().exists() && pc.on() == Some(true));
        forget(&steam).unwrap();
        // Installing openclip again brings it back.
        pc.games.set_up();
        assert!(pc.config().is_file());
    }

    #[test]
    fn a_file_that_is_gone_or_old_is_written_again() {
        let pc = pc("0");
        pc.games.switch(true).unwrap();
        let text = fs::read_to_string(pc.config()).unwrap();
        for old in [None, Some("old")] {
            fs::remove_file(pc.config()).unwrap();
            if let Some(old) = old {
                fs::write(pc.config(), old).unwrap();
            }
            pc.games.set_up();
            assert_eq!(fs::read_to_string(pc.config()).unwrap(), text);
        }
        // The game was removed.
        fs::remove_file(pc.dir.path().join("Steam/steamapps/appmanifest_730.acf")).unwrap();
        pc.games.set_up();
        assert_eq!(pc.on(), Some(true));
        assert_eq!(pc.games.connection().problem.as_deref(), Some(NOT_FOUND));
    }

    #[test]
    fn says_which_file_is_in_the_way() {
        let pc = pc("1767200000");
        // A folder can't be written to or removed like a file.
        fs::create_dir(pc.config()).unwrap();
        pc.games.set_up();
        let problem = pc.games.connection().problem.unwrap();
        assert!(pc.on().is_none() && problem.contains(cs2::CONFIG_NAME), "{problem}");
        assert!(pc.games.switch(true).is_err() && pc.on().is_none());
        let problem = pc.games.switch(false).unwrap_err();
        assert!(pc.on() == Some(false) && problem.contains(cs2::CONFIG_NAME), "{problem}");
    }

    #[test]
    fn says_if_the_address_is_taken() {
        let pc = pc("1767200000");
        let other = std::net::TcpListener::bind(("127.0.0.1", pc.port)).unwrap();
        pc.games.set_up();
        assert!(pc.on().is_none() && !pc.config().exists());
        assert!(pc.games.connection().problem.unwrap().contains(&pc.port.to_string()));
        drop(other);
        pc.games.switch(true).unwrap();
        assert_eq!(pc.games.connection().problem, None);
    }

    #[test]
    fn listens_only_to_the_game() {
        let pc = pc("0");
        pc.games.switch(true).unwrap();
        assert_eq!(post(pc.port, &body("wrong", 1)), "403");
        assert_eq!(post(pc.port, "{\"player\":"), "403");
        assert_eq!(post(pc.port, ""), "403");
        assert_eq!(send(pc.port, "GET", ""), "405");
        let large = " ".repeat(LARGEST_REPORT as usize + 1);
        // The connection may be cut before the answer is read.
        assert!(["413", ""].contains(&post(pc.port, &large).as_str()));
        std::thread::sleep(CHECK_EVERY * 2);
        assert_eq!(pc.games.connection().state, State::Waiting);

        assert_eq!(pc.report(1), "200");
        pc.wait_for(State::Connected);
        pc.games.switch(false).unwrap();
        assert_eq!(pc.report(2), "403");
        // On again, but the game hasn't reported since.
        std::thread::sleep(CHECK_EVERY * 2);
        pc.games.switch(true).unwrap();
        assert_eq!(pc.games.connection().state, State::Closed);
    }

    #[test]
    fn nothing_of_a_report_is_kept() {
        let pc = pc("0");
        pc.games.switch(true).unwrap();
        pc.report(1);
        pc.report(2);
        pc.wait_for(State::Connected);
        pc.games.close();
        for file in fs::read_dir(pc.dir.path().join("data")).unwrap() {
            let Ok(text) = fs::read_to_string(file.unwrap().path()) else { continue };
            assert!(!text.contains(NAME) && !text.contains(ID));
        }
    }

    /// Stands in for OBS. Everything it saves is the same 30 seconds of video.
    struct Film(PathBuf);

    impl Recorder for Film {
        fn configure(&mut self, _: &Settings, _: &Path) {}
        fn start(&mut self) -> RecorderResult<()> {
            Ok(())
        }
        fn stop(&mut self) -> RecorderResult<Option<PathBuf>> {
            Ok(None)
        }
        fn save_clip(&mut self) -> RecorderResult<(PathBuf, Instant)> {
            let clip = self.0.with_file_name("videos/Clip 2026-12-31 19-07-00.mp4");
            fs::create_dir_all(clip.parent().unwrap())?;
            fs::copy(&self.0, &clip)?;
            Ok((clip, Instant::now()))
        }
        fn start_session(&mut self) -> RecorderResult<()> {
            Err("no sessions".into())
        }
        fn stop_session(&mut self) -> RecorderResult<PathBuf> {
            Err("no sessions".into())
        }
        fn is_healthy(&self) -> bool {
            true
        }
        fn sees_picture(&self) -> bool {
            true
        }
        fn missed_frames(&mut self) -> f32 {
            0.0
        }
        fn encoder(&self) -> Option<String> {
            None
        }
        fn wayland_token(&self) -> Option<String> {
            None
        }
        fn microphones(&self) -> RecorderResult<Vec<Microphone>> {
            Ok(Vec::new())
        }
    }

    fn film(dir: &Path) -> PathBuf {
        let film = dir.join("film.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=30:s=64x64:r=10"])
            .args(["-c:v", "mpeg4", "-g", "10"])
            .arg(&film)
            .status();
        assert!(made.unwrap().success());
        film
    }

    #[test]
    fn quitting_right_after_a_kill_keeps_it() {
        let pc = pc("0");
        let film = film(pc.dir.path());
        pc.games.switch(true).unwrap();
        // The reports come first, as when the game was open before openclip.
        pc.report(6);
        pc.wait_for(State::Connected);
        assert!(!pc.controller.status().buffering);
        pc.controller.set_recorder(Box::new(Film(film)));
        std::thread::sleep(CHECK_EVERY * 2);
        assert!(pc.controller.status().buffering && !pc.controller.settings().started);

        pc.report(7);
        pc.games.close();
        pc.controller.stop().unwrap();
        let list = pc.controller.recordings();
        assert_eq!(list.len(), 1);
        assert!(list[0].is_highlight() && list[0].title == "1 kill on Mirage");
    }

    #[test]
    fn asks_about_deathmatch_once_the_game_is_closed() {
        let dir = pc("0").dir;
        film(dir.path());
        let (mut games, port) = start(dir.path(), free_port());
        let (sender, events) = mpsc::channel();
        let sender = Mutex::new(sender);
        games.notify = Arc::new(move |event| sender.lock().unwrap().send(event).unwrap());
        games.switch(true).unwrap();
        games.controller.set_recorder(Box::new(Film(dir.path().join("film.mp4"))));
        let secret = games.controller.settings().cs2_secret.unwrap();
        let deathmatch = |kills| body(&secret, kills).replace("casual", "deathmatch");
        post(port, &deathmatch(0));
        std::thread::sleep(CHECK_EVERY * 2);
        post(port, &deathmatch(1));
        std::thread::sleep(CHECK_EVERY * 2);
        assert!(events.try_iter().all(|event| event == Event::Changed));
        games.switch(false).unwrap(); // as if it had been closed
        std::thread::sleep(CHECK_EVERY * 4);
        let asked = events.try_iter().filter(|event| *event == Event::Ask).count();
        assert_eq!((asked, games.controller.undecided().len()), (1, 1));
    }

    #[test]
    fn closing_does_not_wait_for_the_window() {
        // While openclip quits, the window and the tray answer nobody.
        let dir = pc("0").dir;
        let (mut games, port) = start(dir.path(), free_port());
        games.notify = Arc::new(|_| std::thread::sleep(Duration::from_secs(8)));
        games.switch(true).unwrap();
        let secret = games.controller.settings().cs2_secret.unwrap();
        post(port, &body(&secret, 1));
        std::thread::sleep(CHECK_EVERY * 2);
        let since = Instant::now();
        games.close();
        assert!(since.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_program_that_stalls_holds_up_nobody() {
        let pc = pc("0");
        pc.games.switch(true).unwrap();
        let mut stalled = TcpStream::connect(("127.0.0.1", pc.port)).unwrap();
        write!(stalled, "POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 5000\r\n\r\n{{").unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let (sender, answer) = mpsc::channel();
        let (port, text) = (pc.port, body(&pc.controller.settings().cs2_secret.unwrap(), 1));
        std::thread::spawn(move || sender.send(post(port, &text)));
        assert_eq!(answer.recv_timeout(Duration::from_secs(3)).as_deref(), Ok("200"));
        let since = Instant::now();
        pc.games.close();
        assert!(since.elapsed() < Duration::from_secs(3));
        drop(stalled);
    }

    #[test]
    fn closing_frees_the_address() {
        let pc = pc("0");
        pc.games.switch(true).unwrap();
        let since = Instant::now();
        pc.games.close();
        pc.games.close();
        assert!(since.elapsed() < Duration::from_secs(5));
        let since = Instant::now();
        while std::net::TcpListener::bind(("127.0.0.1", pc.port)).is_err() {
            assert!(since.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn a_minute_without_reports_means_closed() {
        let at = Instant::now();
        assert!(!is_open(None, at));
        assert!(is_open(Some(at), at + Duration::from_secs(59)));
        assert!(!is_open(Some(at), at + Duration::from_secs(60)));
    }

    #[test]
    fn steam_folders_can_be_looked_up() {
        // Whatever there is on this computer, it is no error.
        assert!(steam_folders().iter().all(|folder| folder.is_absolute()));
    }
}
