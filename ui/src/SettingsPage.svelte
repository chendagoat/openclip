<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import type { Snippet } from "svelte";
  import { api, type Settings, type Snapshot } from "./api";
  import { effects, wouldDelete } from "./effects";
  import { duration, hotkey, size } from "./format";
  import Choice from "./Choice.svelte";
  import Confirm from "./Confirm.svelte";
  import Keys from "./Keys.svelte";
  import Switch from "./Switch.svelte";

  interface Props {
    snap: Snapshot;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    onreplay: () => void;
  }
  let { snap, attempt, onreplay }: Props = $props();
  const s = $derived(snap.settings);
  let listening = $state<"clip_hotkey" | "session_hotkey">();
  const effect = $derived(effects(s, snap.total_bytes));
  let smallerLimit = $state<number>();
  const doomed = $derived(
    smallerLimit === undefined ? [] : wouldDelete(snap.recordings, smallerLimit),
  );

  const set = (change: Partial<Settings>) =>
    attempt(() => api.updateSettings({ ...$state.snapshot(s), ...change }));

  async function chooseFolder() {
    const folder = await open({ directory: true, defaultPath: snap.recordings_dir });
    if (folder) set({ recordings_dir: folder });
  }

  let checking = $state(false);
  /** Someone asked, and there was nothing newer. */
  let looked = $state(false);
  async function checkNow() {
    checking = true;
    await attempt(async () => (looked = !(await api.checkForUpdate())));
    checking = false;
  }

  async function setLimit(storage_limit_gb: number) {
    smallerLimit = undefined;
    if (wouldDelete(snap.recordings, storage_limit_gb).length) smallerLimit = storage_limit_gb;
    else await set({ storage_limit_gb });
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
    if (e.key === "Escape") smallerLimit = undefined;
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

{#snippet row(name: string, effect: string, control: Snippet)}
  <div class="row">
    <p class="what">{name}</p>
    <div>
      {@render control()}
      {#key effect}<p class="effect muted">{effect}</p>{/key}
    </div>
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
    {@render row("Clip length", effect.length, length)}
    {#snippet launch()}
      <Switch
        label="Record as soon as openclip opens"
        checked={s.start_buffer_on_launch}
        onchange={(start_buffer_on_launch) => set({ start_buffer_on_launch })}
      />
    {/snippet}
    {@render row("Recorder on at start", effect.launch, launch)}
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
      {#each [["Save clip", "clip_hotkey", effect.clipKey], ["Record session", "session_hotkey", effect.sessionKey]] as const as [name, key, does]}
        {#snippet button()}
          <button
            class={["button keys", { listening: listening === key }]}
            aria-label={`Change the hotkey for ${name.toLowerCase()}`}
            onclick={() => (listening === key ? stopListening() : listen(key))}
          >
            {#if listening === key}Press a key{:else if s[key]}<Keys keys={s[key]} />{:else}None{/if}
          </button>
        {/snippet}
        {@render row(name, listening === key ? "Hold Ctrl, Alt or Shift for a combination. Esc leaves it as it was." : does, button)}
      {/each}
    {/if}
  </div>
</section>

<section class="settle" style:--i={3}>
  <h2>Picture</h2>
  <div>
    {#if snap.windows}
      {#snippet what()}
        <span class="spot" data-tour="capture">
          <Choice
            label="What to record"
            value={s.capture}
            options={[["game", "Fullscreen game"], ["screen", "Whole screen"]]}
            onchange={(capture) => set({ capture })}
          />
        </span>
      {/snippet}
      {@render row("What to record", effect.capture, what)}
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
    {@render row("Resolution", effect.height, height)}
    {#snippet fps()}
      <Choice
        label="Frame rate"
        value={s.fps}
        options={[[30, "30"], [60, "60"], [120, "120"]]}
        onchange={(fps) => set({ fps })}
      />
    {/snippet}
    {@render row("Frames per second", effect.fps, fps)}
    {#snippet quality()}
      <Choice
        label="Quality"
        value={s.bitrate_kbps}
        options={[[10_000, "10"], [20_000, "20"], [40_000, "40"], [80_000, "80"]]}
        other={(v) => String(v / 1000)}
        onchange={(bitrate_kbps) => set({ bitrate_kbps })}
      />
    {/snippet}
    {@render row("Quality, in megabits", effect.quality, quality)}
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
    {@render row("Game sound", effect.game, game)}
    {#snippet mic()}
      <Switch
        label="Microphone"
        checked={s.microphone}
        onchange={(microphone) => set({ microphone })}
      />
    {/snippet}
    {@render row("Microphone", effect.mic, mic)}
  </div>
</section>

<section class="settle" style:--i={5}>
  <h2>Storage</h2>
  <div>
    {#snippet folder()}
      <button class="button folder" onclick={chooseFolder} title="Choose another folder">
        <span class="mono">{snap.recordings_dir}</span>
        <span class="change">Change</span>
      </button>
    {/snippet}
    {@render row(
      "Recordings folder",
      "New recordings go here. Ones you already have stay where they are.",
      folder,
    )}
    {#snippet limit()}
      <Choice
        label="Space to use"
        value={smallerLimit ?? s.storage_limit_gb}
        options={[[10, "10"], [25, "25"], [50, "50"], [100, "100"], [250, "250"], [0, "No limit"]]}
        onchange={setLimit}
      />
      {#if smallerLimit !== undefined && doomed.length}
        <div class="ask">
          <Confirm
            question={`Make room by deleting ${doomed.length === 1 ? "a recording" : `${doomed.length} recordings`}?`}
            effect={`${smallerLimit} GB is less than you've kept. Your oldest ${doomed.length === 1 ? "recording" : "recordings"} that aren't favorites would go now, ${size(doomed.reduce((sum, r) => sum + r.size_bytes, 0))} in all, and can't be brought back.`}
            keep={s.storage_limit_gb ? `Stay at ${s.storage_limit_gb} GB` : "Keep everything"}
            go={`Delete and use ${smallerLimit} GB`}
            onkeep={() => (smallerLimit = undefined)}
            ongo={async () => {
              await set({ storage_limit_gb: smallerLimit! });
              smallerLimit = undefined;
            }}
          />
        </div>
      {/if}
    {/snippet}
    {@render row("Space to use, in gigabytes", doomed.length ? "" : effect.limit, limit)}
  </div>
</section>

<section class="settle" style:--i={6}>
  <h2>openclip</h2>
  <div>
    {#snippet updates()}
      <div class="updates">
        <Switch
          label="Check for updates"
          checked={s.check_updates}
          onchange={(check_updates) => set({ check_updates })}
        />
        {#if snap.update}
          <button class="button" onclick={() => attempt(api.openUpdate)}>
            Get {snap.update.version}
          </button>
        {:else}
          <button class="button quiet" disabled={checking} onclick={checkNow}>
            {checking ? "Checking" : "Check now"}
          </button>
        {/if}
      </div>
    {/snippet}
    {@render row(
      "Check for updates",
      looked ? `You have ${snap.version}, the newest version.` : effect.updates,
      updates,
    )}
    {#snippet tour()}
      <button class="button" onclick={onreplay}>Replay tour</button>
    {/snippet}
    {@render row("Tour", "Points out each button again, one at a time.", tour)}
  </div>
</section>

{#if snap.status.encoder}
  <p class="mono muted encoder">Encoder {snap.status.encoder}</p>
{/if}
<p class="mono muted encoder">Version {snap.version}</p>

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
    grid-template-columns: 104px minmax(0, 720px);
    gap: 24px;
    margin-bottom: 40px;
  }
  h2 {
    padding-top: 10px;
    font-size: 17px;
    line-height: 1.4;
  }
  .row {
    display: grid;
    grid-template-columns: 176px minmax(0, 1fr);
    gap: 8px 24px;
    padding: 16px 0;
  }
  section > div > :global(.row:first-child) {
    padding-top: 8px;
  }
  .row + :global(.row) {
    border-top: 1px solid var(--hairline);
  }
  .what {
    padding-top: 4px;
    font-weight: 550;
  }
  .effect {
    max-width: 58ch;
    margin-top: 6px;
    font-size: 13px;
    line-height: 1.5;
    animation: settle-in 420ms var(--settle);
  }
  .updates {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 40px;
  }
  .spot {
    display: inline-block;
  }
  .ask {
    max-width: 440px;
    margin-top: 12px;
  }
  .folder {
    max-width: 100%;
    gap: 16px;
  }
  .folder .mono {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .change {
    color: var(--amber);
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
    .row {
      grid-template-columns: minmax(0, 1fr);
    }
    .encoder {
      margin-left: 0;
    }
  }
</style>
