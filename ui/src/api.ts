import { invoke } from "@tauri-apps/api/core";

export interface Recording {
  id: number;
  title: string;
  kind: "clip" | "session";
  created_at: string;
  duration_ms: number;
  size_bytes: number;
  favorite: boolean;
}

export interface Settings {
  recordings_dir: string | null;
  buffer_seconds: number;
  fps: number;
  bitrate_kbps: number;
  output_height: number | null;
  capture: "game" | "screen";
  game_audio: boolean;
  microphone: boolean;
  clip_hotkey: string;
  session_hotkey: string;
  storage_limit_gb: number;
  start_buffer_on_launch: boolean;
  check_updates: boolean;
  started: boolean;
  toured: boolean;
  wayland_token: string | null;
}

export interface Snapshot {
  status: {
    ready: boolean;
    buffering: boolean;
    session: boolean;
    buffering_since_ms: number | null;
    session_since_ms: number | null;
    encoder: string | null;
    restart_needed: boolean;
  };
  problems: { engine: string | null; hotkeys: string[] };
  settings: Settings;
  recordings: Recording[];
  recordings_dir: string;
  total_bytes: number;
  media_url: string;
  has_ffmpeg: boolean;
  wayland: boolean;
  windows: boolean;
  version: string;
  update: { version: string } | null;
}

export interface DiscordCopy {
  size_bytes: number;
  on_clipboard: boolean;
}

export const api = {
  snapshot: () => invoke<Snapshot>("snapshot"),
  saveClip: () => invoke("save_clip"),
  toggleSession: () => invoke("toggle_session"),
  toggleRecorder: () => invoke("toggle_recorder"),
  updateSettings: (settings: Settings) => invoke("update_settings", { settings }),
  rename: (id: number, title: string) => invoke("rename", { id, title }),
  setFavorite: (id: number, favorite: boolean) => invoke("set_favorite", { id, favorite }),
  remove: (id: number) => invoke("delete", { id }),
  trim: (id: number, startMs: number, endMs: number) =>
    invoke<Recording>("trim", { id, startMs, endMs }),
  copyForDiscord: (id: number, startMs: number, endMs: number) =>
    invoke<DiscordCopy>("copy_for_discord", { id, startMs, endMs }),
  cancelDiscordCopy: () => invoke("cancel_discord_copy"),
  showDiscordCopy: () => invoke("show_discord_copy"),
  checkForUpdate: () => invoke<boolean>("check_for_update"),
  openUpdate: () => invoke("open_update"),
  pauseHotkeys: () => invoke("pause_hotkeys"),
  resumeHotkeys: () => invoke("resume_hotkeys"),
};
