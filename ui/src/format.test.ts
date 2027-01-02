import { expect, test } from "vitest";
import { allowed, byDay, clock, displayTitle, duration, hotkey, hotkeyCaps, largestFirst, parseTime, size, timecode } from "./format";

test("the largest first, and the newest of the same size", () => {
  const all = [1, 3, 3, 2].map((size_bytes, id) => ({ id, size_bytes }));
  expect(largestFirst(all).map((r) => r.id)).toEqual([1, 2, 3, 0]);
  expect(all[0].id).toBe(0); // the list itself stays as it is
});

test("durations", () => {
  expect(duration(0)).toBe("0:00");
  expect(duration(65_900)).toBe("1:05");
  expect(duration(3_725_000)).toBe("1:02:05");
});

test("sizes", () => {
  expect(size(0)).toBe("0 KB");
  expect(size(75_400_000)).toBe("75 MB");
  expect(size(1_250_000_000)).toBe("1.3 GB");
});

test("hotkeys wait for a real key and are readable", () => {
  const none = { ctrlKey: false, altKey: false, shiftKey: false, metaKey: false };
  expect(hotkey({ ...none, key: "Shift", code: "ShiftLeft", shiftKey: true })).toBeNull();
  expect(hotkey({ ...none, key: "F8", code: "F8" })).toBe("F8");
  const combo = hotkey({ ...none, key: "S", code: "KeyS", ctrlKey: true, shiftKey: true });
  expect(combo).toBe("Ctrl+Shift+KeyS");
  expect(hotkeyCaps(combo!)).toEqual(["Ctrl", "Shift", "S"]);
});

test("keys for typing don't become a hotkey for the whole computer", () => {
  for (const keys of ["KeyA", "Digit1", "Shift+KeyA", "Space", "Enter", "Tab", "Shift+Tab", "Backspace", "Delete", "ArrowLeft", "Comma"])
    expect(allowed(keys), keys).toBe(false);
  for (const keys of ["F8", "Shift+F8", "Insert", "Pause", "Numpad1", "Ctrl+KeyS", "Alt+Enter", "Super+Digit1", "PageUp"])
    expect(allowed(keys), keys).toBe(true);
});

test("timecodes", () => {
  expect(timecode(0)).toBe("0:00.0");
  expect(timecode(65_980)).toBe("1:05.9");
});


test("typed times", () => {
  expect(parseTime("1:02.5")).toBe(62_500);
  expect(parseTime(" 7,4 ")).toBe(7_400);
  expect(parseTime("1:02:05")).toBe(3_725_000);
  expect(parseTime(".5")).toBe(500);
  for (const bad of ["", "abc", "1:", "-3", "1:2:3:4", "1.5:20"]) expect(parseTime(bad)).toBeNull();
});

test("only untouched titles become a time", () => {
  const made = new Date(2026, 11, 31, 17, 40);
  const time = clock(made);
  expect(displayTitle("Clip 2026-12-31 17-40-49", made)).toBe(`Clip at ${time}`);
  expect(displayTitle("Session 2026-12-31 17-40-49 (trim)", made)).toBe(`Session at ${time} (trim)`);
  expect(displayTitle("Ace on Mirage", made)).toBe("Ace on Mirage");
  expect(displayTitle("My Clip 2026-12-31 17-40-49", made)).toBe("My Clip 2026-12-31 17-40-49");
});

test("days", () => {
  const at = (d: Date) => ({ created_at: d.toISOString() });
  const now = new Date(2027, 0, 1, 0, 30);
  const days = byDay(
    [new Date(2027, 0, 1, 0, 10), new Date(2026, 11, 31, 23), new Date(2026, 11, 31, 9), new Date(2026, 11, 29)].map(at),
    now,
  );
  expect(days.map((d) => d.items.length)).toEqual([1, 2, 1]);
  expect(days.slice(0, 2).map((d) => d.name)).toEqual(["Today", "Yesterday"]);
  expect(days[2].date).toContain("2026");
});
