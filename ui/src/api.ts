import { invoke } from "@tauri-apps/api/core";

export interface Recording {
  id: number;
  title: string;
  kind: "clip" | "session";
  created_at: string;
  duration_ms: number;
  size_bytes: number;
  favorite: boolean;
  /** What was played, if openclip could tell. */
  game: string | null;
  /** openclip saved it by itself. */
  highlight?: boolean;
  /** What is known about its copy. Missing if it has none, or no extension is on. */
  copy?: Marked;
}

export interface Marked {
  state: "waiting" | "sending" | "copied" | "gone" | "unsure";
  /** When the copy was last seen whole. */
  checked_at: string | null;
  /** Why it couldn't be made yet. */
  problem: string | null;
}

/** The player's own storage that clips are copied to. */
export interface Extension {
  on: "folder" | null;
  /** openclip no longer knows which one was on, and deletes nothing until the player says. */
  lost: boolean;
  /** A newer openclip has set it up. */
  newer: boolean;
  folder: string | null;
  /** The copies are on the same drive as the recordings. */
  same_drive: boolean;
  /** The storage limits that were set before it was turned on, until they are set again. */
  limits: { storage_gb: number; highlight_gb: number } | null;
  waiting: number;
  copied: number;
  /** How far along the clip that is being sent is, from 0 to 1. */
  sending: number | null;
  paused: boolean;
  problem: string | null;
}

/** A clip in that storage. */
export interface StoredCopy {
  id: string;
  title: string;
  favorite: boolean;
  highlight: boolean;
  game: string | null;
  recorded_at: string;
  duration_ms: number;
  size_bytes: number;
  /** The same recording on this computer. */
  here: number | null;
  /** Only the information about it is there. */
  missing: boolean;
}

export interface Amount {
  count: number;
  bytes: number;
}

export interface Microphone {
  id: string;
  name: string;
}

/** Which kills in CS2 become highlights, and how much around them. */
export interface Cs2Rules {
  /** How many have to follow each other closely. */
  kills: number;
  /** In seconds. Less if the clip length has no room for it. */
  before: number;
  after: number;
  /** Only Competitive, Premier and Wingman. */
  ranked_only: boolean;
  deathmatch: "ask" | "keep" | "skip";
}

export interface Settings {
  recordings_dir: string | null;
  buffer_seconds: number;
  fps: number;
  bitrate_kbps: number;
  output_height: number | null;
  capture: "game" | "screen";
  game_audio: boolean;
  /** Without music, voice chat and other programs. Needs "game" capture. */
  only_game_audio: boolean;
  microphone: boolean;
  /** Whichever one the system uses if there's none here. */
  microphone_device: Microphone | null;
  clip_hotkey: string;
  session_hotkey: string;
  /** The limits were lost with the settings file, and delete nothing until the player has read that. */
  readonly limits_lost: boolean;
  storage_limit_gb: number;
  /** The player has said that the limit may delete the oldest. Until then it deletes nothing. */
  readonly storage_limit_deletes: boolean;
  readonly highlight_limit_deletes: boolean;
  /** That question was put off, so it doesn't come by itself. */
  readonly storage_room_asked: boolean;
  readonly highlight_room_asked: boolean;
  /** Say so when less than this is free on the drive. */
  space_warning: boolean;
  space_warning_gb: number;
  /** What copies for Discord have to fit in. */
  discord_limit_mb: number;
  start_buffer_on_launch: boolean;
  check_updates: boolean;
  started: boolean;
  toured: boolean;
  wayland_token: string | null;
  /** Changed with `switchHighlights`. Null if the player never decided and doesn't seem to play it. */
  readonly cs2_highlights: boolean | null;
  cs2: Cs2Rules;
  /** The same for Geometry Dash, which openclip only asks about. */
  readonly geometry_dash_highlights: boolean | null;
  /** The player has read the notice, or used the switch. */
  readonly cs2_told: boolean;
  /** The player has been shown their first highlights. */
  readonly cs2_shown: boolean;
  highlight_limit_gb: number;
  /** Show on the screen that a clip was saved, while the window is out of sight. */
  saved_popup: boolean;
  /** Show on Discord that openclip is on, and for which game. */
  discord_presence: boolean;
}

export type GameId = "cs2" | "geometry_dash";

/** How it's going with one of the games that openclip knows. */
export interface Connection {
  game: GameId;
  state: "off" | "waiting" | "connected" | "closed";
  problem: string | null;
  /** The player has it, and hasn't said whether openclip should save highlights of it. */
  offer: boolean;
}

/** What keeps recordings from turning out well while the recorder runs. */
export interface Condition {
  /** Nothing to record right now. Normal without a game. */
  blind: boolean;
  /** The same, though there should be something. */
  misses_game: boolean;
  slow: boolean;
  no_microphone: boolean;
  /** What is left on the drive, if that is little. */
  little_space: number | null;
}

export interface Snapshot {
  status: {
    ready: boolean;
    buffering: boolean;
    /** It's on, and holds nothing until there is a game in the picture. */
    waiting: boolean;
    session: boolean;
    buffering_since_ms: number | null;
    session_since_ms: number | null;
    encoder: string | null;
    restart_needed: boolean;
    /** It ended by itself, and openclip goes on trying to turn it back on. */
    retrying: boolean;
    condition: Condition;
  };
  problems: { engine: string | null; hotkeys: string[]; same_hotkeys: boolean };
  settings: Settings;
  /** Without the undecided ones. */
  recordings: Recording[];
  recordings_dir: string;
  /** Without highlights, which have their own limit. */
  total_bytes: number;
  highlight_bytes: number;
  /** Highlights from Deathmatch that wait for an answer. */
  undecided: Amount;
  /** Favorites may have lost their star, and nothing is deleted until the player has read that. */
  library_damaged: boolean;
  /** Videos may still be missing from the library, because openclip just started. */
  searching: boolean;
  /** What each limit would delete, if it may not yet. */
  room: { storage: Amount; highlights: Amount };
  /** What is free on the drive, if that is little. */
  drive_low: number | null;
  /** The player still has to be told. */
  drive_warning: boolean;
  /** The games that openclip knows and that run on this system. */
  games: Connection[];
  /** Whether openclip can show itself on Discord. */
  discord: boolean;
  extension: Extension;
  media_url: string;
  thumbnails_url: string;
  has_ffmpeg: boolean;
  wayland: boolean;
  windows: boolean;
  version: string;
  /** `installs` if openclip can put it in place by itself. */
  update: { version: string; installs: boolean } | null;
  /** How much of it has arrived, from 0 to 1, while it is being installed. */
  updating: number | null;
  /** How many recordings are in another folder than the chosen one. */
  elsewhere: number;
  /** How far along moving recordings is, from 0 to 1. */
  moving: number | null;
}

export interface Moved {
  moved: number;
  stayed: number;
  problem: string | null;
  cancelled: boolean;
}

/** How loud each sound is, from 0 to 1. `game` is for everything if there is only one sound track. */
export interface Levels {
  game: number;
  microphone: number;
}

/** The part of a recording to save or to copy. */
export interface Cut {
  startMs: number;
  endMs: number;
  levels: Levels;
}

export interface Copied {
  size_bytes: number;
  on_clipboard: boolean;
}

export const api = {
  snapshot: () => invoke<Snapshot>("snapshot"),
  saveClip: () => invoke("save_clip"),
  toggleSession: () => invoke("toggle_session"),
  toggleRecorder: () => invoke("toggle_recorder"),
  /** Changes only what is given, so it can't undo a change the window hasn't heard of yet. */
  changeSettings: (changes: Partial<Omit<Settings, "cs2">> & { cs2?: Partial<Cs2Rules> }) => invoke("change_settings", { changes }),
  switchHighlights: (game: GameId, on: boolean) => invoke("switch_highlights", { game, on }),
  openGeode: () => invoke("open_geode"),
  closeGameNotice: () => invoke("close_game_notice"),
  closeFirstHighlights: () => invoke("close_first_highlights"),
  /** Lets the storage limits delete again after the library was damaged or the limits were lost. */
  acceptLibrary: () => invoke("accept_library"),
  keepUndecided: () => invoke("keep_undecided"),
  deleteUndecided: () => invoke("delete_undecided"),
  /** What a storage limit would delete right away. */
  wouldDelete: (limitGb: number, highlights: boolean) =>
    invoke<Amount>("would_delete", { limitGb, highlights }),
  /** Lets the limits delete the oldest, now and from now on. */
  makeRoom: (storage: boolean, highlights: boolean) => invoke("make_room", { storage, highlights }),
  putOffRoom: (storage: boolean, highlights: boolean) => invoke("put_off_room", { storage, highlights }),
  /** Sets a limit that the player has agreed to, with what it deletes. */
  agreeToLimit: (limitGb: number, highlights: boolean) =>
    invoke("agree_to_limit", { limitGb, highlights }),
  closeDriveWarning: () => invoke("close_drive_warning"),
  rename: (id: number, title: string) => invoke("rename", { id, title }),
  setFavorite: (id: number, favorite: boolean) => invoke("set_favorite", { id, favorite }),
  remove: (id: number) => invoke("delete", { id }),
  trim: (id: number, cut: Cut) => invoke<Recording>("trim", { id, ...cut }),
  isSplit: (id: number) => invoke<boolean>("is_split", { id }),
  copyFile: (id: number, cut: Cut) => invoke<Copied>("copy_file", { id, ...cut }),
  copyForDiscord: (id: number, cut: Cut) => invoke<Copied>("copy_for_discord", { id, ...cut }),
  cancelDiscordCopy: () => invoke("cancel_discord_copy"),
  showCopy: () => invoke("show_copy"),
  showRecording: (id: number) => invoke("show_recording", { id }),
  microphones: () => invoke<Microphone[]>("microphones"),
  moveRecordings: (folder: string) => invoke<Moved>("move_recordings", { folder }),
  cancelMove: () => invoke("cancel_move"),
  checkForUpdate: () => invoke<boolean>("check_for_update"),
  openUpdate: () => invoke("open_update"),
  /** Closes openclip if it works, and opens it as the new one. */
  installUpdate: () => invoke("install_update"),
  turnOnFolder: (folder: string) => invoke("turn_on_folder", { folder }),
  turnOffExtension: () => invoke("turn_off_extension"),
  backUp: (ids: number[]) => invoke<number>("back_up", { ids }),
  /** All of them without an ID. */
  cancelBackUp: (id: number | null) => invoke("cancel_back_up", { id }),
  pauseCopies: (paused: boolean) => invoke("pause_copies", { paused }),
  retryCopies: () => invoke("retry_copies"),
  /** Asks the storage itself whether a whole copy is there. */
  lookUp: (id: number) => invoke<"off" | "whole" | "unsure">("look_up", { id }),
  copies: () => invoke<StoredCopy[]>("copies"),
  getBack: (id: string) => invoke<Recording>("get_back", { id }),
  cancelGetBack: () => invoke("cancel_get_back"),
  /** Text about openclip itself, without names, titles or folders. */
  copyReport: () => invoke("copy_report"),
  pauseHotkeys: () => invoke("pause_hotkeys"),
  resumeHotkeys: () => invoke("resume_hotkeys"),
};
