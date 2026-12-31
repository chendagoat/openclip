<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, type Settings, type Snapshot } from "./api";
  import { hotkey, hotkeyLabel } from "./format";

  interface Props {
    snap: Snapshot;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
  }
  let { snap, attempt }: Props = $props();
  const s = $derived(snap.settings);
  let listening = $state<"clip_hotkey" | "session_hotkey">();

  const set = (change: Partial<Settings>) =>
    attempt(() => api.updateSettings({ ...$state.snapshot(s), ...change }));

  async function chooseFolder() {
    const folder = await open({ directory: true, defaultPath: snap.recordings_dir });
    if (folder) set({ recordings_dir: folder });
  }

  function listen(which: "clip_hotkey" | "session_hotkey") {
    listening = which;
    api.pauseHotkeys();
  }

  function stopListening() {
    if (!listening) return;
    listening = undefined;
    api.resumeHotkeys();
  }

  function onkeydown(e: KeyboardEvent) {
    if (!listening) return;
    e.preventDefault();
    if (e.key === "Escape") return stopListening();
    const keys = hotkey(e);
    if (!keys) return;
    const which = listening;
    listening = undefined;
    set({ [which]: keys }); // also turns the hotkeys back on
  }
</script>

<svelte:window {onkeydown} onblur={stopListening} />

{#snippet choices(label: string, key: keyof Settings, value: unknown, options: [unknown, string][])}
  <label>
    <span>{label}</span>
    <select
      value={options.findIndex(([v]) => v === value)}
      onchange={(e) => set({ [key]: options[+e.currentTarget.value][0] })}>
      {#if !options.some(([v]) => v === value)}<option value={-1}>{value}</option>{/if}
      {#each options as [, text], i}<option value={i}>{text}</option>{/each}
    </select>
  </label>
{/snippet}

{#snippet toggle(label: string, key: keyof Settings, value: boolean)}
  <label>
    <span>{label}</span>
    <input type="checkbox" checked={value} onchange={(e) => set({ [key]: e.currentTarget.checked })} />
  </label>
{/snippet}

<div class="page">
  {#if snap.status.restart_needed}
    <p class="note">Your changes apply once the session is over and the recorder restarts.</p>
  {/if}

  <section>
    <h2>Recording</h2>
    {@render toggle("Turn the recorder on when openclip starts", "start_buffer_on_launch", s.start_buffer_on_launch)}
    {@render choices("Clip length", "buffer_seconds", s.buffer_seconds, [
      [15, "15 seconds"], [30, "30 seconds"], [60, "1 minute"], [120, "2 minutes"], [300, "5 minutes"],
    ])}
    {#if snap.windows}
      {@render choices("Record", "capture", s.capture, [
        ["game", "The fullscreen game"], ["screen", "The whole screen"],
      ])}
    {/if}
    {@render choices("Resolution", "output_height", s.output_height, [
      [null, "Same as the screen"], [1440, "1440p"], [1080, "1080p"], [720, "720p"],
    ])}
    {@render choices("Frame rate", "fps", s.fps, [[30, "30 fps"], [60, "60 fps"], [120, "120 fps"]])}
    {@render choices("Quality", "bitrate_kbps", s.bitrate_kbps, [
      [10_000, "Small files (10 Mbps)"], [20_000, "Good (20 Mbps)"],
      [40_000, "High (40 Mbps)"], [80_000, "Very high (80 Mbps)"],
    ])}
    {@render toggle("Record game sound", "game_audio", s.game_audio)}
    {@render toggle("Record microphone", "microphone", s.microphone)}
    {#if snap.status.encoder}
      <p class="dim">Encoding with {snap.status.encoder}</p>
    {/if}
  </section>

  <section>
    <h2>Hotkeys</h2>
    {#if snap.wayland}
      <p class="dim">
        Your desktop (Wayland) handles hotkeys itself. In its keyboard settings, add a shortcut that
        runs <code>openclip --save-clip</code>, and one that runs
        <code>openclip --toggle-session</code>.
      </p>
    {:else}
      {#each [["Save clip", "clip_hotkey"], ["Start or stop a session", "session_hotkey"]] as const as [label, key]}
        <label>
          <span>{label}</span>
          <button onclick={() => (listening === key ? stopListening() : listen(key))}>
            {listening === key ? "Press a key…" : hotkeyLabel(s[key]) || "None"}
          </button>
        </label>
      {/each}
    {/if}
  </section>

  <section>
    <h2>Storage</h2>
    <label>
      <span>Folder <small class="dim">{snap.recordings_dir}</small></span>
      <button onclick={chooseFolder}>Change</button>
    </label>
    {@render choices("Space to use", "storage_limit_gb", s.storage_limit_gb, [
      [10, "10 GB"], [25, "25 GB"], [50, "50 GB"], [100, "100 GB"], [250, "250 GB"], [0, "No limit"],
    ])}
    <p class="dim">When it's full, the oldest recordings are deleted. Favorites never are.</p>
  </section>
</div>

<style>
  .page { max-width: 620px; margin: 0 auto; display: grid; gap: 16px; }
  section {
    padding: 16px 20px;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 12px;
  }
  h2 { font-size: 15px; margin-bottom: 8px; }
  label { display: flex; align-items: center; justify-content: space-between; gap: 20px; min-height: 44px; }
  label span { min-width: 0; overflow-wrap: anywhere; }
  small { display: block; }
  input[type="checkbox"] { width: 18px; height: 18px; accent-color: var(--green); }
  code { background: var(--raised); padding: 1px 6px; border-radius: 5px; user-select: text; }
  .note { color: var(--yellow); }
</style>
