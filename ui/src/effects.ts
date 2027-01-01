import type { Moved, Settings, Snapshot } from "./api";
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
      : s.cs2_highlights
        ? "Nothing is held, and no clip can be saved, until you turn the recorder on or open CS2."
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
      ? s.only_game_audio && s.capture === "game"
        ? "You hear only the game. Music and voice chat in other programs stay out."
        : "You hear everything the computer plays, voice chat included."
      : s.microphone
        ? "Clips have your voice and nothing else."
        : "Clips are silent.",
    mic: s.microphone
      ? s.game_audio
        ? "Your voice is in every clip. You can turn it down or off in each one later."
        : "Your voice is in every clip."
      : "Your voice isn't recorded.",
    updates: s.check_updates
      ? "Asks GitHub twice a day if there's a newer openclip, and says nothing about you or your clips. You choose when to install it."
      : "You'd only hear about a new version by looking for it yourself.",
    limit: s.storage_limit_gb
      ? `Room for about ${spoken(Math.floor((s.storage_limit_gb * 1e9) / bytesFor(3600, s) * 60) * 60)} of footage. When it's full, the oldest recordings go first. Favorites stay.${s.cs2_highlights ? " Highlights have their own limit under Games." : ""}`
      : `Nothing is ever deleted to make room. You've used ${size(used)} so far.`,
  };
}

/** How long after a kill its highlight is saved, in seconds. Same rule as `highlights.rs`. */
export const highlightDelay = (buffer: number) =>
  Math.max(4, buffer - 5 - Math.min(5, 3 + buffer / 60));

/** What the highlights' own storage limit does. */
export const highlightLimit = (limitGb: number, used: number) =>
  limitGb
    ? `You've used ${size(used)}. When it's full, the oldest highlights go first. Favorites stay, and so do your own clips and sessions.`
    : `No highlight is ever deleted to make room. You've used ${size(used)} so far.`;

/** What would spoil the next clip, and what to do about it. */
export function warnings({ status, settings: s }: Pick<Snapshot, "status" | "settings">) {
  const { misses_game, slow, no_microphone, little_space } = status.condition;
  const list: { strong: string; text: string; screen?: boolean }[] = [];
  if (misses_game && s.capture === "game")
    list.push({
      strong: "openclip can't see your game.",
      text: "Clips would be black. Some games don't let other programs in, and other recorders can be in the way. Recording the whole screen works with every game.",
      screen: true,
    });
  else if (misses_game)
    list.push({
      strong: "openclip can't see your screen.",
      text: "Clips would be black. Close other recorders, then turn the recorder off and on.",
    });
  if (slow)
    list.push({
      strong: "Your PC can't keep up.",
      text: "Clips stutter. A lower resolution or fewer frames per second in Settings helps, and so does closing other recorders.",
    });
  if (no_microphone)
    list.push({
      strong: `${s.microphone_device?.name ?? "Your microphone"} isn't plugged in.`,
      text: "Your voice is missing from clips until it is.",
    });
  if (little_space !== null)
    list.push({
      strong: "The recordings drive is almost full.",
      text: `${little_space ? `About ${size(little_space)} is` : "Nothing is"} left. Clips can't be saved once it runs out.`,
    });
  return list;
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

/** What making a copy for Discord would do to this much of a recording. */
export function discord(ms: number, bytes: number, changed: boolean, limitMb: number) {
  const limit = limitMb * 980_000; // the same as `Settings::discord_bytes`
  if (!changed && bytes <= limit) return { fits: true, effect: "It's small enough as it is." };
  // Past this nothing watchable fits. The same as in `shrink::plan`: 95% of it, at 296 kbps.
  const longest = (limit * 8 * 0.95) / 296;
  if (ms > longest)
    return { fits: false, effect: `Too long for that. Cut it to ${Math.floor(longest / 60_000)} minutes.` };
  const kbps = (limit * 8) / ms;
  if (kbps >= 3_500) return { fits: true, effect: "It stays sharp." };
  if (kbps >= 1_200) return { fits: true, effect: "A little softer." };
  return { fits: true, effect: "It gets blurry. Shorter looks better." };
}
