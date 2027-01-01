//! Shows on Discord that openclip is on, for people who turn that on. Discord on the same computer
//! listens on a pipe or a socket, and passes it on to their friends. It hears which of the games that
//! openclip knows is open, and nothing else: no titles, levels, maps or names.

use openclip_core::controller::Controller;
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    time::{Duration, Instant},
};

/// What Discord knows openclip by. It's public, and comes from making an application at
/// https://discord.com/developers/applications. Without one, the switch isn't shown.
const APPLICATION: &str = "";

const LOOK_EVERY: Duration = Duration::from_secs(5);
/// Discord ignores programs that change it more often than this.
const CHANGE_EVERY: Duration = Duration::from_secs(15);
/// Said again this often, which also notices a Discord that was closed.
const REPEAT_EVERY: Duration = Duration::from_secs(60);
/// How long to wait for a Discord that isn't open, or doesn't want to.
const TRY_EVERY: Duration = Duration::from_secs(30);

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
const LARGEST_ANSWER: u32 = 1_000_000;

/// For a trial, the variable can stand in for the application that isn't there yet.
fn application() -> Option<String> {
    let id = std::env::var("OPENCLIP_DISCORD_APPLICATION").unwrap_or_else(|_| APPLICATION.into());
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

pub fn is_possible() -> bool {
    application().is_some()
}

/// What to show now, or `None` for nothing.
pub fn now(controller: &Controller) -> Option<Value> {
    let (settings, status) = (controller.settings(), controller.status());
    if !settings.discord_presence || !status.buffering {
        return None;
    }
    let game = controller.open_game().map(|game| game.name());
    Some(activity(game, status.session, status.buffering_since_ms))
}

fn activity(game: Option<&str>, session: bool, since_ms: Option<u64>) -> Value {
    let details = match game {
        Some(game) => format!("Clipping {game}"),
        None => "Ready to clip".into(),
    };
    let mut activity = json!({ "details": details, "instance": false });
    if session {
        activity["state"] = "Recording a session".into();
    }
    if let Some(ms) = since_ms {
        activity["timestamps"] = json!({ "start": ms / 1000 });
    }
    activity
}

/// Keeps Discord up to date for as long as openclip runs. Only this thread ever waits for Discord.
pub fn keep(now: impl Fn() -> Option<Value>) {
    let Some(application) = application() else { return };
    let mut keeper = Keeper::default();
    loop {
        keeper.look(now(), Instant::now(), || connect(&application));
        std::thread::sleep(LOOK_EVERY);
    }
}

/// What Discord was told, and when.
struct Keeper<S> {
    discord: Option<S>,
    shown: Option<Value>,
    told: Option<Instant>,
    failed: Option<Instant>,
}

impl<S> Default for Keeper<S> {
    fn default() -> Self {
        Self { discord: None, shown: None, told: None, failed: None }
    }
}

impl<S: Read + Write> Keeper<S> {
    fn look(&mut self, show: Option<Value>, now: Instant, connect: impl FnOnce() -> io::Result<S>) {
        let passed = |since: Option<Instant>, time| since.is_none_or(|t| now - t >= time);
        let Some(show) = show else {
            // Discord forgets what a program showed once that hangs up.
            self.discord = None;
            self.shown = None;
            return;
        };
        let new = self.shown.as_ref() != Some(&show);
        let wait = if new { CHANGE_EVERY } else { REPEAT_EVERY };
        if !passed(self.told, wait) || !passed(self.failed, TRY_EVERY) {
            return;
        }
        let told = match self.discord.take() {
            Some(discord) => Ok(discord),
            None => connect(),
        }
        .and_then(|mut discord| tell(&mut discord, &show).map(|()| discord));
        match told {
            Ok(discord) => {
                self.discord = Some(discord);
                self.shown = Some(show);
                self.told = Some(now);
                self.failed = None;
            }
            Err(e) => {
                // Most often Discord just isn't open.
                log::debug!("not shown on Discord: {e}");
                self.shown = None;
                self.failed = Some(now);
            }
        }
    }
}

fn connect(application: &str) -> io::Result<impl Read + Write> {
    let mut discord = open()?;
    send(&mut discord, HANDSHAKE, &json!({ "v": 1, "client_id": application }))?;
    answer(&mut discord)?;
    Ok(discord)
}

fn tell(discord: &mut (impl Read + Write), activity: &Value) -> io::Result<()> {
    let arguments = json!({ "pid": std::process::id(), "activity": activity });
    // Discord repeats the nonce in its answer. Questions are asked one at a time, so it can be the same.
    let message = json!({ "cmd": "SET_ACTIVITY", "args": arguments, "nonce": "openclip" });
    send(discord, FRAME, &message)?;
    answer(discord)
}

/// In one piece, because Discord hangs up on a message that arrives in two.
fn send(discord: &mut impl Write, kind: u32, message: &Value) -> io::Result<()> {
    let text = message.to_string();
    let length = u32::try_from(text.len()).map_err(io::Error::other)?;
    let mut bytes = Vec::with_capacity(text.len() + 8);
    bytes.extend(kind.to_le_bytes());
    bytes.extend(length.to_le_bytes());
    bytes.extend(text.into_bytes());
    discord.write_all(&bytes)?;
    discord.flush()
}

/// Reads until Discord has answered. Fails if it said no.
fn answer(discord: &mut (impl Read + Write)) -> io::Result<()> {
    loop {
        let (mut kind, mut length) = ([0; 4], [0; 4]);
        discord.read_exact(&mut kind)?;
        discord.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length);
        if length > LARGEST_ANSWER {
            return Err(io::Error::other("an answer that is far too long"));
        }
        let mut text = vec![0; length as usize];
        discord.read_exact(&mut text)?;
        let message: Value = serde_json::from_slice(&text).unwrap_or_default();
        match u32::from_le_bytes(kind) {
            PING => send(discord, PONG, &message)?,
            FRAME if message["evt"] != "ERROR" => return Ok(()),
            // The answer also says whose Discord it is, which is nobody's business.
            FRAME => return Err(io::Error::other(format!("refused: {}", message["data"]["code"]))),
            CLOSE => return Err(io::Error::other(format!("hung up: {}", message["code"]))),
            _ => {}
        }
    }
}

/// The first Discord that is there. More than one can be open.
#[cfg(windows)]
fn open() -> io::Result<std::fs::File> {
    let open = |n| {
        let path = format!(r"\\.\pipe\discord-ipc-{n}");
        std::fs::File::options().read(true).write(true).open(path)
    };
    (0..10).find_map(|n| open(n).ok()).ok_or_else(|| io::ErrorKind::NotFound.into())
}

#[cfg(unix)]
fn open() -> io::Result<std::os::unix::net::UnixStream> {
    let folders = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].map(std::env::var_os);
    let folders = folders.into_iter().flatten().chain(["/tmp".into()]);
    let discord = sockets(folders.map(std::path::PathBuf::from))
        .find_map(|path| std::os::unix::net::UnixStream::connect(path).ok())
        .ok_or(io::ErrorKind::NotFound)?;
    discord.set_read_timeout(Some(Duration::from_secs(10)))?;
    discord.set_write_timeout(Some(Duration::from_secs(10)))?;
    Ok(discord)
}

/// Where Discord may listen. Flatpak and Snap give it folders of its own.
#[cfg(any(unix, test))]
fn sockets(
    folders: impl Iterator<Item = std::path::PathBuf>,
) -> impl Iterator<Item = std::path::PathBuf> {
    const INSIDE: [&str; 8] = [
        "",
        "app/com.discordapp.Discord",
        "app/com.discordapp.DiscordCanary",
        "app/dev.vencord.Vesktop",
        ".flatpak/com.discordapp.Discord/xdg-run",
        ".flatpak/dev.vencord.Vesktop/xdg-run",
        "snap.discord",
        "snap.discord-canary",
    ];
    folders.flat_map(|folder| {
        INSIDE.into_iter().flat_map(move |inside| {
            let folder = folder.join(inside);
            (0..10).map(move |n| folder.join(format!("discord-ipc-{n}")))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    /// Says what it was given to say, and notes down what it hears.
    #[derive(Default, Clone)]
    struct Discord(Rc<RefCell<Talk>>);

    #[derive(Default)]
    struct Talk {
        answers: Vec<u8>,
        heard: Vec<Vec<u8>>,
    }

    impl Discord {
        fn saying(answers: &[(u32, &str)]) -> Self {
            let discord = Self::default();
            for (kind, text) in answers {
                let answers = &mut discord.0.borrow_mut().answers;
                answers.extend(kind.to_le_bytes());
                answers.extend((text.len() as u32).to_le_bytes());
                answers.extend(text.bytes());
            }
            discord
        }

        fn heard(&self) -> Vec<(u32, Value)> {
            let read = |message: &Vec<u8>| {
                let number =
                    |at: usize| u32::from_le_bytes(message[at..at + 4].try_into().unwrap());
                assert_eq!(number(4) as usize, message.len() - 8);
                (number(0), serde_json::from_slice(&message[8..]).unwrap())
            };
            self.0.borrow().heard.iter().map(read).collect()
        }
    }

    impl Read for Discord {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            let answers = &mut self.0.borrow_mut().answers;
            let count = answers.as_slice().read(to)?;
            answers.drain(..count);
            Ok(count)
        }
    }

    impl Write for Discord {
        fn write(&mut self, message: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().heard.push(message.to_vec());
            Ok(message.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    const YES: (u32, &str) = (FRAME, r#"{"cmd":"SET_ACTIVITY","evt":null}"#);

    #[test]
    fn says_what_is_played_and_nothing_else() {
        let show = activity(Some("Counter-Strike 2"), true, Some(1_767_200_000_500));
        assert_eq!(
            show,
            json!({
                "details": "Clipping Counter-Strike 2",
                "state": "Recording a session",
                "timestamps": { "start": 1_767_200_000 },
                "instance": false,
            })
        );
        assert_eq!(activity(None, false, None)["details"], "Ready to clip");
    }

    #[test]
    fn shows_nothing_unless_asked_to() {
        let dir = tempfile::tempdir().unwrap();
        let controller = Controller::open(&dir.path().join("data"), dir.path()).unwrap();
        assert!(!controller.settings().discord_presence);
        assert_eq!(now(&controller), None);
        let on = serde_json::from_str(r#"{"discord_presence":true}"#).unwrap();
        controller.change_settings(on).unwrap();
        assert_eq!(now(&controller), None, "the recorder is off");
    }

    #[test]
    fn a_message_goes_out_in_one_piece() {
        let mut discord = Discord::saying(&[(PING, r#"{"n":1}"#), YES]);
        tell(&mut discord, &json!({ "details": "é" })).unwrap();
        let heard = discord.heard();
        assert_eq!(heard.len(), 2);
        assert_eq!((heard[0].0, &heard[0].1["cmd"]), (FRAME, &json!("SET_ACTIVITY")));
        assert_eq!(heard[0].1["args"]["activity"]["details"], "é");
        assert_eq!(heard[1], (PONG, json!({ "n": 1 })));
    }

    #[test]
    fn a_refusal_or_nonsense_is_an_error() {
        for answers in [
            &[(FRAME, r#"{"evt":"ERROR","data":{"code":4000}}"#)][..],
            &[(CLOSE, r#"{"code":4000,"message":"Invalid Client ID"}"#)],
            &[],
        ] {
            assert!(tell(&mut Discord::saying(answers), &json!({})).is_err());
        }
        let long = Discord::default();
        long.0.borrow_mut().answers.extend([1, 0, 0, 0, 255, 255, 255, 255]);
        assert!(tell(&mut long.clone(), &json!({})).is_err());
    }

    #[test]
    fn tells_discord_only_when_there_is_something_new() {
        let (start, s) = (Instant::now(), Duration::from_secs);
        let discord = Discord::saying(&[YES; 9]);
        let mut keeper = Keeper::default();
        let mut look = |what: Option<&str>, at| {
            keeper.look(what.map(|w| json!(w)), start + s(at), || Ok(discord.clone()));
            discord.0.borrow().heard.len()
        };
        assert_eq!(look(None, 0), 0);
        assert_eq!(look(Some("one"), 5), 1);
        assert_eq!(look(Some("one"), 10), 1);
        assert_eq!(look(Some("two"), 15), 1, "that is too soon");
        assert_eq!(look(Some("two"), 20), 2);
        assert_eq!(look(Some("two"), 75), 2);
        assert_eq!(look(Some("two"), 80), 3);
        assert_eq!(look(None, 85), 3);
        assert!(keeper.discord.is_none(), "hanging up is how it goes away");
    }

    #[test]
    fn a_discord_that_is_not_open_is_tried_again_later() {
        let (start, s) = (Instant::now(), Duration::from_secs);
        let (mut keeper, mut tries) = (Keeper::<Discord>::default(), 0);
        for at in (0..=60).step_by(5) {
            keeper.look(Some(json!("one")), start + s(at), || {
                tries += 1;
                Err(io::ErrorKind::NotFound.into())
            });
        }
        assert_eq!(tries, 3);
    }

    #[test]
    fn looks_where_flatpak_and_snap_put_discord() {
        let all: Vec<_> = sockets(["/run/user/1000".into()].into_iter()).collect();
        for path in [
            "discord-ipc-0",
            "app/com.discordapp.Discord/discord-ipc-0",
            "snap.discord/discord-ipc-9",
        ] {
            assert!(all.contains(&std::path::Path::new("/run/user/1000").join(path)), "{path}");
        }
    }
}
