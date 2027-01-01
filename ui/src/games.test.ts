import { expect, test } from "vitest";
import type { Connection, Snapshot } from "./api";
import { games, highlighted, offered } from "./games";

const connection = (over: Partial<Connection> = {}): Connection => ({
  game: "cs2",
  state: "waiting",
  problem: null,
  offer: false,
  ...over,
});
const snap = (of: Partial<Connection>[] = [{}], over: object = {}, set: object = {}) =>
  ({
    games: of.map(connection),
    status: { condition: { misses_game: false } },
    settings: { buffer_seconds: 30, capture: "game", wayland_token: null, ...set },
    has_ffmpeg: true,
    wayland: false,
    windows: true,
    ...over,
  }) as Snapshot;
const cs2 = (of: Partial<Connection> = {}, over: object = {}, set: object = {}) =>
  games(snap([of], over, set))[0];
const dash = (of: Partial<Connection> = {}, buffer_seconds = 30) =>
  games(snap([{ game: "geometry_dash", ...of }], {}, { buffer_seconds }))[0];

test("there are only games where they run", () => {
  const both = snap([{}, { game: "geometry_dash" }]);
  expect(games(both).map((g) => g.name)).toEqual(["Counter-Strike 2", "Geometry Dash"]);
  expect(games(snap([{ game: "geometry_dash" }])).map((g) => g.short)).toEqual(["GD"]);
});

test("a tile says how it's going", () => {
  expect(cs2({ state: "off" }).status).toBe("Off");
  expect(cs2().status).toBe("Waiting for the game");
  expect(cs2().next).toContain("restart it");
  const connected = cs2({ state: "connected" });
  expect([connected.status, connected.live]).toEqual(["Connected", true]);
  expect(connected.next).toContain("22 seconds after the kill");
  expect(cs2({ state: "closed" }).status).toBe("Ready");
});

test("says what is wrong", () => {
  expect(cs2().problem).toBeUndefined();
  const missing = cs2({}, { has_ffmpeg: false });
  expect([missing.ready, missing.status]).toEqual([false, "Needs a look"]);
  expect(missing.problem).toContain("ffmpeg isn't installed");
  for (const [problem, shown] of [
    ["Counter-Strike 2 wasn't found in your Steam libraries", "Counter-Strike 2 wasn't found in your Steam libraries."],
    ["another program may be using 127.0.0.1:31730", "Another program may be using 127.0.0.1:31730."],
    ["C:\\cfg\\a.cfg couldn't be written: denied.", "C:\\cfg\\a.cfg couldn't be written: denied."],
  ])
    expect(cs2({ state: "off", problem }).problem).toBe(shown);
  expect(cs2({}, { wayland: true }).problem).toContain("once by hand");
  expect(cs2({}, { wayland: true }, { wayland_token: "x" }).problem).toBeUndefined();
  expect(cs2({ state: "off" }, { wayland: true }).problem).toBeUndefined();
});

test("a game that can't be seen gets advice that fits the system", () => {
  const status = { condition: { misses_game: true } };
  const unseen = cs2({ state: "connected" }, { status });
  expect([unseen.status, unseen.problem?.includes("Whole screen")]).toEqual(["Needs a look", true]);
  // Only Windows has that choice.
  const linux = cs2({ state: "connected" }, { status, windows: false });
  expect(linux.problem).not.toContain("Whole screen");
  expect(linux.problem).toContain("other recorders");
});

test("Geometry Dash keeps more of the way there", () => {
  expect(dash().saves).toContain("from 15 seconds before");
  expect(dash({}, 15).saves).toContain("from 7 seconds before");
  expect(dash({}, 300).saves).toContain("from 15 seconds before");
  expect(dash({ state: "connected" }).next).toContain("12 seconds after the moment");
  expect([!!dash({ state: "off" }).needs, !!dash().needs]).toEqual([true, false]);
});

test("names the games that turn the recorder on, and the one to ask about", () => {
  const both = snap([{}, { game: "geometry_dash", state: "off", offer: true }]);
  expect(highlighted(both)).toBe("CS2");
  expect(offered(both)?.name).toBe("Geometry Dash");
  const on = snap([{}, { game: "geometry_dash" }]);
  expect([highlighted(on), offered(on)]).toEqual(["CS2 or Geometry Dash", undefined]);
});
