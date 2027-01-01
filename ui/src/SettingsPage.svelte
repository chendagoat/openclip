<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import type { Snippet } from "svelte";
  import { api, type Microphone, type Moved, type Settings, type Snapshot } from "./api";
  import { effects, folderEffect, movedMessage, wouldDelete } from "./effects";
  import { duration, hotkey, size } from "./format";
  import Choice from "./Choice.svelte";
  import Confirm from "./Confirm.svelte";
  import Keys from "./Keys.svelte";
  import Menu from "./Menu.svelte";
  import Strip from "./Strip.svelte";
  import Switch from "./Switch.svelte";

  interface Props {
    snap: Snapshot;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    say: (message: { text: string; note?: string; bad?: boolean }) => void;
    onreplay: () => void;
  }
  let { snap, attempt, say, onreplay }: Props = $props();
  const s = $derived(snap.settings);
  let listening = $state<"clip_hotkey" | "session_hotkey">();
  const does = $derived(effects(s, snap.total_bytes));
  let smallerLimit = $state<number>();
  const doomed = $derived(
    smallerLimit === undefined ? [] : wouldDelete(snap.recordings, smallerLimit),
  );

  const set = (change: Partial<Settings>) => attempt(() => api.changeSettings(change));

  let choosing = $state(false);
  async function askFolder(title: string) {
    choosing = true;
    try {
      return await open({ directory: true, defaultPath: snap.recordings_dir, title });
    } finally {
      choosing = false;
    }
  }

  async function chooseFolder() {
    const folder = await askFolder("Save new recordings in");
    if (folder) set({ recordings_dir: folder });
  }

  /** Asks for a folder and takes every recording there. */
  async function moveVideos() {
    const folder = await askFolder("Move your videos to");
    if (folder) moveTo(folder);
  }

  async function moveTo(folder: string) {
    let result: Moved | undefined;
    await attempt(async () => (result = await api.moveRecordings(folder)));
    if (result) say(movedMessage(result));
  }

  let microphones = $state<Microphone[]>();
  let picking = $state<{ x: number; y: number }>();
  let picked = 0;
  const ready = $derived(snap.status.ready);
  $effect(() => {
    // They can only be listed once the recorder has loaded.
    if (ready) api.microphones().then((all) => (microphones = all), () => {});
  });
  const unplugged = $derived(
    s.microphone &&
      s.microphone_device &&
      microphones &&
      !microphones.some((m) => m.id === s.microphone_device!.id),
  );
  /** The one that was chosen stays in the list while it's unplugged. */
  const pickable = $derived([
    null,
    ...(microphones ?? []),
    ...(s.microphone_device && !microphones?.some((m) => m.id === s.microphone_device!.id)
      ? [s.microphone_device]
      : []),
  ]);

  async function pickMicrophone(button: HTMLElement) {
    // This click is also what just closed the list.
    if (Date.now() - picked < 250) return;
    if (!(await attempt(async () => (microphones = await api.microphones())))) return;
    const at = button.getBoundingClientRect();
    picking = { x: at.left, y: at.bottom + 6 };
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
    const other = which === "clip_hotkey" ? "session_hotkey" : "clip_hotkey";
    if (keys === s[other]) {
      const does = other === "clip_hotkey" ? "saves clips" : "records sessions";
      say({ text: "That key is in use", note: `It already ${does}. Press a different one.`, bad: true });
      return; // still listening
    }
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
  <p class="later settle">Your changes start once this session ends.</p>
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
    {@render row("Clip length", does.length, length)}
    {#snippet launch()}
      <Switch
        label="Record as soon as openclip opens"
        checked={s.start_buffer_on_launch}
        onchange={(start_buffer_on_launch) => set({ start_buffer_on_launch })}
      />
    {/snippet}
    {@render row("Recorder on at start", does.launch, launch)}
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
      {#each [["Save clip", "clip_hotkey", does.clipKey], ["Record session", "session_hotkey", does.sessionKey]] as const as [name, key, result]}
        {#snippet button()}
          <button
            class={["button keys", { listening: listening === key }]}
            aria-label={`Change the hotkey for ${name.toLowerCase()}`}
            onclick={() => (listening === key ? stopListening() : listen(key))}
          >
            {#if listening === key}Press a key{:else if s[key]}<Keys keys={s[key]} />{:else}None{/if}
          </button>
        {/snippet}
        {@render row(name, listening === key ? "Hold Ctrl, Alt or Shift for a combination. Esc leaves it as it was." : result, button)}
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
      {@render row("What to record", does.capture, what)}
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
    {@render row("Resolution", does.height, height)}
    {#snippet fps()}
      <Choice
        label="Frame rate"
        value={s.fps}
        options={[[30, "30"], [60, "60"], [120, "120"]]}
        onchange={(fps) => set({ fps })}
      />
    {/snippet}
    {@render row("Frames per second", does.fps, fps)}
    {#snippet quality()}
      <Choice
        label="Quality"
        value={s.bitrate_kbps}
        options={[[10_000, "10"], [20_000, "20"], [40_000, "40"], [80_000, "80"]]}
        other={(v) => String(v / 1000)}
        onchange={(bitrate_kbps) => set({ bitrate_kbps })}
      />
    {/snippet}
    {@render row("Quality, in megabits", does.quality, quality)}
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
    {@render row("Game sound", does.game, game)}
    {#snippet mic()}
      <div class="side">
        <Switch
          label="Microphone"
          checked={s.microphone}
          onchange={(microphone) => set({ microphone })}
        />
        <button
          class="button pick"
          aria-haspopup="menu"
          aria-label="Choose a microphone"
          title={s.microphone_device?.name}
          onclick={(e) => pickMicrophone(e.currentTarget)}
        >
          <span>{s.microphone_device?.name ?? "System default"}</span>
          <svg viewBox="0 0 10 6" width="10" height="6" aria-hidden="true">
            <path d="M1 1l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        </button>
      </div>
      {#if picking}
        <Menu
          label="Microphone"
          {...picking}
          items={pickable.map((m) => ({
            name: m?.name ?? "System default",
            checked: m?.id === s.microphone_device?.id,
            run: () => set({ microphone_device: m }),
          }))}
          onclose={() => {
            picking = undefined;
            picked = Date.now();
          }}
        />
      {/if}
    {/snippet}
    {@render row(
      "Microphone",
      unplugged
        ? `${s.microphone_device!.name} isn't plugged in. Your voice is missing until it is.`
        : does.mic,
      mic,
    )}
  </div>
</section>

<section class="settle" style:--i={5}>
  <h2>Storage</h2>
  <div>
    {#snippet folder()}
      <div class="where">
        <button
          class="button folder"
          disabled={choosing || snap.moving !== null}
          onclick={chooseFolder}
          title="Choose another folder"
        >
          <span class="mono">{snap.recordings_dir}</span>
          <span class="change">Change</span>
        </button>
        {#if snap.moving === null && snap.recordings.length}
          <button class="button" disabled={choosing} onclick={moveVideos}>Move videos</button>
        {/if}
        {#if snap.moving === null && snap.elsewhere}
          <button class="button" onclick={() => moveTo(snap.recordings_dir)}>
            Bring {snap.elsewhere === 1 ? "it" : "them"} here
          </button>
        {/if}
      </div>
      {#if snap.moving !== null}
        <div class="moving">
          <Strip label="Moving your videos" done={snap.moving} />
          <div class="line">
            <span class="muted">
              Moving your videos <span class="mono">{Math.round(snap.moving * 100)}%</span>
            </span>
            <button class="button quiet" onclick={() => api.cancelMove()}>Stop</button>
          </div>
        </div>
      {/if}
    {/snippet}
    {@render row(
      "Recordings folder",
      snap.moving === null
        ? folderEffect(snap.elsewhere)
        : "You can keep playing. Each one stays where it was until it's safe in the new folder.",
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
    {@render row("Space to use, in gigabytes", doomed.length ? "" : does.limit, limit)}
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
      looked ? `You have ${snap.version}, the newest version.` : does.updates,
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
  .side,
  .where {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .side {
    gap: 16px;
  }
  .where .folder {
    flex: 0 1 auto;
    min-width: 0;
  }
  .pick {
    max-width: min(360px, 100%);
  }
  .pick span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pick svg {
    flex: none;
    color: var(--muted);
  }
  .moving {
    max-width: 320px;
    margin-top: 8px;
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 13px;
  }
  .line .button {
    min-height: 32px;
    margin-right: -12px;
    padding: 0 12px;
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
