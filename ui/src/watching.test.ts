import { expect, test } from "vitest";
import { faster, sameEdit } from "./watching";

test("speeds go one step at a time and stop at the ends", () => {
  expect(faster(1, 1)).toBe(2);
  expect(faster(2, 1)).toBe(2);
  expect(faster(1, -1)).toBe(0.5);
  expect(faster(0.25, -1)).toBe(0.25);
});

test("whether a cut is still the one that was saved", () => {
  const cut = { start: 1000, end: 5000, levels: { game: 1, microphone: 0.5 } };
  expect(sameEdit(cut, { ...cut, levels: { ...cut.levels } })).toBe(true);
  expect(sameEdit(cut, { ...cut, start: 1001 })).toBe(false);
  expect(sameEdit(cut, { ...cut, levels: { game: 1, microphone: 0 } })).toBe(false);
  expect(sameEdit(cut, undefined)).toBe(false);
});
