import type { Moved, Recording, Settings } from "./api";
import { size } from "./format";

/** A length in words: "30 seconds", "5 hours 33 minutes". */
export function spoken(seconds: number): string {
  const count = (n: number, unit: string) => `${n} ${unit}${n === 1 ? "" : "s"}`;
  if (seconds < 60) return count(Math.floor(seconds), "second");
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) {
    const rest = Math.floor(seconds % 60);
    return count(minutes, "minute") + (rest ? ` ${count(rest, "second")}` : "");
  }
  const rest = minutes % 60;
  return count(Math.floor(minutes / 60), "hour") + (rest ? ` ${count(rest, "minute")}` : "");
}

export const bytesFor = (seconds: number, s: Pick<Settings, "bitrate_kbps">) =>
  seconds * s.bitrate_kbps * 125;

/** What each setting does in practice, as it is set now. */
export function effects(s: Settings, used: number) {
  const hour = size(bytesFor(3600, s));
  const clip = size(bytesFor(s.buffer_seconds, s));
  return {
    length: `Each clip reaches back ${spoken(s.buffer_seconds)} and takes about ${clip}. The recorder uses that much memory while it's on.`,
    launch: s.start_buffer_on_launch
      ? "You can save a clip as soon as openclip is open."
      : "Nothing is held, and no clip can be saved, until you turn the recorder on.",
    clipKey: s.clip_hotkey
      ? `Press it in game to keep the last ${spoken(s.buffer_seconds)}.`
      : "Without a key, only the Save clip button works.",
    sessionKey: s.session_hotkey
      ? `Press once to start and again to end. Every hour takes about ${hour}.`
      : "Without a key, only the Record session button works.",
    capture:
      s.capture === "game"
        ? "Only a fullscreen game is recorded. Your desktop and other windows never show."
        : "Everything on your main screen is recorded, messages and notifications too.",
    height:
      s.output_height === null
        ? "Every pixel your screen shows."
        : s.output_height <= 720
          ? "Easy to share, but small text in the game gets hard to read. Files stay the same size."
          : s.output_height <= 1080
            ? "Sharp on most screens. Files stay the same size."
            : "More detail on a big screen, best with 40 megabits or more. Files stay the same size.",
    fps:
      s.fps <= 30
        ? "Fast turns look choppier. The least work for your PC."
        : s.fps <= 60
          ? "Fast turns stay smooth."
          : "Smooth even at half speed, for about twice the work of 60.",
    quality: `An hour takes about ${hour}, a clip about ${clip}.`,
    game: s.game_audio
      ? "You hear everything the computer plays, voice chat included."
      : s.microphone
        ? "Clips have your voice and nothing else."
        : "Clips are silent.",
    mic: s.microphone
      ? s.game_audio
        ? "Your voice is mixed into the game sound and can't be taken out later."
        : "Your voice is in every clip."
      : "Your voice isn't recorded.",
    updates: s.check_updates
      ? "Asks GitHub twice a day if there's a newer openclip, and says nothing about you or your clips. You choose when to install it."
      : "You'd only hear about a new version by looking for it yourself.",
    limit: s.storage_limit_gb
      ? `Room for about ${spoken(Math.floor((s.storage_limit_gb * 1e9) / bytesFor(3600, s) * 60) * 60)} of footage. When it's full, the oldest recordings go first. Favorites stay.`
      : `Nothing is ever deleted to make room. You've used ${size(used)} so far.`,
  };
}

const recordings = (n: number) => `${n} recording${n === 1 ? "" : "s"}`;

/** What to say once recordings have been moved, or some of them. */
export function movedMessage({ moved, stayed, problem, cancelled }: Moved) {
  if (cancelled)
    return {
      text: "Stopped moving",
      note: `${moved} moved, ${stayed} still where ${stayed === 1 ? "it was" : "they were"}`,
    };
  if (stayed)
    return {
      text: `${recordings(stayed)} couldn't be moved`,
      note: `${stayed === 1 ? "It's" : "They're"} safe where ${stayed === 1 ? "it was" : "they were"}. ${problem ?? ""}`.trim(),
      bad: true,
    };
  if (!moved) return { text: "Nothing had to move", note: "New recordings go there" };
  return { text: "Moved", note: recordings(moved) };
}

/** What the folder setting does, and whether anything was left behind in another one. */
export function folderEffect(elsewhere: number): string {
  return elsewhere
    ? `New recordings go here, but ${recordings(elsewhere)} ${elsewhere === 1 ? "is" : "are"} still in another folder.`
    : "New recordings go here. Moving your videos takes the ones you have to another folder too.";
}

const DISCORD_BYTES = 19e6;
/** Past this nothing watchable fits. Same limit as `shrink::plan`. */
const LONGEST_MS = 8 * 60_000;

/** What making a copy for Discord would do to this much of a recording. */
export function discord(ms: number, bytes: number, trimmed: boolean) {
  if (!trimmed && bytes <= DISCORD_BYTES)
    return { fits: true, effect: "Already small enough. It's copied as it is." };
  if (ms > LONGEST_MS)
    return { fits: false, effect: "Too long to fit in 19 MB. Trim it to 8 minutes or less." };
  if (ms <= 40_000) return { fits: true, effect: "Fits it in 19 MB. It stays sharp." };
  if (ms <= 120_000)
    return { fits: true, effect: "Fits it in 19 MB. A little softer than the original." };
  return { fits: true, effect: "Fits it in 19 MB, but it gets blurry. Shorter cuts look better." };
}

/** What a storage limit would delete right away. Same rule as `Library::cleanup_plan`. */
export function wouldDelete(newestFirst: Recording[], limitGb: number): Recording[] {
  if (!limitGb) return [];
  let total = newestFirst.reduce((sum, r) => sum + r.size_bytes, 0);
  const gone: Recording[] = [];
  for (const r of newestFirst.slice(1).reverse()) {
    if (total <= limitGb * 1e9) break;
    if (r.favorite) continue;
    total -= r.size_bytes;
    gone.push(r);
  }
  return gone;
}
