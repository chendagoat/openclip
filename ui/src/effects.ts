import type { Moved, Settings, Snapshot } from "./api";
import { duration, size } from "./format";

/** What to say under the encoder's name if it runs on the processor. */
export function forProcessor(encoder: string | null): string | undefined {
  const text =
    "Your processor does the recording, which games need too. Record lighter, under Picture, takes the least of it.";
  if (encoder === "obs_x264")
    return `${text} If your graphics card can record, a newer driver may bring that back.`;
  if (encoder === "com.apple.videotoolbox.videoencoder.h264") return text;
}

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

/** What the recorder is doing. `held` is how much it has of the last seconds, in milliseconds. */
export function recorderLine({ problems, status: s, settings }: Snapshot, held: number): string {
  if (problems.engine) return "Can't record right now";
  if (!s.ready) return "Getting ready";
  if (!s.buffering) return "Off. Nothing is being held.";
  if (s.waiting) return "Ready. It starts with your next fullscreen game.";
  if (s.condition.blind && settings.capture === "game") return "Waiting for a fullscreen game";
  if (held < settings.buffer_seconds * 1000) return `Holding ${duration(held)} so far`;
  return `Holding the last ${spoken(settings.buffer_seconds).replace(/^1 /, "")}`;
}

export const bytesFor = (seconds: number, s: Pick<Settings, "bitrate_kbps">) =>
  seconds * s.bitrate_kbps * 125;

/** What each setting does in practice, as it is set now. */
export function effects(s: Settings, used: number, highlighted = "", windows = true) {
  const hour = size(bytesFor(3600, s));
  const clip = size(bytesFor(s.buffer_seconds, s));
  return {
    length: `Each clip reaches back ${spoken(s.buffer_seconds)} and takes about ${clip}. The recorder uses that much memory while it's on.`,
    launch: s.start_buffer_on_launch
      ? "You can save a clip as soon as openclip is open."
      : highlighted
        ? `Nothing is held, and no clip can be saved, until you turn the recorder on or open ${highlighted}.`
        : "Nothing is held, and no clip can be saved, until you turn the recorder on.",
    popup: !s.saved_popup
      ? "Only openclip's own window says so."
      : windows
        ? "A small note in the corner of the screen for three seconds. It makes no sound, clicks go through it, and it isn't in your clips."
        : "Your desktop shows a silent notification.",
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
      ? "Asks GitHub twice a day if there's a newer openclip, and says nothing about you or your clips. It installs nothing until you say so."
      : "You'd only hear about a new version by looking for it yourself.",
    discord: s.discord_presence
      ? "While the recorder is on, your Discord profile says you're using openclip and for which game. It shows none of your clips, and Discord has to be open on this computer."
      : "Discord hears nothing from openclip.",
    space: s.space_warning
      ? `Says so once when less than ${s.space_warning_gb} GB is free, also while the recorder is off, but never over a game.`
      : "You'd only hear about it while recording, when there is hardly room for another clip.",
    limit: s.storage_limit_gb
      ? `Room for about ${spoken(Math.floor((s.storage_limit_gb * 1e9) / bytesFor(3600, s) * 60) * 60)} of footage. ${s.storage_limit_deletes ? "When it's full, the oldest recordings go first." : "When it's full, openclip asks before it deletes the oldest."} Favorites stay.${highlighted ? " Highlights have their own limit under Games." : ""}`
      : `Nothing is ever deleted to make room. You've used ${size(used)} so far.`,
  };
}

/** How much is kept before and after a moment, in seconds, with a clip length of `buffer`. The same
 * as `Around::fit` in `highlights.rs`. */
export function around(buffer: number, before: number, after: number) {
  const room = Math.max(0, buffer - margin(buffer));
  const kept = Math.max(4, Math.min(after, room - 5));
  return { before: Math.max(5, Math.min(before, room - kept)), after: kept };
}

const margin = (buffer: number) => 3 + Math.min(2, buffer / 60);

/** How long after a moment its highlight is saved, in seconds. Same rule as `highlights.rs`. */
export const highlightDelay = (buffer: number, before: number, after = 4) =>
  Math.max(after, buffer - before - margin(buffer));

/** What the highlights' own storage limit does. */
export const highlightLimit = (limitGb: number, used: number, deletes: boolean) =>
  limitGb
    ? `You've used ${size(used)}. When it's full, ${deletes ? "the oldest highlights go first" : "openclip asks before it deletes the oldest"}. Favorites stay, and so do your own clips and sessions.`
    : `No highlight is ever deleted to make room. You've used ${size(used)} so far.`;

type Picture = Pick<Settings, "output_height" | "fps" | "bitrate_kbps">;

/** The picture a slow PC can record next to a game, or nothing if it already is that light. The same
 * as `Settings::lighten`. */
export function lighter(s: Picture): Picture | undefined {
  const light = {
    output_height: Math.min(s.output_height ?? 720, 720),
    fps: Math.min(s.fps, 30),
    bitrate_kbps: Math.min(s.bitrate_kbps, 10_000),
  };
  const same = light.output_height === s.output_height && light.fps === s.fps && light.bitrate_kbps === s.bitrate_kbps;
  return same ? undefined : light;
}

/** What was lost with a damaged or missing file, or with an earlier install. Until the player has read it, no limit deletes anything. */
export function lost({ library_damaged: list, settings: s }: Pick<Snapshot, "library_damaged" | "settings">) {
  if (!list && !s.limits_lost) return;
  const limit = (gb: number) => (gb ? `${gb} GB` : "none");
  const text = ["Your videos are still here, and openclip deletes nothing to make room until you continue."];
  if (list) text.push("Some may have lost their name or their star. Star your favorites again first.");
  if (s.limits_lost)
    text.push(
      `The storage limits are now ${limit(s.storage_limit_gb)} for clips and sessions, and ${limit(s.highlight_limit_gb)} for highlights. If yours were different, change them in Settings first, or older recordings could be deleted.`,
    );
  return {
    strong: list
      ? "The list of your recordings was damaged or incomplete."
      : "Your settings were damaged or missing.",
    text: text.join(" "),
    button: !list ? "These limits are right, continue" : s.limits_lost ? "Stars and limits are right, continue" : "My favorites have their star, continue",
  };
}

/** What would spoil the next clip, and what to do about it. */
export function warnings({ status, settings: s }: Pick<Snapshot, "status" | "settings">) {
  const { misses_game, slow, no_microphone, little_space } = status.condition;
  const list: { strong: string; text: string; screen?: boolean; lighter?: Picture }[] = [];
  const light = lighter(s);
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
      text: light
        ? "Clips stutter. Recording in 720p at 30 frames per second takes far less of it."
        : "Clips stutter, though openclip already records as lightly as it can. Close other recorders, or lower the game's own settings.",
      lighter: light,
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

/** What to ask before a limit deletes for the first time, or nothing if none is exceeded. */
export function roomQuestion({ room, settings: s }: Pick<Snapshot, "room" | "settings">) {
  const count = room.storage.count + room.highlights.count;
  if (!count) return;
  const bytes = size(room.storage.bytes + room.highlights.bytes);
  const clips = room.storage.count && `our clips and sessions take more than ${s.storage_limit_gb} GB`;
  const highlights = room.highlights.count && `our highlights ${clips ? "" : "take "}more than ${s.highlight_limit_gb} GB`;
  return {
    over: `Y${[clips, highlights].filter(Boolean).join(", and y")}.`,
    effect: `${count === 1 ? `The oldest recording, ${bytes},` : `The ${count} oldest recordings, ${bytes} in all,`} would go now and can't be brought back. From then on, the oldest make room for new ones. Favorites stay.`,
  };
}

/** The limits that the player said "Not now" about in this window, at what they were then. */
export type PutOff = { storage?: number; highlights?: number };

/** Whether that question comes by itself: once for each limit, unless it changes. */
export const roomAsksItself = ({ room, settings: s }: Pick<Snapshot, "room" | "settings">, put: PutOff) =>
  (room.storage.count > 0 && !s.storage_room_asked && put.storage !== s.storage_limit_gb) ||
  (room.highlights.count > 0 && !s.highlight_room_asked && put.highlights !== s.highlight_limit_gb);

/** What to say about a drive that is almost full. */
export function driveWarning({ drive_low, settings: s }: Pick<Snapshot, "drive_low" | "settings">) {
  if (drive_low === null) return;
  const clips = Math.floor(drive_low / bytesFor(s.buffer_seconds, s));
  return {
    strong: "Your recordings drive is getting full.",
    text: `${drive_low ? `About ${size(drive_low)} is left, ${clips ? `enough for about ${clips} clip${clips === 1 ? "" : "s"}` : "too little for a clip"}.` : "Less than 100 MB is left."} Once it's full, nothing more can be saved.`,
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

/** What making a copy for Discord would do to this much of a recording. */
export function discord(ms: number, bytes: number, changed: boolean, limitMb: number) {
  const limit = limitMb * 980_000; // the same as `Settings::discord_bytes`
  if (!changed && bytes <= limit) return { fits: true, effect: "It's small enough as it is." };
  // Past this nothing watchable fits. The same as in `shrink::plan`: 95% of it, at 296 kbps.
  const longest = (limit * 8 * 0.95) / 296;
  if (ms > longest)
    return { fits: false, effect: `Cut it to ${Math.floor(longest / 60_000)} minutes.` };
  const kbps = (limit * 8) / ms;
  if (kbps >= 3_500) return { fits: true, effect: "It stays sharp." };
  if (kbps >= 1_200) return { fits: true, effect: "A little softer." };
  return { fits: true, effect: "It gets blurry. Shorter looks better." };
}
