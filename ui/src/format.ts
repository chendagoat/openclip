export function duration(ms: number): string {
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

export function size(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e6) return `${Math.round(bytes / 1e6)} MB`;
  return `${Math.round(bytes / 1e3)} KB`;
}

const MODIFIERS = new Set(["Control", "Shift", "Alt", "Meta", "AltGraph"]);

/** The hotkey for a key press, such as "Ctrl+Shift+KeyS", or null while only modifiers are down. */
export function hotkey(
  e: Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">,
): string | null {
  if (MODIFIERS.has(e.key) || !e.code) return null;
  const mods = [
    e.ctrlKey && "Ctrl",
    e.altKey && "Alt",
    e.shiftKey && "Shift",
    e.metaKey && "Super",
  ].filter(Boolean);
  return [...mods, e.code].join("+");
}

const TYPING = /^(Key.|Digit\d|Space|Enter|Tab|Backspace|Delete|Arrow.+|Minus|Equal|Bracket.+|Backslash|Semicolon|Quote|Backquote|Comma|Period|Slash|Intl.+)$/;

/** Whether a hotkey leaves other programs the keys they need. They no longer get the ones it uses. */
export function allowed(keys: string): boolean {
  const all = keys.split("+");
  return !TYPING.test(all.at(-1)!) || all.slice(0, -1).some((mod) => mod !== "Shift");
}

/** What is printed on each key of a hotkey. */
export function hotkeyCaps(keys: string): string[] {
  return keys.split("+").map((k) => k.replace(/^(Key|Digit)(?=.$)/, ""));
}

/** A position in a video, to a tenth of a second. */
export function timecode(ms: number): string {
  return `${duration(ms)}.${Math.floor((ms % 1000) / 100)}`;
}

/** Reads "1:02.5", "62.5" or "1:02:05" as milliseconds, or null if it isn't a time. */
export function parseTime(text: string): number | null {
  const parts = text.trim().replace(",", ".").split(":");
  if (parts.length > 3 || !parts.every((p, i) => /^\d+$/.test(p) || (i === parts.length - 1 && /^\d*\.?\d+$/.test(p))))
    return null;
  return Math.round(parts.reduce((sum, p) => sum * 60 + Number(p), 0) * 1000);
}

// Making one takes long, and a library has thousands of times.
const time = new Intl.DateTimeFormat([], { hour: "numeric", minute: "2-digit" });

export function clock(date: Date): string {
  return time.format(date);
}

const FILE_TITLE = /^(Clip|Session) \d{4}-\d\d-\d\d \d\d-\d\d-\d\d(?: trim \d+)?/;

/** Recordings start out titled after their file. Until someone renames one, show the time. */
export function displayTitle(title: string, created: Date): string {
  return title.replace(FILE_TITLE, (_, kind) => `${kind} at ${clock(created)}`);
}

export interface Day<T> {
  key: string;
  name: string;
  date: string;
  items: T[];
}

/** What takes the most space first. The newest of the same size comes first, if it did before. */
export const largestFirst = <T extends { size_bytes: number }>(items: T[]): T[] =>
  [...items].sort((a, b) => b.size_bytes - a.size_bytes);

/** Groups recordings, already newest first, under the day they were made. */
export function byDay<T extends { created_at: string }>(items: T[], now = new Date()): Day<T>[] {
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  const days: Day<T>[] = [];
  for (const item of items) {
    const date = new Date(item.created_at);
    const key = date.toDateString();
    if (days.at(-1)?.key !== key) {
      const name =
        key === now.toDateString()
          ? "Today"
          : key === yesterday.toDateString()
            ? "Yesterday"
            : date.toLocaleDateString([], { weekday: "long" });
      const sameYear = date.getFullYear() === now.getFullYear();
      days.push({
        key,
        name,
        date: date.toLocaleDateString([], {
          day: "numeric",
          month: "short",
          year: sameYear ? undefined : "numeric",
        }),
        items: [],
      });
    }
    days.at(-1)!.items.push(item);
  }
  return days;
}
