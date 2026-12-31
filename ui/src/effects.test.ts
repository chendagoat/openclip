import { expect, test } from "vitest";
import type { Recording, Settings } from "./api";
import { discord, effects, folderEffect, movedMessage, spoken, wouldDelete } from "./effects";

const settings = {
  buffer_seconds: 30,
  bitrate_kbps: 20_000,
  storage_limit_gb: 50,
  game_audio: true,
  microphone: false,
} as Settings;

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

test("a smaller limit takes the oldest, but not favorites or the newest", () => {
  const list = [40, 30, 20, 10].map(
    (gb, i) => ({ id: i, size_bytes: gb * 1e9, favorite: i === 2 }) as Recording,
  );
  const ids = (limit: number) => wouldDelete(list, limit).map((r) => r.id);
  expect(ids(0)).toEqual([]);
  expect(ids(100)).toEqual([]);
  expect(ids(90)).toEqual([3]);
  expect(ids(10)).toEqual([3, 1]);
});

test("says what a Discord copy will look like", () => {
  expect(discord(30_000, 75e6, false).effect).toContain("sharp");
  expect(discord(6_000, 15e6, false).effect).toContain("as it is");
  expect(discord(6_000, 15e6, true).effect).toContain("19 MB");
  expect(discord(480_000, 1e9, false).fits).toBe(true);
  expect(discord(480_001, 1e9, false).fits).toBe(false);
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
