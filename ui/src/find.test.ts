import { expect, test } from "vitest";
import type { Recording } from "./api";
import { find, gamesIn } from "./find";

const made = (id: number, more: Partial<Recording>): Recording => ({
  id,
  title: "Clip 2026-12-30 20-00-00",
  kind: "clip",
  created_at: new Date(2026, 11, 30, 20).toISOString(),
  duration_ms: 1000,
  size_bytes: 1,
  favorite: false,
  game: null,
  ...more,
});
const all = [
  made(1, { title: "3 kills on Mirage", game: "Counter-Strike 2", highlight: true }),
  made(2, { title: "Overtime winner", game: "Rocket League", favorite: true }),
  made(3, { kind: "session", game: "Counter-Strike 2" }),
  made(4, {}),
];
const ids = (text: string) => find(all, text).map((r) => r.id);

test("finds recordings by anything about them", () => {
  expect(ids("")).toEqual([1, 2, 3, 4]);
  expect(ids("mirage")).toEqual([1]);
  expect(ids("  STRIKE highlight ")).toEqual([1]);
  expect(ids("3 kills")).toEqual([1]);
  expect(ids("3")).toEqual([1]); // not the 30th
  expect(ids("session")).toEqual([3]);
  expect(ids("favorite rocket")).toEqual([2]);
  const day = new Date(2026, 11, 30).toLocaleDateString([], { weekday: "long" });
  expect(ids(day)).toHaveLength(4);
  expect(ids("dust")).toEqual([]);
});

test("lists the games, and none for recordings without one", () => {
  expect(gamesIn(all)).toEqual([
    { name: "Counter-Strike 2", count: 2 },
    { name: "Rocket League", count: 1 },
  ]);
  expect(gamesIn([all[3]])).toEqual([]);
});
