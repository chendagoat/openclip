import type { Extension, Marked, Snapshot } from "./api";
import { size } from "./format";

const clips = (n: number) => `${n} clip${n === 1 ? "" : "s"}`;

/** What openclip found when it looked for a copy. */
export type Found = "off" | "whole" | "unsure";

/** What deleting does. `found` is missing while openclip is still looking. */
export function deleteEffect(freed: string, found: Found | undefined): string {
  if (found === "off") return `It frees ${freed} and can't be brought back.`;
  const after = {
    whole: "There is a copy in your folder. openclip can't tell whether your cloud app has sent it on.",
    unsure: "openclip can't confirm a copy. This may be the last one.",
  };
  return `It frees ${freed}. ${found ? after[found] : "Looking for a copy…"}`;
}

const day = new Intl.DateTimeFormat([], { day: "numeric", month: "short", year: "numeric" });

/** What to say on a recording about its copy, or nothing if it has none. */
export function markOf(copy: Marked | undefined): { short: string; long: string } | undefined {
  if (!copy) return;
  const checked = copy.checked_at ? `, checked on ${day.format(new Date(copy.checked_at))}` : "";
  switch (copy.state) {
    case "copied":
      return { short: "copied", long: `Copied to your folder${checked}` };
    case "sending":
      return { short: "copying", long: "Being copied to your folder" };
    case "waiting":
      return {
        short: "waiting",
        long: `Waits to be copied to your folder${copy.problem ? `: ${copy.problem}` : ""}`,
      };
    case "gone":
      return { short: "copy gone", long: "The copy isn't in your folder any more" };
    case "unsure":
      return { short: "can't tell", long: "openclip can't tell whether there is a copy" };
  }
}

export function progressText({ copied, waiting, paused }: Extension): string {
  const text: string[] = [];
  if (copied) text.push(`${clips(copied)} ${copied === 1 ? "is" : "are"} backed up.`);
  if (waiting) {
    const wait = waiting === 1 ? "waits" : "wait";
    text.push(
      paused
        ? `${waiting} ${wait} until you continue.`
        : `${waiting} ${wait}, and ${waiting === 1 ? "goes" : "go"} on while you aren't playing.`,
    );
  }
  return text.join(" ") || "No clips are backed up yet.";
}

/** What to say while there is more than the limits allow, since nothing is deleted. */
export function overLimit({
  extension,
  settings: s,
  total_bytes,
  highlight_bytes,
}: Pick<Snapshot, "extension" | "settings" | "total_bytes" | "highlight_bytes">): string | undefined {
  if (!extension.on) return;
  const over = [
    [total_bytes, s.storage_limit_gb, ""],
    [highlight_bytes, s.highlight_limit_gb, " for highlights"],
  ] as const;
  const text = over
    .filter(([used, gb]) => gb && used > gb * 1e9)
    .map(([used, gb, what]) => `${size(used)} of ${gb} GB${what}`);
  if (text.length) return `${text.join(", and ")}. Nothing is deleted while your folder is on.`;
}

/** What a limit does, where `usual` is what it does without any extension. */
export function limitEffect(
  { extension }: Pick<Snapshot, "extension">,
  which: "storage_gb" | "highlight_gb",
  usual: string,
): string {
  if (extension.on)
    return "openclip deletes nothing while your folder is on, and only says when you're over this.";
  if (extension.lost || extension.newer)
    return "openclip deletes nothing until it's clear whether an extension is on. See Cloud.";
  const before = extension.limits?.[which];
  return before ? `It was ${before} GB before you turned your folder on. Choose it again to use it.` : usual;
}

/** What turning it off means. `only` is how many clips are nowhere else, if openclip could look. */
export function turnOffEffect(only: number | undefined): string {
  const there =
    only === undefined
      ? "openclip couldn't look which clips are only in your folder. "
      : only
        ? `${clips(only)} ${only === 1 ? "is" : "are"} only in your folder. To have ${only === 1 ? "it" : "them"} here too, get ${only === 1 ? "it" : "them"} back first. `
        : "";
  return `${there}The copies stay where they are. Your storage limit stays off until you choose it again in Settings.`;
}
