import { expect, test } from "vitest";
import type { Recording } from "./api";
import { beside, cardKey, readShelf, reloads, spokenCard } from "./library";

const press = (key: string, more = {}) => ({
  key,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  repeat: false,
  ...more,
});

test("the recordings beside one, without those that are gone", () => {
  const all = new Set([1, 2, 4]);
  expect(beside([1, 2, 3, 4], 2, all)).toEqual({ before: 1, after: 4 });
  expect(beside([1, 2, 3, 4], 1, all)).toEqual({ before: undefined, after: 2 });
  expect(beside([1, 2, 3, 4], 4, all)).toEqual({ before: 2, after: undefined });
  expect(beside([1, 2], 9, all)).toEqual({}); // it wasn't opened from this list
});

test("a shelf that was remembered wrongly is the first one", () => {
  const shelves = ["all", "clip"] as const;
  expect(readShelf("clip", shelves)).toBe("clip");
  for (const broken of [null, "", "settings", "{}"]) expect(readShelf(broken, shelves)).toBe("all");
});

test("keys on a card", () => {
  expect(cardKey(press("f"))).toBe("star");
  expect(cardKey(press("F", { shiftKey: true }))).toBe("star"); // caps lock looks like this too
  expect(cardKey(press("F2"))).toBe("rename");
  expect(cardKey(press("c"))).toBe("copy");
  expect(cardKey(press("c", { ctrlKey: true }))).toBe("copy");
  expect(cardKey(press("Delete"))).toBe("delete");
  expect(cardKey(press("f", { ctrlKey: true }))).toBeUndefined(); // that one searches
  expect(cardKey(press("Delete", { repeat: true }))).toBeUndefined();
  expect(cardKey(press("Enter"))).toBeUndefined();
});

test("keys that would load the window again or print it", () => {
  for (const key of ["r", "R", "p"]) expect(reloads(press(key, { ctrlKey: true }))).toBe(true);
  expect(reloads(press("R", { ctrlKey: true, shiftKey: true }))).toBe(true);
  expect(reloads(press("F5"))).toBe(true);
  expect(reloads(press("F5", { ctrlKey: true }))).toBe(true);
  expect(reloads(press("r"))).toBe(false); // undoes the cut
  expect(reloads(press("f", { ctrlKey: true }))).toBe(false);
});

test("a card says what can be seen on it", () => {
  const r: Recording = {
    id: 1,
    title: "3 kills on Mirage",
    kind: "clip",
    created_at: new Date(2026, 11, 30, 20).toISOString(),
    duration_ms: 30_400,
    size_bytes: 75_000_000,
    favorite: false,
    game: "Counter-Strike 2",
    highlight: true,
    copy: { state: "copied", checked_at: null, problem: null },
  };
  const said = spokenCard(r);
  for (const part of ["Watch 3 kills on Mirage", "30 seconds", "Counter-Strike 2", "75 MB", "highlight", "Copied to your folder"])
    expect(said).toContain(part);
  expect(said).toContain("30"); // the day
  const plain = spokenCard({ ...r, kind: "session", highlight: false, game: null, copy: undefined });
  expect(plain).toContain("session");
  expect(plain).not.toContain("highlight");
  expect(plain).not.toMatch(/null|undefined|, ,/);
});
