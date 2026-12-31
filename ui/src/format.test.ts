import { expect, test } from "vitest";
import { duration, hotkey, hotkeyLabel, size } from "./format";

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
  expect(hotkeyLabel(combo!)).toBe("Ctrl + Shift + S");
});
