//! What has to hold before anybody trusts openclip with a copy.

use super::*;
use crate::{
    cloud::{files, folder, record::Clip, Extension},
    stops,
};
use tempfile::TempDir;

const NAME: &str = "Clip 2027-01-01 18-07-00.mp4";
const HIGHLIGHT: &str = "Clip 2027-01-01 18-07-00 highlight 1.mp4";

struct Pc {
    dir: TempDir,
    c: Controller,
}

impl Pc {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let c = open(&dir.path().join("data"), &dir.path().join("videos"));
        Self { dir, c }
    }

    /// Closes openclip and opens it again.
    fn reopen(&mut self) {
        self.c = open(&self.dir.path().join("data"), &self.videos());
    }

    fn videos(&self) -> PathBuf {
        self.dir.path().join("videos")
    }

    fn data(&self, name: &str) -> PathBuf {
        self.dir.path().join("data").join(name)
    }

    fn add(&self, name: &str, content: &str) -> Recording {
        let path = self.videos().join(name);
        fs::create_dir_all(self.videos()).unwrap();
        fs::write(&path, content).unwrap();
        let mut library = lock(&self.c.library);
        let r = library.add(&path, Kind::Clip, "a title", 30_000).unwrap();
        library.set_game(r.id, Some("Counter-Strike 2".into())).unwrap()
    }

    fn work(&self) {
        self.c.retry_copies();
        for _ in 0..50 {
            if !self.c.work_on_copies(&|| false, &|_| ()) {
                return;
            }
        }
        panic!("it never ends");
    }

    fn back_up(&self, r: &Recording) {
        self.c.back_up(&[r.id]).unwrap();
        self.work();
        assert_eq!(self.mark(r), Some(Mark::Copied), "{:?}", self.c.extension_status());
    }

    fn mark(&self, r: &Recording) -> Option<Mark> {
        self.c.copy_marks(std::slice::from_ref(r)).get(&r.id).map(|m| m.state)
    }

    fn only_copy(&self) -> StoredCopy {
        let mut copies = self.c.copies().unwrap();
        assert_eq!(copies.len(), 1);
        copies.remove(0)
    }

    fn get_back(&self) -> Recording {
        let id = self.only_copy().id;
        self.c.get_back(&id, &Cancel::default(), &|_| ()).unwrap()
    }
}

fn open(data: &Path, videos: &Path) -> Controller {
    let c = Controller::open(data, videos).unwrap();
    c.search_first(c.unlisted());
    c
}

/// Everything under the folder, without openclip's own mark.
fn stored(picked: &Path, ending: &str) -> Vec<PathBuf> {
    fn walk(dir: &Path, all: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            if entry.path().is_dir() {
                walk(&entry.path(), all);
            } else {
                all.push(entry.path());
            }
        }
    }
    let mut all = Vec::new();
    walk(&picked.join(folder::NAME), &mut all);
    all.retain(|p| p.to_string_lossy().ends_with(ending) && !p.ends_with("openclip.json"));
    all
}

fn with_folder() -> (Pc, TempDir) {
    let (pc, cloud) = (Pc::new(), tempfile::tempdir().unwrap());
    pc.c.turn_on_folder(cloud.path()).unwrap();
    (pc, cloud)
}

fn away(cloud: &TempDir) -> (PathBuf, PathBuf) {
    (cloud.path().join(folder::NAME), cloud.path().join("unplugged"))
}

// 1. and 2. What comes back

#[test]
fn a_deleted_clip_comes_back_as_it_was() {
    let (pc, cloud) = with_folder();
    let r = pc.add(NAME, "the clip");
    pc.c.rename(r.id, "Ace on Mirage").unwrap();
    pc.c.set_favorite(r.id, true).unwrap();
    pc.back_up(&r);
    let before = pc.c.recording(r.id).unwrap();
    let video = stored(cloud.path(), ".mp4").remove(0);
    let name = video.file_name().unwrap().to_str().unwrap();
    assert!(video.parent().unwrap().ends_with("Counter-Strike 2/2027-01"), "{video:?}");
    assert_eq!(files::id_in(name).unwrap(), pc.only_copy().id);

    pc.c.delete(r.id).unwrap();
    assert!(!r.path.exists() && video.exists(), "the copy stays");
    assert_eq!(pc.only_copy().here, None);
    let after = pc.get_back();
    assert_eq!(after, Recording { id: after.id, ..before });
    assert_eq!(fs::read_to_string(&after.path).unwrap(), "the clip");
    assert_eq!(pc.c.recordings(), std::slice::from_ref(&after));
    assert_eq!(pc.mark(&after), Some(Mark::Copied));
    assert_eq!(pc.only_copy().here, Some(after.id));
    assert_eq!(pc.get_back().id, after.id, "what is there isn't fetched again");
}

#[test]
fn a_highlight_stays_one_even_if_its_name_is_taken() {
    let (pc, _cloud) = with_folder();
    let r = pc.add(HIGHLIGHT, "first");
    pc.back_up(&r);
    pc.c.delete(r.id).unwrap();
    let other = pc.add(HIGHLIGHT, "other");
    let back = pc.get_back();
    assert!(back.is_highlight(), "{:?}", back.path);
    assert_eq!(fs::read_to_string(other.path).unwrap(), "other");
    assert_eq!(fs::read_to_string(back.path).unwrap(), "first");
    assert_eq!(pc.c.recordings().len(), 2);
}

#[test]
fn a_star_given_while_unplugged_gets_there_later() {
    let (pc, cloud) = with_folder();
    let r = pc.add(NAME, "a");
    pc.back_up(&r);
    let (there, gone) = away(&cloud);
    fs::rename(&there, &gone).unwrap();
    pc.c.set_favorite(r.id, true).unwrap();
    pc.c.rename(r.id, "renamed").unwrap();
    pc.work();
    assert!(!there.exists(), "nothing is written where the folder isn't");
    pc.c.delete(r.id).unwrap();
    fs::rename(&gone, &there).unwrap();
    pc.work();
    assert_eq!(stored(cloud.path(), ".json").len(), 2, "the old one stays");
    let second = Pc::new();
    second.c.turn_on_folder(cloud.path()).unwrap();
    let back = second.get_back();
    assert_eq!((back.title.as_str(), back.favorite), ("renamed", true));
}

#[test]
fn another_computer_finds_and_gets_it() {
    let (pc, cloud) = with_folder();
    let r = pc.add(HIGHLIGHT, "the clip");
    pc.back_up(&r);
    let second = Pc::new();
    second.c.turn_on_folder(cloud.path()).unwrap();
    let copy = second.only_copy();
    assert_eq!((copy.title.as_str(), copy.here, copy.highlight), ("a title", None, true));
    let back = second.get_back();
    assert_eq!((back.created_at, back.game), (r.created_at, r.game));
    second.work();
    assert_eq!(stored(cloud.path(), ".json").len(), 1, "nothing changed");
}

#[test]
fn a_name_from_the_folder_cannot_lead_anywhere_else() {
    let (pc, cloud) = with_folder();
    let r = pc.add(NAME, "a");
    pc.back_up(&r);
    pc.c.delete(r.id).unwrap();
    let info = stored(cloud.path(), ".json").remove(0);
    for name in ["../../evil.mp4", "Clip 2027-01-01 18-07-00 /../../x.mp4", "run.exe"] {
        let mut all: serde_json::Value = serde_json::from_slice(&fs::read(&info).unwrap()).unwrap();
        all["file"] = name.into();
        fs::write(&info, all.to_string()).unwrap();
        let back = pc.get_back();
        assert_eq!(back.path.parent(), Some(pc.videos().as_path()), "{name}");
        assert!(library::is_ours(&back.path));
        pc.c.delete(back.id).unwrap();
    }
}

#[test]
fn a_damaged_copy_is_not_given_back() {
    let (pc, cloud) = with_folder();
    let r = pc.add(NAME, "whole");
    pc.back_up(&r);
    pc.c.delete(r.id).unwrap();
    fs::write(stored(cloud.path(), ".mp4").remove(0), "wrong").unwrap();
    let got = pc.c.get_back(&pc.only_copy().id, &Cancel::default(), &|_| ());
    assert!(matches!(got, Err(Error::NotWhole)), "{got:?}");
    assert_eq!(fs::read_dir(pc.videos()).unwrap().count(), 0, "and nothing is left of it");
    assert!(pc.c.recordings().is_empty());
}

// 3. Stopped anywhere

#[test]
fn nothing_is_lost_wherever_openclip_ends() {
    let mut writes = 0;
    loop {
        let (mut pc, cloud) = with_folder();
        let r = pc.add(HIGHLIGHT, "the clip");
        pc.c.rename(r.id, "Ace").unwrap();
        pc.c.set_favorite(r.id, true).unwrap();
        let ended = stops::after(writes, || {
            pc.back_up(&r);
            pc.c.delete(r.id).unwrap();
            pc.get_back();
        });
        pc.reopen();
        let whole = |path: &Path| fs::read_to_string(path).is_ok_and(|t| t == "the clip");
        let here = pc.c.recordings();
        let there = stored(cloud.path(), ".mp4");
        let safe = here.iter().any(|r| whole(&r.path)) || there.iter().any(|p| whole(p));
        assert!(safe, "lost after {writes} writes");

        // And everything can still be finished.
        if let Some(r) = here.first() {
            assert!(r.title == "Ace" && r.favorite, "after {writes} writes: {r:?}");
            pc.back_up(r);
            pc.c.delete(r.id).unwrap();
        }
        let back = pc.get_back();
        assert!(whole(&back.path) && back.is_highlight(), "after {writes} writes");
        assert!(back.title == "Ace" && back.favorite, "after {writes} writes: {back:?}");
        assert_eq!(pc.c.recordings().len(), 1);
        pc.work();
        assert_eq!(stored(cloud.path(), ".mp4").len(), 1, "after {writes} writes");
        assert_eq!(stored(cloud.path(), ".part").len(), 0, "after {writes} writes");
        if ended {
            break;
        }
        writes += 1;
    }
    assert!(writes > 20, "only {writes} writes were tried");
}

// 4. The limits

fn set_limits(pc: &Pc) {
    pc.c.agree_to_limit(50, false).unwrap();
    pc.c.agree_to_limit(10, true).unwrap();
    assert!(pc.c.settings().storage_limit_deletes && pc.c.settings().highlight_limit_deletes);
}

/// Far more than every limit.
fn fill(pc: &Pc) -> usize {
    for n in 0..3 {
        pc.add(&format!("Clip 2027-01-01 18-07-0{n}.mp4"), &format!("clip {n}"));
        pc.add(&format!("Clip 2027-01-01 18-07-0{n} highlight 1.mp4"), &format!("high {n}"));
    }
    lock(&pc.c.library).pretend_size(900_000_000_000);
    6
}

#[test]
fn nothing_is_deleted_while_an_extension_is_on() {
    let (pc, cloud) = (Pc::new(), tempfile::tempdir().unwrap());
    set_limits(&pc);
    pc.c.turn_on_folder(cloud.path()).unwrap();
    let count = fill(&pc);
    let kept = |why: &str| assert_eq!(pc.c.recordings().len(), count, "{why}");
    pc.c.enforce_limit();
    kept("as after a clip, a highlight, a session or a trim");
    pc.c.agree_to_limit(25, false).unwrap();
    pc.c.agree_to_limit(5, true).unwrap();
    kept("another limit with a yes");
    pc.c.make_room(true, true).unwrap();
    kept("a yes");
    let change = |gb: u32| [("storage_limit_gb".to_owned(), gb.into())].into_iter().collect();
    pc.c.change_settings(change(30)).unwrap();
    kept("another limit");
    assert!(!pc.c.asks_by_itself());
    let (shown, real) = (pc.c.shown_settings(), pc.c.settings());
    assert_eq!((shown.storage_limit_gb, shown.highlight_limit_gb), (30, 5));
    // What an older openclip reads: no limit.
    assert_eq!((real.storage_limit_gb, real.highlight_limit_gb), (0, 0));
    pc.c.change_settings(change(0)).unwrap();
    assert_eq!(pc.c.shown_settings().storage_limit_gb, 0, "no limit can be chosen too");
}

#[test]
fn other_settings_leave_the_limits_alone() {
    let (pc, cloud) = (Pc::new(), tempfile::tempdir().unwrap());
    set_limits(&pc);
    pc.c.turn_on_folder(cloud.path()).unwrap();
    pc.c.change_settings([("fps".to_owned(), 30.into())].into_iter().collect()).unwrap();
    pc.c.move_recordings(&pc.dir.path().join("new"), &Cancel::default(), |_| ()).unwrap();
    assert_eq!(pc.c.shown_settings().storage_limit_gb, 50);
}

#[test]
fn turning_off_deletes_nothing_until_a_new_yes() {
    let (mut pc, cloud) = (Pc::new(), tempfile::tempdir().unwrap());
    set_limits(&pc);
    pc.c.turn_on_folder(cloud.path()).unwrap();
    pc.c.turn_off_extension().unwrap();
    let count = fill(&pc);
    pc.c.enforce_limit();
    assert_eq!(pc.c.recordings().len(), count);
    assert_eq!(pc.c.settings().storage_limit_gb, 0);
    let limits = pc.c.extension_status().limits.unwrap();
    assert_eq!((limits.storage_gb, limits.highlight_gb), (50, 10), "to say what they were");
    pc.reopen();
    assert_eq!(pc.c.extension_status().on, None);
    lock(&pc.c.library).pretend_size(900_000_000_000);
    pc.c.agree_to_limit(50, false).unwrap();
    assert!(pc.c.recordings().len() < count, "and then it works again");
}

// 5. and 6. What the question and the marks say

#[test]
fn delete_only_trusts_a_copy_it_has_just_seen() {
    let (pc, cloud) = with_folder();
    let r = pc.add(NAME, "a clip");
    assert_eq!(pc.c.look_up(r.id), LookUp::Unsure, "never backed up");
    pc.back_up(&r);
    assert_eq!(pc.c.look_up(r.id), LookUp::Whole);
    let video = stored(cloud.path(), ".mp4").remove(0);
    fs::write(&video, "a cliq").unwrap();
    assert_eq!(pc.c.look_up(r.id), LookUp::Unsure, "changed");
    fs::write(&video, "a clip").unwrap();
    assert_eq!(pc.c.look_up(r.id), LookUp::Whole);
    let info = stored(cloud.path(), ".json").remove(0);
    fs::rename(&info, info.with_extension("x")).unwrap();
    assert_eq!(pc.c.look_up(r.id), LookUp::Unsure, "without its information");
    fs::rename(info.with_extension("x"), &info).unwrap();
    assert_eq!(pc.c.look_up(r.id), LookUp::Whole);
    let (there, gone) = away(&cloud);
    fs::rename(&there, &gone).unwrap();
    assert_eq!(pc.c.look_up(r.id), LookUp::Unsure, "unplugged");
    assert_eq!(pc.mark(&r), Some(Mark::Copied), "which says nothing about the copy");
    fs::rename(&gone, &there).unwrap();
    fs::remove_file(&video).unwrap();
    assert_eq!(pc.c.look_up(r.id), LookUp::Unsure);
    assert_eq!(pc.mark(&r), Some(Mark::Gone));
    pc.back_up(&r);
    assert_eq!(pc.c.look_up(r.id), LookUp::Whole, "backed up again");
    pc.c.turn_off_extension().unwrap();
    assert_eq!(pc.c.look_up(r.id), LookUp::Off);
}

#[test]
fn the_same_name_again_is_another_clip() {
    let (pc, _cloud) = with_folder();
    let name = "Clip 2027-01-01 18-07-00 trim 1.mp4";
    let r = pc.add(name, "first");
    pc.back_up(&r);
    // Even as long, and written at the same moment.
    let modified = pc.only_record().modified_ms;
    pc.c.delete(r.id).unwrap();
    let second = pc.add(name, "other");
    set_modified(&second.path, modified);
    assert_eq!(pc.mark(&second), Some(Mark::Unsure));
    assert_eq!(pc.c.look_up(second.id), LookUp::Unsure);
    pc.work();
    assert_eq!(pc.mark(&second), None);
    pc.back_up(&second);
    assert_eq!(pc.c.copies().unwrap().len(), 2);
}

impl Pc {
    fn only_record(&self) -> Clip {
        let record = lock(&self.c.copies.record);
        assert_eq!(record.clips().len(), 1);
        record.clips()[0].clone()
    }
}

fn set_modified(path: &Path, ms: i64) {
    let at = std::time::UNIX_EPOCH + Duration::from_millis(ms as u64);
    fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
}

#[test]
fn a_clip_is_recognized_after_its_time_or_place_changed() {
    let (pc, cloud) = with_folder();
    let r = pc.add(NAME, "a clip");
    pc.back_up(&r);
    set_modified(&r.path, 1_700_000_000_000);
    assert_eq!(pc.mark(&r), Some(Mark::Unsure));
    pc.work();
    assert_eq!(pc.mark(&r), Some(Mark::Copied));
    pc.c.move_recordings(&pc.dir.path().join("new"), &Cancel::default(), |_| ()).unwrap();
    assert_eq!(pc.mark(&pc.c.recording(r.id).unwrap()), Some(Mark::Copied));
    assert_eq!(stored(cloud.path(), ".mp4").len(), 1);
}

// 7. Lost files

#[test]
fn a_lost_record_deletes_nothing_and_marks_nothing_wrongly() {
    for damage in [None, Some("{\"extension\": \"fol")] {
        let (mut pc, cloud) = (Pc::new(), tempfile::tempdir().unwrap());
        set_limits(&pc);
        pc.c.turn_on_folder(cloud.path()).unwrap();
        let count = fill(&pc);
        let file = pc.data("cloud.json");
        match damage {
            None => fs::remove_file(&file).unwrap(),
            Some(text) => fs::write(&file, text).unwrap(),
        }
        pc.reopen();
        lock(&pc.c.library).pretend_size(900_000_000_000);
        assert!(pc.c.extension_status().lost);
        pc.c.agree_to_limit(50, false).unwrap();
        pc.c.enforce_limit();
        assert_eq!(pc.c.recordings().len(), count, "{damage:?}");
        assert!(pc.c.copy_marks(&pc.c.recordings()).is_empty());
        pc.reopen();
        assert!(pc.c.extension_status().lost, "until the player has said something");
        pc.c.turn_off_extension().unwrap();
        pc.c.enforce_limit();
        assert!(!pc.c.extension_status().lost);
        assert_eq!(pc.c.recordings().len(), count, "nor after that");
    }
}

#[test]
fn a_lost_record_is_found_again_in_the_folder() {
    let (mut pc, cloud) = with_folder();
    let r = pc.add(NAME, "a clip");
    pc.back_up(&r);
    fs::remove_file(pc.data("cloud.json")).unwrap();
    pc.reopen();
    pc.c.turn_on_folder(cloud.path()).unwrap();
    pc.work();
    assert_eq!(pc.mark(&r), Some(Mark::Copied));
    assert_eq!(stored(cloud.path(), "").len(), 2, "without sending anything again");
}

#[test]
fn a_damaged_library_changes_no_copy() {
    let (mut pc, cloud) = with_folder();
    let r = pc.add(NAME, "a clip");
    pc.c.set_favorite(r.id, true).unwrap();
    pc.back_up(&r);
    fs::write(pc.data("library.json"), "{").unwrap();
    pc.reopen();
    pc.work();
    assert!(pc.only_copy().favorite, "a star that was lost here isn't lost there");
    assert_eq!(stored(cloud.path(), ".json").len(), 1);
}

// 9. Older and newer versions

#[test]
fn an_older_openclip_in_between_changes_nothing() {
    let (mut pc, cloud) = (Pc::new(), tempfile::tempdir().unwrap());
    set_limits(&pc);
    pc.c.turn_on_folder(cloud.path()).unwrap();
    // 0.3.0 writes its settings without what it doesn't know. Here somebody also set a limit in it.
    let file = pc.data("settings.json");
    let mut all: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(all["storage_limit_gb"], 0);
    all.as_object_mut().unwrap().remove("extension").unwrap();
    all["storage_limit_gb"] = 20.into();
    all["storage_limit_deletes"] = true.into();
    fs::write(&file, all.to_string()).unwrap();
    pc.reopen();
    let count = fill(&pc);
    pc.c.enforce_limit();
    assert_eq!(pc.c.recordings().len(), count);
    assert_eq!(pc.c.extension_status().on, Some(Extension::Folder));
    let shown = pc.c.shown_settings();
    assert_eq!((shown.storage_limit_gb, shown.highlight_limit_gb), (20, 10));
    assert_eq!(pc.c.settings().storage_limit_gb, 0);
}

#[test]
fn the_record_of_a_newer_openclip_stays_as_it_is() {
    for text in [r#"{"format": 2, "extension": "x"}"#, r#"{"format": 1, "extension": "x"}"#] {
        let (mut pc, cloud) = (Pc::new(), tempfile::tempdir().unwrap());
        set_limits(&pc);
        fs::write(pc.data("cloud.json"), text).unwrap();
        pc.reopen();
        let count = fill(&pc);
        pc.c.enforce_limit();
        assert_eq!(pc.c.recordings().len(), count);
        assert!(pc.c.extension_status().newer);
        assert!(pc.c.turn_on_folder(cloud.path()).is_err());
        assert!(pc.c.turn_off_extension().is_err());
        assert_eq!(fs::read_to_string(pc.data("cloud.json")).unwrap(), text);
    }
}

#[test]
fn information_of_a_newer_openclip_is_never_written_over() {
    let (pc, cloud) = with_folder();
    let r = pc.add(NAME, "a");
    pc.back_up(&r);
    let info = stored(cloud.path(), ".json").remove(0);
    let text = fs::read_to_string(&info).unwrap().replace("\"format\": 1", "\"format\": 2");
    fs::write(&info, text).unwrap();
    pc.c.rename(r.id, "renamed").unwrap();
    pc.work();
    assert_eq!(stored(cloud.path(), ".json").len(), 1);
}

// What else can happen

#[test]
fn copies_and_recordings_never_share_a_folder() {
    let pc = Pc::new();
    let videos = pc.dir.path().join("Videos");
    pc.c.change_settings(
        [("recordings_dir".to_owned(), serde_json::to_value(videos.join("openclip")).unwrap())]
            .into_iter()
            .collect(),
    )
    .unwrap();
    for picked in [&videos, &videos.join("openclip"), &videos.join("openclip/inside")] {
        fs::create_dir_all(picked).unwrap();
        let on = pc.c.turn_on_folder(picked);
        assert!(matches!(on, Err(Error::SameFolder)), "{picked:?}: {on:?}");
    }
    assert_eq!(pc.c.extension_status().on, None);
    let cloud = tempfile::tempdir().unwrap();
    pc.c.turn_on_folder(cloud.path()).unwrap();
    let inside = cloud.path().join("openclip/Other");
    let moved = pc.c.move_recordings(&inside, &Cancel::default(), |_| ());
    assert!(matches!(moved, Err(Error::SameFolder)));
    assert!(!pc.c.recordings_dir().starts_with(cloud.path()));
}

#[test]
fn a_copy_laid_into_the_recordings_folder_is_not_a_recording() {
    let (mut pc, cloud) = with_folder();
    let r = pc.add(NAME, "a");
    pc.back_up(&r);
    let copy = stored(cloud.path(), ".mp4").remove(0);
    fs::copy(&copy, pc.videos().join(copy.file_name().unwrap())).unwrap();
    pc.reopen();
    assert_eq!(pc.c.unlisted(), Vec::<PathBuf>::new());
    assert_eq!(pc.c.recordings().len(), 1);
}

#[test]
fn an_unplugged_folder_keeps_clips_waiting() {
    let (pc, cloud) = with_folder();
    let r = pc.add(NAME, "a");
    let (there, gone) = away(&cloud);
    fs::rename(&there, &gone).unwrap();
    pc.c.back_up(&[r.id]).unwrap();
    pc.work();
    assert_eq!(pc.mark(&r), Some(Mark::Waiting));
    assert!(pc.c.extension_status().problem.is_some());
    assert!(pc.c.copies().is_err(), "rather than saying there are none");
    fs::rename(&gone, &there).unwrap();
    pc.work();
    assert_eq!(pc.mark(&r), Some(Mark::Copied));
    assert_eq!(pc.c.extension_status().problem, None);
}

#[test]
fn a_deleted_or_cancelled_clip_is_not_sent() {
    let (pc, cloud) = with_folder();
    let (a, b) = (pc.add(NAME, "a"), pc.add(HIGHLIGHT, "b"));
    pc.c.back_up(&[a.id, b.id]).unwrap();
    assert_eq!(pc.c.extension_status().waiting, 2);
    pc.c.delete(a.id).unwrap();
    pc.c.cancel_back_up(Some(b.id)).unwrap();
    pc.work();
    assert_eq!(pc.c.extension_status().waiting, 0);
    assert_eq!(pc.mark(&b), None);
    assert!(stored(cloud.path(), "").is_empty());
}

#[test]
fn deleting_in_the_middle_of_a_copy_leaves_nothing_half() {
    let (pc, cloud) = with_folder();
    let r = pc.add(NAME, &"a".repeat(3_000_000));
    pc.c.back_up(&[r.id]).unwrap();
    pc.c.retry_copies();
    let deleted = std::cell::Cell::new(false);
    pc.c.work_on_copies(&|| false, &|done| {
        if done > 0.0 && !deleted.replace(true) {
            pc.c.delete(r.id).unwrap();
        }
    });
    assert!(deleted.get());
    pc.work();
    assert!(stored(cloud.path(), "").is_empty(), "{:?}", stored(cloud.path(), ""));
    assert_eq!(pc.c.extension_status().waiting, 0);
}

#[test]
fn sessions_wait_for_a_later_version() {
    let (pc, _cloud) = with_folder();
    let path = pc.videos().join("Session 2027-01-01 18-07-00.mp4");
    fs::create_dir_all(pc.videos()).unwrap();
    fs::write(&path, "long").unwrap();
    let r = lock(&pc.c.library).add(&path, Kind::Session, "s", 1).unwrap();
    assert_eq!(pc.c.back_up(&[r.id]).unwrap(), 0);
}

#[test]
fn a_pause_holds_everything() {
    let (pc, _cloud) = with_folder();
    let r = pc.add(NAME, "a");
    pc.c.pause_copies(true);
    pc.c.back_up(&[r.id]).unwrap();
    pc.work();
    assert_eq!(pc.mark(&r), Some(Mark::Waiting));
    pc.c.pause_copies(false);
    pc.work();
    assert_eq!(pc.mark(&r), Some(Mark::Copied));
}

#[test]
fn another_folder_starts_without_marks() {
    let (pc, _cloud) = with_folder();
    let r = pc.add(NAME, "a");
    pc.back_up(&r);
    let other = tempfile::tempdir().unwrap();
    pc.c.turn_on_folder(other.path()).unwrap();
    assert_eq!(pc.mark(&r), None);
}

#[test]
fn a_clip_that_waits_is_still_copied_after_a_move() {
    let pc = Pc::new();
    let cloud = tempfile::tempdir().unwrap();
    pc.c.turn_on_folder(cloud.path()).unwrap();
    let r = pc.add(NAME, "an ace");
    pc.c.back_up(&[r.id]).unwrap();
    // Something there has the name already, so it gets another one.
    let new = pc.dir.path().join("new");
    fs::create_dir(&new).unwrap();
    fs::write(new.join(NAME), "another video").unwrap();
    pc.c.move_recordings(&new, &Cancel::default(), |_| ()).unwrap();
    let moved = pc.c.recording(r.id).unwrap();
    assert_ne!(moved.path.file_name(), r.path.file_name());
    pc.work();
    assert_eq!(pc.mark(&moved), Some(Mark::Copied));
}
