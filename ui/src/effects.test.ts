import { expect, test } from "vitest";
import type { Settings, Snapshot } from "./api";
import { around, discord, driveWarning, effects, folderEffect, forProcessor, highlightDelay, highlightLimit, lighter, lost, movedMessage, recorderLine, roomAsksItself, roomQuestion, spoken, warnings } from "./effects";

const settings = {
  buffer_seconds: 30,
  bitrate_kbps: 20_000,
  storage_limit_gb: 50,
  game_audio: true,
  microphone: false,
} as Settings;

test("says when the processor records, and mentions drivers only where they can help", () => {
  expect(forProcessor("h264_texture_amf")).toBeUndefined();
  expect(forProcessor(null)).toBeUndefined();
  expect(forProcessor("com.apple.videotoolbox.videoencoder.ave.avc")).toBeUndefined();
  expect(forProcessor("obs_x264")).toContain("driver");
  const mac = forProcessor("com.apple.videotoolbox.videoencoder.h264");
  expect(mac).toContain("Record lighter");
  expect(mac).not.toContain("driver");
});

test("what the recorder is doing", () => {
  const status = { ready: true, buffering: true, waiting: false, condition: { blind: false } };
  const line = (more: object, held = 30_000, capture = "game") =>
    recorderLine(
      { problems: { engine: null }, settings: { ...settings, capture }, status: { ...status, ...more } } as Snapshot,
      held,
    );
  expect(line({ buffering: false })).toBe("Off. Nothing is being held.");
  expect(line({ waiting: true })).toBe("Ready. It starts with your next fullscreen game.");
  expect(line({ condition: { blind: true } })).toBe("Waiting for a fullscreen game");
  expect(line({}, 5_000)).toBe("Holding 0:05 so far");
  expect(line({})).toBe("Holding the last 30 seconds");
});

test("lengths in words", () => {
  expect(spoken(30)).toBe("30 seconds");
  expect(spoken(60)).toBe("1 minute");
  expect(spoken(90)).toBe("1 minute 30 seconds");
  expect(spoken(3_600)).toBe("1 hour");
  expect(spoken(19_980)).toBe("5 hours 33 minutes");
});

test("the numbers follow the settings", () => {
  const now = effects(settings, 0);
  expect(now.length).toContain("about 75 MB");
  expect(now.quality).toContain("An hour takes about 9.0 GB");
  expect(now.limit).toContain("5 hours 33 minutes");
  expect(effects({ ...settings, bitrate_kbps: 40_000 }, 0).quality).toContain("18.0 GB");
  expect(effects({ ...settings, game_audio: false }, 0).game).toBe("Clips are silent.");
});

test("says which games turn the recorder on too", () => {
  expect(effects(settings, 0).launch).not.toContain("CS2");
  const on = effects(settings, 0, "CS2 or Geometry Dash");
  expect(on.launch).toContain("or open CS2 or Geometry Dash");
  expect(on.limit).toContain("under Games");
});

test("Discord hears nothing until it may", () => {
  expect(effects(settings, 0).discord).toContain("hears nothing");
  expect(effects({ ...settings, saved_popup: true }, 0).popup).toContain("no sound");
  expect(effects({ ...settings, saved_popup: false }, 0).popup).not.toContain("no sound");
  expect(effects({ ...settings, discord_presence: true }, 0).discord).toContain("for which game");
});

test("warns about what would spoil the next clip", () => {
  const fine = { blind: false, misses_game: false, slow: false, no_microphone: false, little_space: null };
  const said = (condition: object, set: object = {}) =>
    warnings({
      status: { condition: { ...fine, ...condition } },
      settings: { ...settings, capture: "game", microphone_device: { id: "1", name: "Yeti" }, ...set },
    } as Snapshot);
  expect(said({})).toEqual([]);
  expect(said({ blind: true })).toEqual([]);
  expect(said({ misses_game: true })[0].screen).toBe(true);
  expect(said({ misses_game: true }, { capture: "screen" })[0].screen).toBeUndefined();
  expect(said({ no_microphone: true })[0].strong).toBe("Yeti isn't plugged in.");
  expect(said({ little_space: 5e8 })[0].text).toContain("500 MB is left");
  expect(said({ little_space: 0 })[0].text).toContain("Nothing is left");
  expect(said({ slow: true, little_space: 0 })).toHaveLength(2);
});

test("a slower PC gets a lighter picture, and never a heavier one", () => {
  const usual = { output_height: null, fps: 60, bitrate_kbps: 20_000 };
  const light = { output_height: 720, fps: 30, bitrate_kbps: 10_000 };
  expect(lighter(usual)).toEqual(light);
  expect(lighter(light)).toBeUndefined();
  expect(lighter({ output_height: 480, fps: 60, bitrate_kbps: 4_000 })).toEqual({ output_height: 480, fps: 30, bitrate_kbps: 4_000 });
});

test("the game alone", () => {
  const s = { ...settings, only_game_audio: true, capture: "game" } as Settings;
  expect(effects(s, 0).game).toContain("only the game");
  expect(effects({ ...s, capture: "screen" }, 0).game).toContain("everything");
});

test("keeps as much around a moment as there is room for", () => {
  expect(around(30, 15, 10)).toEqual({ before: 15, after: 10 });
  expect(around(15, 15, 10)).toEqual({ before: 5, after: 6.75 });
  expect(around(15, 15, 4)).toEqual({ before: 7.75, after: 4 });
  expect(around(5, 15, 10)).toEqual({ before: 5, after: 4 });
});

test("how late highlights are saved", () => {
  expect([15, 30, 300].map((b) => highlightDelay(b, 5))).toEqual([6.75, 21.5, 290]);
  expect([highlightDelay(30, 15), highlightDelay(5, 5)]).toEqual([11.5, 4]);
});

test("says what the highlights' limit does", () => {
  expect(highlightLimit(10, 2e9, true)).toContain("2.0 GB");
  expect(highlightLimit(0, 2e9, true)).toContain("No highlight is ever deleted");
});

test("a limit promises nothing that the player hasn't allowed", () => {
  expect(effects(settings, 0).limit).toContain("openclip asks before it deletes the oldest");
  expect(effects({ ...settings, storage_limit_deletes: true }, 0).limit).toContain("the oldest recordings go first");
  expect(highlightLimit(10, 0, false)).toContain("openclip asks before it deletes the oldest");
  expect(highlightLimit(10, 0, true)).toContain("the oldest highlights go first");
});

test("asks about exactly what would go", () => {
  const none = { count: 0, bytes: 0 };
  const ask = (storage: object, highlights: object) =>
    roomQuestion({
      room: { storage: { ...none, ...storage }, highlights: { ...none, ...highlights } },
      settings: { ...settings, highlight_limit_gb: 10 },
    } as Snapshot);
  expect(ask({}, {})).toBeUndefined();
  const one = ask({ count: 1, bytes: 5e8 }, {})!;
  expect(one.over).toBe("Your clips and sessions take more than 50 GB.");
  expect(one.effect).toContain("The oldest recording, 500 MB, would go now and can't be brought back.");
  expect(one.effect).toContain("Favorites stay");
  expect(ask({}, { count: 2, bytes: 1e9 })!.over).toBe("Your highlights take more than 10 GB.");
  const both = ask({ count: 4, bytes: 2e9 }, { count: 2, bytes: 1e9 })!;
  expect(both.over).toBe("Your clips and sessions take more than 50 GB, and your highlights more than 10 GB.");
  expect(both.effect).toContain("The 6 oldest recordings, 3.0 GB in all, would go now");
});

test("says so once about a drive that is almost full", () => {
  const say = (drive_low: number | null, buffer_seconds = 30) =>
    driveWarning({ drive_low, settings: { ...settings, buffer_seconds } } as Snapshot);
  expect(say(null)).toBeUndefined();
  expect(say(7.5e9)!.text).toContain("7.5 GB is left, enough for about 100 clips");
  expect(say(8e7)!.text).toContain("enough for about 1 clip.");
  expect(say(0)!.text).toContain("Less than 100 MB is left");
  expect(say(5e8, 600)!.text).toContain("too little for a clip.");
});

test("asks about room once for each limit", () => {
  const over = { count: 2, bytes: 1e9 };
  const asks = (storage_room_asked: boolean, highlight_room_asked: boolean, put = {}, highlights = over) =>
    roomAsksItself(
      {
        room: { storage: over, highlights },
        settings: { ...settings, highlight_limit_gb: 10, storage_room_asked, highlight_room_asked },
      } as Snapshot,
      put,
    );
  expect(asks(false, false)).toBe(true);
  expect(asks(true, false)).toBe(true); // "Not now" was about the clips
  expect(asks(true, false, {}, { count: 0, bytes: 0 })).toBe(false);
  expect(asks(true, true)).toBe(false);
  // It couldn't be noted down, as on a full drive.
  expect(asks(false, false, { storage: 50, highlights: 10 })).toBe(false);
  expect(asks(false, false, { storage: 100, highlights: 10 })).toBe(true); // another limit since
});

test("says what a Discord copy will look like", () => {
  expect(discord(15_000, 40e6, false, 10).effect).toContain("sharp");
  expect(discord(30_000, 75e6, false, 10).effect).toContain("softer");
  expect(discord(30_000, 75e6, false, 20).effect).toContain("sharp");
  expect(discord(4_000, 9e6, false, 10).effect).toContain("as it is");
  expect(discord(4_000, 9e6, true, 10).effect).toContain("sharp");
  expect(discord(250_000, 1e9, false, 10).fits).toBe(true);
  expect(discord(252_000, 1e9, false, 10)).toEqual({
    fits: false,
    effect: "Cut it to 4 minutes.",
  });
  expect(discord(480_000, 1e9, false, 20).fits).toBe(true);
});

test("says how moving recordings went", () => {
  const all = { moved: 12, stayed: 0, problem: null, cancelled: false };
  expect(movedMessage(all)).toEqual({ text: "Moved", note: "12 recordings" });
  expect(movedMessage({ ...all, moved: 1 }).note).toBe("1 recording");
  expect(movedMessage({ ...all, moved: 0 }).text).toBe("Nothing had to move");
  expect(movedMessage({ ...all, stayed: 1, cancelled: true }).note).toBe("12 moved, 1 still where it was");
  const full = movedMessage({ ...all, stayed: 2, problem: "The disk is full" });
  expect(full).toEqual({
    text: "2 recordings couldn't be moved",
    note: "They're safe where they were. The disk is full",
    bad: true,
  });
  expect(folderEffect(3)).toContain("3 recordings are still in another folder");
});

test("says what was lost, and which limits wait", () => {
  const snap = (library_damaged: boolean, limits_lost: boolean, limits = [50, 10]) =>
    lost({
      library_damaged,
      settings: { ...settings, limits_lost, storage_limit_gb: limits[0], highlight_limit_gb: limits[1] },
    } as Snapshot);
  expect(snap(false, false)).toBeUndefined();
  const list = snap(true, false)!;
  expect(list.strong).toBe("The list of your recordings was damaged or incomplete.");
  expect(list.text).toContain("Star your favorites again");
  expect(list.text).not.toContain("50 GB");
  const limits = snap(false, true)!;
  expect(limits.strong).toBe("Your settings were damaged or missing.");
  expect(limits.text).toContain("50 GB for clips and sessions, and 10 GB for highlights");
  expect(limits.text).not.toContain("Star your favorites");
  expect(snap(false, true, [0, 10])!.text).toContain("none for clips and sessions, and 10 GB");
  const both = snap(true, true)!;
  expect(both.text).toContain("Star your favorites again");
  expect(both.text).toContain("50 GB for clips");
});
