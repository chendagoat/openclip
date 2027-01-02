import type { Levels } from "./api";

/** How fast a recording can be watched. What is saved always plays at its own speed. */
const SPEEDS = [0.25, 0.5, 1, 2];

/** The next speed up, or down if `by` is -1. */
export const faster = (speed: number, by: 1 | -1) => SPEEDS[SPEEDS.indexOf(speed) + by] ?? speed;

/** The one after this, and the slowest after the fastest. */
export const nextSpeed = (speed: number) => SPEEDS[(SPEEDS.indexOf(speed) + 1) % SPEEDS.length];

/** What was done to a recording in the player and isn't saved yet. */
export interface Edit {
  start: number;
  end: number;
  levels: Levels;
}

export const sameEdit = (a: Edit, b: Edit | undefined) =>
  a.start === b?.start &&
  a.end === b.end &&
  a.levels.game === b.levels.game &&
  a.levels.microphone === b.levels.microphone;
