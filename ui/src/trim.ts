import type { Levels } from "./api";

/** The handles stop this far apart, so there is always something left to save. */
const SHORTEST = 500;

/** Pulls a position onto the nearest of `places`, if one is within `reach`. */
export function snap(at: number, places: number[], reach: number): number {
  const near = places.filter((p) => Math.abs(p - at) <= reach);
  return near.reduce((best, p) => (Math.abs(p - at) < Math.abs(best - at) ? p : best), near[0] ?? at);
}

export const clampStart = (at: number, end: number) => Math.max(0, Math.min(at, end - SHORTEST));
export const clampEnd = (at: number, start: number, total: number) =>
  Math.min(total, Math.max(at, start + SHORTEST));

/** Whole milliseconds inside the cut, so rounding can't let in a picture from beside it. */
export function inside(start: number, end: number): [number, number] {
  const fine = 0.01; // positions that were added up are a hair off
  return [Math.max(0, Math.ceil(start - fine)), Math.floor(end + fine)];
}

/** What changing the sounds does to what is saved, in a word or two. */
export function soundNote({ game, microphone }: Levels, split: boolean): string {
  if (!split) return game === 0 ? "no sound" : game < 1 ? "quieter" : "";
  if (!game && !microphone) return "no sound";
  if (!game) return "no game sound";
  if (!microphone) return "no microphone";
  return game < 1 || microphone < 1 ? "sound changed" : "";
}
