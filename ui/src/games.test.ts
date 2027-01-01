import { expect, test } from "vitest";
import type { Connection, Cs2Rules, Snapshot } from "./api";
import { cs2Effects, games, highlighted, offered } from "./games";

const connection = (over: Partial<Connection> = {}): Connection => ({
  game: "cs2",
  state: "waiting",
  problem: null,
  offer: false,
  ...over,
});
const rules: Cs2Rules = { kills: 1, before: 5, after: 4, ranked_only: false, deathmatch: "ask" };
const snap = (of: Partial<Connection>[] = [{}], over: object = {}, set: object = {}) =>
  ({
    games: of.map(connection),
    status: { condition: { misses_game: false } },
    settings: { buffer_seconds: 30, capture: "game", wayland_token: null, cs2: rules, ...set },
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

test("CS2's tile and texts follow its rules", () => {
  const set = (change: Partial<Cs2Rules>, buffer_seconds = 30) =>
    cs2({ state: "connected" }, {}, { cs2: { ...rules, ...change }, buffer_seconds });
  expect(set({}).moments).toBe("Every kill");
  expect(set({}).saves).toContain("from 5 seconds before it to 4 seconds after");
  expect(set({ kills: 3, ranked_only: true }).moments).toBe("3 or more kills in a row, in ranked modes");
  expect(set({ kills: 5 }).moments).toBe("5 or more kills in a row");
  expect(set({ before: 15, after: 10 }).saves).toContain("from 15 seconds before it to 10 seconds after");
  expect(set({ before: 15, after: 10 }, 15).saves).toContain("from 5 seconds before it to 6 seconds after");
  expect(set({}).next).toContain("openclip asks");
  expect(set({ deathmatch: "keep" }).next).not.toContain("openclip asks");
  expect(set({ ranked_only: true }).next).not.toContain("openclip asks");
});

test("says what each rule for CS2 does", () => {
  const does = (change: Partial<Cs2Rules>, buffer = 30) => cs2Effects({ ...rules, ...change }, buffer);
  expect(does({ kills: 3 }).kills).toContain("3 kills come in a row, each within 9 seconds");
  expect([does({ kills: 3 }, 30), does({ kills: 4 }, 30), does({ kills: 4 }, 60)].map((d) => d.kills.includes("missing"))).toEqual([false, true, false]);
  expect(does({ before: 15 }).before).not.toContain("room");
  expect(does({ before: 15 }, 15).before).toContain("room for 7 seconds");
  expect(does({ ranked_only: true }).modes).toContain("Premier");
  expect(new Set((["ask", "keep", "skip"] as const).map((deathmatch) => does({ deathmatch }).deathmatch)).size).toBe(3);
});

test("names the games that turn the recorder on, and the one to ask about", () => {
  const both = snap([{}, { game: "geometry_dash", state: "off", offer: true }]);
  expect(highlighted(both)).toBe("CS2");
  expect(offered(both)?.name).toBe("Geometry Dash");
  const on = snap([{}, { game: "geometry_dash" }]);
  expect([highlighted(on), offered(on)]).toEqual(["CS2 or Geometry Dash", undefined]);
});
