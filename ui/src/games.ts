import { api, type Connection, type Cs2Rules, type GameId, type Settings, type Snapshot } from "./api";
import { around, highlightDelay, spoken } from "./effects";

/** A game that openclip makes highlights of, with what its tile and its settings say. */
export interface Game {
  id: GameId;
  name: string;
  /** Stands large on the tile. */
  short: string;
  on: boolean;
  /** It can't be turned on while something is missing. */
  ready: boolean;
  /** It is open now and openclip hears from it. */
  live: boolean;
  /** How it's going, in a few words. */
  status: string;
  problem?: string;
  /** What is saved, in a few words, and what openclip does for that. */
  moments: string;
  saves: string;
  connection: string;
  next: string;
  /** What has to be there first, and where to get it. */
  needs?: { text: string; button: string; get: () => Promise<unknown> };
  turn: (on: boolean) => Promise<unknown>;
}

/** What is different about each game. */
interface Words {
  name: string;
  short: string;
  /** How it's called in the middle of a sentence. */
  called: string;
  moments: (s: Settings) => string;
  saves: (on: boolean, before: string, after: string) => string;
  /** What else to try if the game isn't heard from. */
  unheard: string;
  /** What a highlight appears after. */
  after: string;
  rest: (s: Settings) => string;
  /** What to keep around a moment, in seconds, if the clip length has room for it. */
  around: (s: Settings) => { before: number; after: number };
  needs?: Game["needs"];
}

const WORDS: Record<GameId, Words> = {
  cs2: {
    name: "Counter-Strike 2",
    short: "CS2",
    called: "CS2",
    moments: ({ cs2 }) =>
      `${cs2.kills === 1 ? "Every kill" : `${cs2.kills} or more kills in a row`}${cs2.ranked_only ? ", in ranked modes" : ""}`,
    saves: (on, before, after) =>
      `Each becomes a short clip, from ${before} before it to ${after} after. The recorder turns on when CS2 opens and off after it closes. ${on ? "openclip keeps" : "Turning this on puts"} a small file in CS2's folder for this.`,
    after: "the kill",
    unheard: "",
    rest: ({ cs2 }) =>
      cs2.deathmatch === "ask" && !cs2.ranked_only
        ? " Deathmatch ones wait until you've closed CS2, and then openclip asks."
        : "",
    around: (s) => s.cs2,
  },
  geometry_dash: {
    name: "Geometry Dash",
    short: "GD",
    called: "Geometry Dash",
    moments: () => "Completed levels, and new bests from 50%",
    saves: (on, before, after) =>
      `Each becomes a short clip, from ${before} before it to ${after} after. Practice runs don't count. The recorder turns on when Geometry Dash opens and off after it closes. ${on ? "openclip keeps" : "Turning this on puts"} a small mod of its own in the game for this.`,
    after: "the moment",
    unheard: " If that changes nothing, update Geode in the game.",
    rest: () => "",
    around: () => ({ before: 15, after: 4 }),
    needs: {
      text: "Geode, the free mod loader that most players use. Install it first, and open the game with it once.",
      button: "Get Geode",
      get: api.openGeode,
    },
  },
};

/** Every game openclip knows that runs here, in the order of the tiles. */
export const games = (snap: Snapshot): Game[] => snap.games.map((g) => describe(snap, g));

function describe(snap: Snapshot, { game: id, state, problem }: Connection): Game {
  const { status, settings: s, has_ffmpeg, wayland } = snap;
  const words = WORDS[id];
  const { called } = words;
  const on = state !== "off";
  const live = state === "connected";
  const wish = words.around(s);
  const { before, after } = around(s.buffer_seconds, wish.before, wish.after);
  const unseen = live && status.condition.misses_game;
  const wrong = !has_ffmpeg
    ? "ffmpeg isn't installed. Highlights can't be cut without it."
    : unseen
      ? `openclip can't see ${called}, so highlights would be black. ${snap.windows && s.capture === "game" ? "Choose Whole screen in Settings." : "Close other recorders, then turn the recorder off and on."}`
      : problem
        ? `${problem[0].toUpperCase()}${problem.slice(1)}`.replace(/\.?$/, ".")
        : on && wayland && !s.wayland_token
          ? `Turn the recorder on once by hand, so your desktop can ask which screen to record. After that it turns on with ${called}.`
          : undefined;
  const connection = {
    off: "Off",
    waiting: `${called} hasn't reported yet`,
    connected: `${called} is connected`,
    closed: "Ready for the next time",
  }[state];
  const short = { off: "Off", waiting: "Waiting for the game", connected: "Connected", closed: "Ready" };
  return {
    id,
    name: words.name,
    short: words.short,
    on,
    ready: has_ffmpeg,
    live,
    status: wrong && (unseen || !live) ? "Needs a look" : short[state],
    problem: wrong,
    moments: words.moments(s),
    saves: words.saves(on, spoken(before), spoken(after)),
    connection,
    next:
      state === "waiting"
        ? `If ${called} is open, restart it. It only looks for openclip when it starts.${words.unheard}`
        : `With your clip length, a highlight appears up to ${spoken(Math.ceil(highlightDelay(s.buffer_seconds, before, after)))} after ${words.after}.${words.rest(s)}`,
    needs: on ? undefined : words.needs,
    turn: (on) => api.switchHighlights(id, on),
  };
}

/** What each of the rules for CS2 does, with this clip length. */
export function cs2Effects(rules: Cs2Rules, buffer: number) {
  const { before, after } = around(buffer, rules.before, rules.after);
  const short = (got: number, wanted: number) =>
    Math.floor(got) < wanted
      ? ` Your clip length has room for ${spoken(got)}. Make it longer in Settings to get all ${wanted}.`
      : "";
  return {
    kills:
      rules.kills === 1
        ? "Kills close together share one highlight."
        : `Saved when ${rules.kills} kills come in a row, each within ${spoken(before + after)} of the last. Fewer aren't saved, which takes less space and less of your PC.${
            rules.kills * (before + after) > buffer
              ? " If they're far apart, the first ones can be missing from it. A longer clip length in Settings prevents that."
              : ""
          }`,
    before: `How much you see before the first kill.${short(before, rules.before)}`,
    after: `How much you see after the last one.${short(after, rules.after)}`,
    modes: rules.ranked_only
      ? "Only Competitive, Premier and Wingman."
      : "Casual, Arms Race and every other mode count too.",
    deathmatch: {
      ask: "They wait until you've closed CS2, and then openclip asks whether to keep them.",
      keep: "They're kept like all others, and there can be a lot of them.",
      skip: "Nothing from Deathmatch is saved.",
    }[rules.deathmatch],
  };
}

/** The games in the middle of a sentence: "CS2 or Geometry Dash". Only those with highlights on. */
export const highlighted = (snap: Snapshot): string =>
  snap.games
    .filter((g) => g.state !== "off")
    .map((g) => WORDS[g.game].called)
    .join(" or ");

/** The game to ask about, if there is one. */
export const offered = (snap: Snapshot): Game | undefined =>
  games(snap).find((_, i) => snap.games[i].offer);
