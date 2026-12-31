<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import type { Snippet } from "svelte";
  import { api, type Settings, type Snapshot } from "./api";
  import { duration, hotkey } from "./format";
  import Choice from "./Choice.svelte";
  import Keys from "./Keys.svelte";
  import Switch from "./Switch.svelte";

  interface Props {
    snap: Snapshot;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
  }
  let { snap, attempt }: Props = $props();
  const s = $derived(snap.settings);
  let listening = $state<"clip_hotkey" | "session_hotkey">();
  const bufferMegabytes = $derived(Math.round((s.buffer_seconds * s.bitrate_kbps) / 8000));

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

{#snippet row(name: string, note: string, control: Snippet)}
  <div class="row">
    <div class="about">
      <p>{name}</p>
      {#if note}<p class="note muted">{note}</p>{/if}
    </div>
    {@render control()}
  </div>
{/snippet}

<h1 class="settle">Settings</h1>
{#if snap.status.restart_needed}
  <p class="later settle">Your changes start once this session ends and the recorder restarts.</p>
{/if}

<section class="settle" style:--i={1}>
  <h2>Clips</h2>
  <div>
    {#snippet length()}
      <Choice
        label="Clip length"
        value={s.buffer_seconds}
        options={[[15, "0:15"], [30, "0:30"], [60, "1:00"], [120, "2:00"], [300, "5:00"]]}
        other={(v) => duration(v * 1000)}
        onchange={(buffer_seconds) => set({ buffer_seconds })}
      />
    {/snippet}
    {@render row("Clip length", `Held in memory, about ${bufferMegabytes} MB`, length)}
    {#snippet launch()}
      <Switch
        label="Record as soon as openclip opens"
        checked={s.start_buffer_on_launch}
        onchange={(start_buffer_on_launch) => set({ start_buffer_on_launch })}
      />
    {/snippet}
    {@render row("Record as soon as openclip opens", "", launch)}
  </div>
</section>

<section class="settle" style:--i={2}>
  <h2>Hotkeys</h2>
  <div>
    {#if snap.wayland}
      <p class="wayland muted">
        Your desktop handles hotkeys itself. In its keyboard settings, add a shortcut that runs
        <code>openclip --save-clip</code> and one that runs <code>openclip --toggle-session</code>.
      </p>
    {:else}
      {#each [["Save clip", "clip_hotkey"], ["Start or end a session", "session_hotkey"]] as const as [name, key]}
        {#snippet button()}
          <button
            class={["button keys", { listening: listening === key }]}
            aria-label={`Change the hotkey for ${name.toLowerCase()}`}
            onclick={() => (listening === key ? stopListening() : listen(key))}
          >
            {#if listening === key}Press a key{:else if s[key]}<Keys keys={s[key]} />{:else}None{/if}
          </button>
        {/snippet}
        {@render row(name, listening === key ? "Esc to leave it as it was" : "", button)}
      {/each}
    {/if}
  </div>
</section>

<section class="settle" style:--i={3}>
  <h2>Picture</h2>
  <div>
    {#if snap.windows}
      {#snippet what()}
        <Choice
          label="What to record"
          value={s.capture}
          options={[["game", "Fullscreen game"], ["screen", "Whole screen"]]}
          onchange={(capture) => set({ capture })}
        />
      {/snippet}
      {@render row("What to record", "", what)}
    {/if}
    {#snippet height()}
      <Choice
        label="Resolution"
        value={s.output_height}
        options={[[720, "720p"], [1080, "1080p"], [1440, "1440p"], [null, "Same as screen"]]}
        other={(v) => `${v}p`}
        onchange={(output_height) => set({ output_height })}
      />
    {/snippet}
    {@render row("Resolution", "", height)}
    {#snippet fps()}
      <Choice
        label="Frame rate"
        value={s.fps}
        options={[[30, "30"], [60, "60"], [120, "120"]]}
        onchange={(fps) => set({ fps })}
      />
    {/snippet}
    {@render row("Frames per second", "", fps)}
    {#snippet quality()}
      <Choice
        label="Quality"
        value={s.bitrate_kbps}
        options={[[10_000, "10"], [20_000, "20"], [40_000, "40"], [80_000, "80"]]}
        other={(v) => String(v / 1000)}
        onchange={(bitrate_kbps) => set({ bitrate_kbps })}
      />
    {/snippet}
    {@render row(
      "Quality, in megabits per second",
      `An hour of play takes ${((s.bitrate_kbps * 3600) / 8e6).toFixed(1)} GB`,
      quality,
    )}
  </div>
</section>

<section class="settle" style:--i={4}>
  <h2>Sound</h2>
  <div>
    {#snippet game()}
      <Switch
        label="Game sound"
        checked={s.game_audio}
        onchange={(game_audio) => set({ game_audio })}
      />
    {/snippet}
    {@render row("Game sound", "Everything the computer plays, voice chat included", game)}
    {#snippet mic()}
      <Switch
        label="Microphone"
        checked={s.microphone}
        onchange={(microphone) => set({ microphone })}
      />
    {/snippet}
    {@render row("Microphone", "", mic)}
  </div>
</section>

<section class="settle" style:--i={5}>
  <h2>Storage</h2>
  <div>
    {#snippet folder()}
      <button class="button" onclick={chooseFolder}>Change folder</button>
    {/snippet}
    {@render row("Recordings folder", snap.recordings_dir, folder)}
    {#snippet limit()}
      <Choice
        label="Space to use"
        value={s.storage_limit_gb}
        options={[[10, "10"], [25, "25"], [50, "50"], [100, "100"], [250, "250"], [0, "No limit"]]}
        onchange={(storage_limit_gb) => set({ storage_limit_gb })}
      />
    {/snippet}
    {@render row(
      "Space to use, in gigabytes",
      "Past this, the oldest recordings are deleted. Favorites stay.",
      limit,
    )}
  </div>
</section>

{#if snap.status.encoder}
  <p class="mono muted encoder">Encoder {snap.status.encoder}</p>
{/if}

<style>
  h1 {
    margin-bottom: 32px;
    font-size: 30px;
    line-height: 1.2;
  }
  .later {
    max-width: 640px;
    margin-bottom: 24px;
    padding: 12px 16px;
    background: var(--amber-tint);
    border-radius: 12px;
  }
  section {
    display: grid;
    grid-template-columns: 104px minmax(0, 680px);
    gap: 24px;
    margin-bottom: 40px;
  }
  h2 {
    padding-top: 10px;
    font-size: 17px;
    line-height: 1.4;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 24px;
    min-height: 56px;
    padding: 8px 0;
  }
  .row + :global(.row) {
    border-top: 1px solid var(--hairline);
  }
  .about {
    flex: 1 1 200px;
    min-width: 0;
  }
  .about > p:first-child {
    font-weight: 550;
  }
  .note {
    font-size: 13px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  .keys {
    min-width: 96px;
  }
  .keys.listening {
    background: var(--amber-tint);
    border-color: var(--hairline-warm);
    color: var(--amber);
  }
  .wayland {
    max-width: 60ch;
    padding-top: 10px;
  }
  code {
    padding: 1px 6px;
    background: var(--raised);
    border-radius: 5px;
    color: var(--text);
    font: 12px var(--mono);
    user-select: text;
  }
  .encoder {
    margin-left: 128px;
  }
  @media (max-width: 960px) {
    section {
      grid-template-columns: minmax(0, 1fr);
      gap: 4px;
    }
    .encoder {
      margin-left: 0;
    }
  }
</style>
