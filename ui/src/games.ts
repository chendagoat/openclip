import { api, type Snapshot } from "./api";
import { highlightDelay, spoken } from "./effects";

/** A game that openclip makes highlights of, with what its tile and its settings say. */
export interface Game {
  id: string;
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
  /** What is saved, and what openclip does for that. */
  saves: string;
  connection: string;
  next: string;
  turn: (on: boolean) => Promise<unknown>;
}

/** Every game openclip knows, in the order of the tiles. Another game is another entry. */
export const games = (snap: Snapshot): Game[] => (snap.games ? [cs2(snap)] : []);

function cs2({ status, settings: s, cs2: { state, problem }, has_ffmpeg, wayland }: Snapshot): Game {
  const on = s.cs2_highlights === true;
  const unseen = on && state === "connected" && status.condition.misses_game;
  const wrong = !has_ffmpeg
    ? "ffmpeg isn't installed. Highlights can't be cut without it."
    : unseen
      ? "openclip can't see CS2, so highlights would be black. Choose Whole screen in Settings."
    : problem
      ? `${problem[0].toUpperCase()}${problem.slice(1)}`.replace(/\.?$/, ".")
      : on && wayland && !s.wayland_token
        ? "Turn the recorder on once by hand, so your desktop can ask which screen to record. After that it turns on with CS2."
        : undefined;
  const connection = {
    off: "Off",
    waiting: "CS2 hasn't reported yet",
    connected: "CS2 is connected",
    closed: "Ready for the next time",
  }[state];
  const short = { off: "On", waiting: "Waiting for the game", connected: "Connected", closed: "Ready" };
  return {
    id: "cs2",
    name: "Counter-Strike 2",
    short: "CS2",
    on,
    ready: has_ffmpeg,
    live: on && state === "connected",
    status: wrong && (unseen || state !== "connected") ? "Needs a look" : on ? short[state] : "Off",
    problem: wrong,
    saves: `Each kill becomes a short clip, from 5 seconds before it to 4 seconds after. The recorder turns on when CS2 opens and off after it closes. ${on ? "openclip keeps" : "Turning this on puts"} a small file in CS2's folder for this.`,
    connection,
    next:
      state === "waiting"
        ? "If CS2 is open, restart it. It only looks for openclip when it starts."
        : `With your clip length, a highlight appears up to ${spoken(Math.ceil(highlightDelay(s.buffer_seconds)))} after the kill. Deathmatch ones wait until you've closed CS2, and then openclip asks.`,
    turn: api.switchCs2,
  };
}
