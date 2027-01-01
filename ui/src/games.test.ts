import { expect, test } from "vitest";
import type { Snapshot } from "./api";
import { games } from "./games";

const snap = (over: object = {}, set: object = {}) =>
  ({
    games: true,
    status: { condition: { misses_game: false } },
    settings: { buffer_seconds: 30, cs2_highlights: true, wayland_token: null, ...set },
    cs2: { state: "waiting", problem: null },
    has_ffmpeg: true,
    wayland: false,
    ...over,
  }) as Snapshot;
const cs2 = (...of: Parameters<typeof snap>) => games(snap(...of))[0];

test("there are only games where they run", () => {
  expect(games(snap()).map((g) => g.name)).toEqual(["Counter-Strike 2"]);
  expect(games(snap({ games: false }))).toEqual([]);
});

test("a tile says how it's going", () => {
  const off = { cs2_highlights: false };
  expect(cs2({ cs2: { state: "off", problem: null } }, off).status).toBe("Off");
  expect(cs2().status).toBe("Waiting for the game");
  expect(cs2().next).toContain("restart it");
  const connected = cs2({ cs2: { state: "connected", problem: null } });
  expect([connected.status, connected.live]).toEqual(["Connected", true]);
  expect(connected.next).toContain("22 seconds after the kill");
  expect(cs2({ cs2: { state: "closed", problem: null } }).status).toBe("Ready");
});

test("says what is wrong", () => {
  expect(cs2().problem).toBeUndefined();
  const missing = cs2({ has_ffmpeg: false });
  expect([missing.ready, missing.status]).toEqual([false, "Needs a look"]);
  expect(missing.problem).toContain("ffmpeg isn't installed");
  for (const [problem, shown] of [
    ["Counter-Strike 2 wasn't found in your Steam libraries", "Counter-Strike 2 wasn't found in your Steam libraries."],
    ["another program may be using 127.0.0.1:31730", "Another program may be using 127.0.0.1:31730."],
    ["C:\\cfg\\a.cfg couldn't be written: denied.", "C:\\cfg\\a.cfg couldn't be written: denied."],
  ])
    expect(cs2({ cs2: { state: "off", problem } }).problem).toBe(shown);
  const unseen = cs2({
    status: { condition: { misses_game: true } },
    cs2: { state: "connected", problem: null },
  });
  expect([unseen.status, unseen.problem?.includes("Whole screen")]).toEqual(["Needs a look", true]);
  expect(cs2({ wayland: true }).problem).toContain("once by hand");
  expect(cs2({ wayland: true }, { wayland_token: "x" }).problem).toBeUndefined();
  expect(cs2({ wayland: true }, { cs2_highlights: false }).problem).toBeUndefined();
});
