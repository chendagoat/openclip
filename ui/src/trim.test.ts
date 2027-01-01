import { expect, test } from "vitest";
import { clampEnd, clampStart, inside, snap, soundNote, typed } from "./trim";

test("handles are pulled onto what is near", () => {
  expect(snap(1040, [0, 1000, 1100], 50)).toBe(1000);
  expect(snap(1060, [0, 1000, 1100], 50)).toBe(1100);
  expect(snap(1040, [0, 1000], 20)).toBe(1040);
  expect(snap(1040, [], 20)).toBe(1040);
});

test("handles keep their distance", () => {
  expect(clampStart(9_900, 10_000)).toBe(9_500);
  expect(clampStart(-5, 10_000)).toBe(0);
  expect(clampEnd(100, 2_000, 10_000)).toBe(2_500);
  expect(clampEnd(99_000, 2_000, 10_000)).toBe(10_000);
});

test("a cut never takes in the pictures beside it", () => {
  const picture = 1000 / 60;
  expect(inside(3 * picture, 62 * picture)).toEqual([50, 1033]);
  expect(inside(picture, 2 * picture + 1000)).toEqual([17, 1033]);
  expect(inside(50.0000001, 1000)).toEqual([50, 1000]);
  expect(inside(0, 999.9999999)).toEqual([0, 1000]);
});

test("says what becomes of the sound", () => {
  const note = (game: number, microphone: number, split = true) =>
    soundNote({ game, microphone }, split);
  expect(note(1, 1)).toBe("");
  expect(note(1, 0)).toBe("no microphone");
  expect(note(0, 0.5)).toBe("no game sound");
  expect(note(0, 1, false)).toBe("no sound");
  expect(note(0.5, 1, false)).toBe("quieter");
});

test("typing a time past the other end moves the whole cut", () => {
  const total = 60_000;
  expect(typed("start", 5_000, 0, 10_000, total)).toEqual([5_000, 10_000]);
  expect(typed("start", 40_000, 0, 10_000, total)).toEqual([40_000, 50_000]);
  expect(typed("start", 55_000, 0, 10_000, total)).toEqual([55_000, 60_000]);
  expect(typed("start", 99_000, 0, 10_000, total)).toEqual([59_500, 60_000]);
  expect(typed("end", 20_000, 0, 10_000, total)).toEqual([0, 20_000]);
  expect(typed("end", 20_000, 40_000, 50_000, total)).toEqual([10_000, 20_000]);
  expect(typed("end", 0, 40_000, 50_000, total)).toEqual([0, 500]);
});
