import { api, type Connection, type GameId, type Snapshot } from "./api";
import { highlightDelay, spoken } from "./effects";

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
  moments: string;
  saves: (on: boolean, before: number) => string;
  /** What else to try if the game isn't heard from. */
  unheard: string;
  /** What a highlight appears after. */
  after: string;
  rest: string;
  /** Kept before a moment, in seconds. Same rule as `games.rs`. */
  before: (buffer: number) => number;
  needs?: Game["needs"];
}

const WORDS: Record<GameId, Words> = {
  cs2: {
    name: "Counter-Strike 2",
    short: "CS2",
    called: "CS2",
    moments: "Every kill",
    saves: (on, before) =>
      `Each kill becomes a short clip, from ${before} seconds before it to 4 seconds after. The recorder turns on when CS2 opens and off after it closes. ${on ? "openclip keeps" : "Turning this on puts"} a small file in CS2's folder for this.`,
    after: "the kill",
    unheard: "",
    rest: " Deathmatch ones wait until you've closed CS2, and then openclip asks.",
    before: () => 5,
  },
  geometry_dash: {
    name: "Geometry Dash",
    short: "GD",
    called: "Geometry Dash",
    moments: "Completed levels, and new bests from 50%",
    saves: (on, before) =>
      `Each becomes a short clip, from ${before} seconds before it to 4 seconds after. Practice runs don't count. The recorder turns on when Geometry Dash opens and off after it closes. ${on ? "openclip keeps" : "Turning this on puts"} a small mod of its own in the game for this.`,
    after: "the moment",
    unheard: " If that changes nothing, update Geode in the game.",
    rest: "",
    before: (buffer) => Math.floor(Math.min(15, Math.max(5, buffer / 2))),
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
  const before = words.before(s.buffer_seconds);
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
    moments: words.moments,
    saves: words.saves(on, before),
    connection,
    next:
      state === "waiting"
        ? `If ${called} is open, restart it. It only looks for openclip when it starts.${words.unheard}`
        : `With your clip length, a highlight appears up to ${spoken(Math.ceil(highlightDelay(s.buffer_seconds, before)))} after ${words.after}.${words.rest}`,
    needs: on ? undefined : words.needs,
    turn: (on) => api.switchHighlights(id, on),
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
