use super::*;
use crate::{
    pretend::{Fault, Google},
    sign_in::{Client, SignIn},
};
use tempfile::TempDir;

static GO: AtomicBool = AtomicBool::new(false);
const S: usize = STEP as usize;

fn drive(google: &Google) -> Drive {
    let client = Client { client_id: "the app".into(), client_secret: None };
    let patience = Duration::from_secs(10);
    let sign_in = SignIn::start(client, google.sign_in(), patience, &GO, |url| {
        google.browser(url, "code=the+code");
    });
    let pace = Pace {
        part: 2 * STEP,
        first_wait: Duration::from_millis(1),
        patience: Duration::from_millis(400),
    };
    Drive::at(&google.address, sign_in.unwrap(), pace)
}

/// A clip of this many bytes, ready to be sent.
fn clip(bytes: usize) -> (Google, Drive, TempDir, Upload) {
    let google = Google::start();
    let drive = drive(&google);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Clip.mp4");
    fs::write(&path, (0..bytes).map(|n| (n / 7) as u8).collect::<Vec<_>>()).unwrap();
    let upload = drive.prepare(&path, "Clip [k7].mp4", "root", "k7", &GO).unwrap();
    (google, drive, dir, upload)
}

fn sent(drive: &Drive, upload: &mut Upload) -> Result<Remote> {
    drive.upload(upload, &GO, |_, _| {})
}

/// There is one file in the cloud, and it's the right one.
fn arrived_once(google: &Google, upload: &Upload) {
    let google = google.lock();
    assert_eq!(google.files.len(), 1);
    assert_eq!(google.files[&upload.file].data, fs::read(&upload.path).unwrap());
}

#[test]
fn sends_a_clip_in_parts_and_proves_it() {
    let (google, drive, _dir, mut upload) = clip(5 * S + 3);
    let mut steps = Vec::new();
    let remote = drive.upload(&mut upload, &GO, |_, at| steps.push(at as usize)).unwrap();
    assert_eq!(steps, [0, 2 * S, 4 * S, 5 * S + 3]);
    assert_eq!((remote.clip(), remote.name.as_str()), (Some("k7"), "Clip [k7].mp4"));
    drive.prove(&upload, &upload.path, &GO).unwrap();
    arrived_once(&google, &upload);
    assert_eq!(google.lock().came_in, 5 * S + 3);
}

#[test]
fn a_cut_line_costs_only_what_was_on_the_way() {
    let (google, drive, _dir, mut upload) = clip(6 * S);
    let faults =
        [Fault::CutAfter(S + 9), Fault::CutAfter(0), Fault::Status(503, ""), Fault::CutAfter(5)];
    google.lock().faults.extend(faults);
    sent(&drive, &mut upload).unwrap();
    arrived_once(&google, &upload);
    let google = google.lock();
    assert_eq!(google.begun, 1);
    assert!(google.came_in <= 6 * S + 9 + 2 * S + 5, "{}", google.came_in);
}

#[test]
fn a_lost_answer_makes_no_second_file() {
    for bytes in [S, 4 * S] {
        let (google, drive, _dir, mut upload) = clip(bytes);
        google.lock().faults.extend([Fault::NoAnswer, Fault::NoAnswer]);
        sent(&drive, &mut upload).unwrap();
        arrived_once(&google, &upload);
        // Not even if nobody remembers that it was sent.
        upload.session = None;
        sent(&drive, &mut upload).unwrap();
        arrived_once(&google, &upload);
        assert_eq!(google.lock().begun, 1);
    }
}

#[test]
fn goes_on_after_openclip_was_closed() {
    let (google, drive, _dir, mut upload) = clip(6 * S);
    let stop = AtomicBool::new(false);
    let mut kept = String::new();
    let result = drive.upload(&mut upload, &stop, |upload, at| {
        kept = serde_json::to_string(upload).unwrap();
        stop.store(at as usize == 4 * S, Relaxed);
    });
    assert!(matches!(result, Err(Error::Stopped)));
    assert!(google.lock().files.is_empty());
    let mut upload: Upload = serde_json::from_str(&kept).unwrap();
    sent(&drive, &mut upload).unwrap();
    arrived_once(&google, &upload);
    assert_eq!(google.lock().came_in, 6 * S);
}

#[test]
fn starts_over_when_google_forgot_the_upload() {
    let (google, drive, _dir, mut upload) = clip(4 * S);
    google.lock().faults.extend([Fault::CutAfter(S), Fault::Forget]);
    sent(&drive, &mut upload).unwrap();
    arrived_once(&google, &upload);
    assert_eq!(google.lock().begun, 2);
}

#[test]
fn gives_up_after_a_while_and_can_go_on() {
    let (google, drive, _dir, mut upload) = clip(4 * S);
    google.lock().faults.extend((0..1000).map(|_| Fault::CutAfter(0)));
    let started = Instant::now();
    assert!(matches!(sent(&drive, &mut upload), Err(Error::Unreachable(_))));
    assert!(started.elapsed() < Duration::from_secs(5));
    google.lock().faults.clear();
    sent(&drive, &mut upload).unwrap();
    arrived_once(&google, &upload);
}

#[test]
fn asks_the_player_instead_of_trying_again() {
    let (google, drive, _dir, mut upload) = clip(S);
    google.lock().faults.push_back(Fault::Status(403, "storageQuotaExceeded"));
    assert!(matches!(sent(&drive, &mut upload), Err(Error::Full)));
    assert!(upload.session.is_none(), "Google wants a new start");
    google.lock().faults.push_back(Fault::Status(403, "forbidden"));
    assert!(matches!(sent(&drive, &mut upload), Err(Error::Refused(403, _))));
    google.lock().faults.push_back(Fault::Status(403, "userRateLimitExceeded"));
    sent(&drive, &mut upload).unwrap();
    let token = drive.sign_in.token().unwrap();
    google.lock().withdrawn = true;
    drive.sign_in.refused(&token);
    assert!(matches!(drive.look_up(&upload.file), Err(Error::SignIn(_))));
}

#[test]
fn renews_the_sign_in_by_itself() {
    let (google, drive, _dir, mut upload) = clip(S);
    // Google ended it earlier than it said.
    let _other = self::drive(&google);
    sent(&drive, &mut upload).unwrap();
    arrived_once(&google, &upload);
}

/// Runs it, and fails if it takes long. Otherwise a loop without an end would end the tests too.
fn soon<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
    let (send, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || send.send(run()));
    done.recv_timeout(Duration::from_secs(7)).expect("it ends by itself")
}

#[test]
fn stops_in_the_middle_of_a_part() {
    let (google, drive, _dir, mut upload) = clip(4 * S);
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    {
        let mut google = google.lock();
        google.stop = Some(stop.clone());
        google.faults.push_back(Fault::Silent(9));
    }
    let result = soon(move || drive.upload(&mut upload, &stop, |_, _| {}));
    assert!(matches!(result, Err(Error::Stopped)), "{result:?}");
    assert_eq!(google.lock().parts, 1);
}

#[test]
fn a_silent_line_is_a_dead_one() {
    let (google, mut drive, dir, mut upload) = clip(4 * S);
    drive.pace.patience = Duration::from_secs(10);
    google.lock().faults.push_back(Fault::Silent(S));
    let (drive, upload, remote) = soon(move || {
        let remote = sent(&drive, &mut upload).unwrap();
        (drive, upload, remote)
    });
    arrived_once(&google, &upload);
    google.lock().silent_download = true;
    let wanted = dir.path().join("Back.mp4");
    let back = soon(move || drive.download(&remote, &wanted, &GO, |_| {}).unwrap());
    assert_eq!(fs::read(back).unwrap(), fs::read(&upload.path).unwrap());
}

#[test]
fn gives_up_when_nothing_arrives_although_google_answers() {
    for fault in [|| Fault::Ignore, || Fault::Forget] {
        let (google, drive, _dir, mut upload) = clip(4 * S);
        google.lock().faults.extend((0..1000).map(|_| fault()));
        let (result, drive, mut upload) = soon(move || (sent(&drive, &mut upload), drive, upload));
        assert!(matches!(result, Err(Error::Unreachable(_))), "{result:?}");
        let mut state = google.lock();
        assert!(state.parts < 20 && state.begun <= 4, "{} {}", state.parts, state.begun);
        state.faults.clear();
        drop(state);
        sent(&drive, &mut upload).unwrap();
        arrived_once(&google, &upload);
    }
}

#[test]
fn starts_anew_when_google_wants_that() {
    for status in [400, 401, 410] {
        let (google, drive, _dir, mut upload) = clip(4 * S);
        google.lock().faults.extend([Fault::CutAfter(S), Fault::Status(status, "")]);
        sent(&drive, &mut upload).unwrap();
        arrived_once(&google, &upload);
        assert_eq!(google.lock().begun, 2);
    }
}

#[test]
fn another_account_proves_nothing() {
    let (google, drive, _dir, mut upload) = clip(S);
    sent(&drive, &mut upload).unwrap();
    google.lock().account = "someone else".into();
    let other = self::drive(&google);
    assert!(matches!(other.prove(&upload, &upload.path, &GO), Err(Error::OtherAccount)));
    assert!(matches!(sent(&other, &mut upload), Err(Error::OtherAccount)));
}

#[test]
fn secrets_stay_out_of_messages() {
    let (_google, _drive, _dir, mut upload) = clip(S);
    upload.session = Some("secret".into());
    assert_eq!(format!("{upload:?}"), format!("Upload of {S} bytes to {}", upload.file));
}

#[test]
fn only_the_same_file_counts_as_proof() {
    let (google, drive, _dir, mut upload) = clip(S);
    let why = |drive: &Drive, upload: &Upload| match drive.prove(upload, &upload.path, &GO) {
        Err(Error::Different(why)) => why,
        other => panic!("{other:?}"),
    };
    assert_eq!(why(&drive, &upload), "it isn't there");
    sent(&drive, &mut upload).unwrap();
    drive.trash(&upload.file).unwrap();
    assert_eq!(why(&drive, &upload), "it's in the trash");
    {
        let mut google = google.lock();
        let file = google.files.get_mut(&upload.file).unwrap();
        file.trashed = false;
        file.data[9] ^= 1; // the right size, but other content
    }
    assert_eq!(why(&drive, &upload), "another checksum");
    google.lock().files.get_mut(&upload.file).unwrap().data.push(0);
    assert_eq!(why(&drive, &upload), "another size");
}

#[test]
fn a_clip_that_changed_on_the_way_is_not_taken_for_proven() {
    let (google, drive, dir, mut upload) = clip(4 * S);
    let path = upload.path.clone();
    let result = drive.upload(&mut upload, &GO, |_, at| {
        if at as usize == 2 * S {
            fs::write(&path, vec![1; 4 * S]).unwrap();
        }
    });
    assert!(matches!(result, Err(Error::Changed)));
    assert!(path.exists() && google.lock().files[&upload.file].trashed);
    // Another PC can tell, even if someone takes it out of the trash.
    google.lock().files.get_mut(&upload.file).unwrap().trashed = false;
    let clips = drive.clips().unwrap();
    assert!(!clips[0].is_whole());
    let back = drive.download(&clips[0], &dir.path().join("Back.mp4"), &GO, |_| {});
    assert!(matches!(back, Err(Error::Different(_))));
}

#[test]
fn an_empty_or_missing_file_is_not_sent() {
    let google = Google::start();
    let (drive, file) = (drive(&google), tempfile::NamedTempFile::new().unwrap());
    for path in [file.path(), Path::new("not there")] {
        assert!(matches!(drive.prepare(path, "a", "root", "k", &GO), Err(Error::File(_))));
    }
}

#[test]
fn gets_a_clip_back_without_replacing_another() {
    let (google, drive, dir, mut upload) = clip(5 * S);
    let remote = sent(&drive, &mut upload).unwrap();
    google.lock().cut_download = Some(2 * S + 1);
    let back = drive.download(&remote, &upload.path, &GO, |_| {}).unwrap();
    assert_eq!(back, dir.path().join("Clip (2).mp4"));
    assert_eq!(fs::read(&back).unwrap(), fs::read(&upload.path).unwrap());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn a_damaged_or_stopped_download_leaves_nothing() {
    let (google, drive, dir, mut upload) = clip(5 * S);
    let remote = sent(&drive, &mut upload).unwrap();
    let stop = AtomicBool::new(false);
    let stopped = drive.download(&remote, &upload.path, &stop, |_| stop.store(true, Relaxed));
    assert!(matches!(stopped, Err(Error::Stopped)));
    google.lock().files.get_mut(&upload.file).unwrap().data[S] ^= 1;
    let damaged = drive.download(&remote, &upload.path, &GO, |_| {});
    assert!(matches!(damaged, Err(Error::Different(_))));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn folders_are_made_once() {
    let google = Google::start();
    let drive = drive(&google);
    let game = Some("Tom's \\ Game");
    let first = drive.folder(game, "2027-01").unwrap();
    assert_eq!(drive.folder(game, "2027-01").unwrap(), first);
    assert_ne!(drive.folder(game, "2027-02").unwrap(), first);
    assert_eq!(google.lock().files.len(), 4);
}

#[test]
fn another_pc_finds_every_clip() {
    let (google, drive, dir, mut upload) = clip(S);
    drive.folder(None, "2027-01").unwrap();
    sent(&drive, &mut upload).unwrap();
    for clip in ["b", "c"] {
        let mut upload = drive.prepare(&upload.path, "same name", "root", clip, &GO).unwrap();
        sent(&drive, &mut upload).unwrap();
    }
    google.lock().page = 1;
    drop((drive, dir));
    let mut clips: Vec<_> = self::drive(&google).clips().unwrap();
    clips.sort_by(|a, b| a.clip().cmp(&b.clip()));
    assert_eq!(clips.iter().filter_map(Remote::clip).collect::<Vec<_>>(), ["b", "c", "k7"]);
}

#[test]
fn shares_and_stops_sharing() {
    let (google, drive, _dir, mut upload) = clip(S);
    sent(&drive, &mut upload).unwrap();
    assert!(!google.lock().files[&upload.file].shared);
    let share = drive.share(&upload.file).unwrap();
    assert!(share.link.starts_with("https://"));
    assert!(google.lock().files[&upload.file].shared);
    for _ in 0..2 {
        drive.stop_sharing(&share).unwrap();
        assert!(!google.lock().files[&upload.file].shared);
    }
    // Nobody knows, so it isn't called stopped.
    google.lock().files.clear();
    assert!(drive.stop_sharing(&share).is_err());
}

#[test]
fn says_how_much_is_free() {
    let account = drive(&Google::start()).account().unwrap();
    assert_eq!(account, Account { name: "player@example.com".into(), free: Some(10_000_000_000) });
}
