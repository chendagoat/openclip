import { spoken } from "./effects";
import type { Snapshot } from "./api";

export interface Step {
  /** The `data-tour` name of the control to light up. */
  at: string;
  says: string;
}

/** One short sentence for each control, in the order someone would first need them. */
export function steps({ settings, windows, wayland, status }: Snapshot): Step[] {
  const length = spoken(settings.buffer_seconds).replace(/^1 /, "");
  const key = settings.clip_hotkey && !wayland ? `, or ${settings.clip_hotkey} in a game,` : "";
  return [
    { at: "recorder", says: `Turn this on and openclip remembers your last ${length} of play.` },
    { at: "save", says: `Press this${key} to keep them as a clip.` },
    {
      at: "session",
      says: status.session
        ? "It's recording now, so press it again when you're done."
        : "Want the whole match? This records until you press it again.",
    },
    { at: "shelf-all", says: "Everything you save waits here to watch or trim." },
    { at: "settings", says: "Change the keys, the clip length and more in here." },
    ...(windows
      ? [{ at: "capture", says: "Choose if it sees only your game or your whole screen." }]
      : []),
  ];
}
