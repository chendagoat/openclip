import type { Recording } from "./api";
import { displayTitle } from "./format";

// Making one takes long, and every letter typed looks through all recordings.
const day = new Intl.DateTimeFormat([], {
  weekday: "long",
  day: "numeric",
  month: "long",
  year: "numeric",
});

/** Everything that someone may remember about a recording. */
function about(r: Recording): string[] {
  const made = new Date(r.created_at);
  const all = [
    displayTitle(r.title, made),
    r.game,
    r.kind,
    r.highlight && "highlight",
    r.favorite && "favorite",
    day.format(made),
  ];
  return words(all.filter(Boolean).join(" "));
}

const words = (text: string) => text.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);

/** The recordings that have every word of `text` in them, whatever the order. The start of a word
 * is enough, but a number has to be whole, or "3 kills" would also find the 30th. */
export function find(recordings: Recording[], text: string): Recording[] {
  const asked = words(text);
  if (!asked.length) return recordings;
  return recordings.filter((r) => {
    const all = about(r);
    return asked.every((w) => all.some((a) => (/^\d+$/.test(w) ? a === w : a.startsWith(w))));
  });
}

/** Whether a text has every word of `sought` in it. The start of a word is enough. */
export function fits(text: string, sought: string): boolean {
  const all = words(text);
  return words(sought).every((w) => all.some((a) => a.startsWith(w)));
}

/** The games in these recordings, the ones with the most first. */
export function gamesIn(recordings: Recording[]): { name: string; count: number }[] {
  const counts = new Map<string, number>();
  for (const { game } of recordings) if (game) counts.set(game, (counts.get(game) ?? 0) + 1);
  return [...counts]
    .map(([name, count]) => ({ name, count }))
    .sort((a, b) => b.count - a.count || a.name.localeCompare(b.name));
}
