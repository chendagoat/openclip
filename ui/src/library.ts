import type { Recording } from "./api";
import { markOf } from "./copies";
import { spoken } from "./effects";
import { clock, displayTitle, size } from "./format";

/** The recordings before and after one in a list, without those that are gone by now. */
export function beside(
  ids: number[],
  id: number,
  there: { has: (id: number) => boolean },
): { before?: number; after?: number } {
  const at = ids.indexOf(id);
  if (at < 0) return {};
  return {
    before: ids.slice(0, at).reverse().find((i) => there.has(i)),
    after: ids.slice(at + 1).find((i) => there.has(i)),
  };
}

/** The shelf that was open last, or the first one if that makes no sense. */
export const readShelf = <T extends string>(kept: string | null, shelves: readonly T[]): T =>
  shelves.find((s) => s === kept) ?? shelves[0];

type Press = Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey" | "repeat">;

/** What a key does to the recording whose card has the focus. */
export function cardKey(e: Press): "star" | "rename" | "copy" | "delete" | undefined {
  const key = e.key.toLowerCase();
  if (e.repeat || e.altKey || ((e.ctrlKey || e.metaKey) && key !== "c")) return;
  return ({ f: "star", f2: "rename", c: "copy", delete: "delete" } as const)[key];
}

/** Keys with which the browser underneath would load the window again, and lose a cut, or print it. */
export function reloads(e: Press): boolean {
  return e.key === "F5" || ((e.ctrlKey || e.metaKey) && /^[rp]$/i.test(e.key));
}

const day = new Intl.DateTimeFormat([], { weekday: "long", day: "numeric", month: "long" });

/** Everything that a card shows, for those who can't see it. */
export function spokenCard(r: Recording): string {
  const made = new Date(r.created_at);
  const all = [
    `Watch ${displayTitle(r.title, made)}`,
    `${day.format(made)} at ${clock(made)}`,
    r.kind === "session" && "session",
    r.highlight && "highlight",
    spoken(r.duration_ms / 1000),
    r.game,
    size(r.size_bytes),
    markOf(r.copy)?.long,
  ];
  return all.filter(Boolean).join(", ");
}
