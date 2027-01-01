<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { onDestroy } from "svelte";
  import { api, type Microphone, type Moved, type Settings, type Snapshot } from "./api";
  import { effects, folderEffect, lighter, movedMessage } from "./effects";
  import { duration, hotkey } from "./format";
  import { highlighted } from "./games";
  import Choice from "./Choice.svelte";
  import Keys from "./Keys.svelte";
  import Limit from "./Limit.svelte";
  import Menu from "./Menu.svelte";
  import Row from "./Row.svelte";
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
  const light = $derived(lighter(s));
  const does = $derived(effects(s, snap.total_bytes, highlighted(snap)));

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

  function listen(which: "clip_hotkey" | "session_hotkey") {
    listening = which;
    api.pauseHotkeys();
  }

  function stopListening() {
    if (!listening) return;
    listening = undefined;
    api.resumeHotkeys();
  }

  // The hotkeys must work again, however the page is left.
  onDestroy(stopListening);

  function onkeydown(e: KeyboardEvent) {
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

<h1 class="settle">Settings</h1>
{#if snap.status.restart_needed}
  <p class="later settle">Your changes start once this session ends.</p>
{/if}

<section class="group settle" style:--i={1}>
  <h2>Clips</h2>
  <div>
    <Row name="Clip length" effect={does.length}>
      <Choice
        label="Clip length"
        value={s.buffer_seconds}
        options={[[15, "0:15"], [30, "0:30"], [60, "1:00"], [120, "2:00"], [300, "5:00"]]}
        other={(v) => duration(v * 1000)}
        onchange={(buffer_seconds) => set({ buffer_seconds })}
      />
    </Row>
    <Row name="Recorder on at start" effect={does.launch}>
      <Switch
        label="Record as soon as openclip opens"
        checked={s.start_buffer_on_launch}
        onchange={(start_buffer_on_launch) => set({ start_buffer_on_launch })}
      />
    </Row>
  </div>
</section>

<section class="group settle" style:--i={2}>
  <h2>Hotkeys</h2>
  <div>
    {#if snap.wayland}
      <p class="wayland muted">
        Your desktop handles hotkeys itself. In its keyboard settings, add a shortcut that runs
        <code>openclip --save-clip</code> and one that runs <code>openclip --toggle-session</code>.
      </p>
    {:else}
      {#each [["Save clip", "clip_hotkey", does.clipKey], ["Record session", "session_hotkey", does.sessionKey]] as const as [name, key, result]}
        <Row
          {name}
          effect={listening === key ? "Hold Ctrl, Alt or Shift for a combination. Esc leaves it as it was." : result}
        >
          <button
            class={["button keys", { listening: listening === key }]}
            aria-label={`Change the hotkey for ${name.toLowerCase()}`}
            onclick={() => (listening === key ? stopListening() : listen(key))}
          >
            {#if listening === key}Press a key{:else if s[key]}<Keys keys={s[key]} />{:else}None{/if}
          </button>
        </Row>
      {/each}
    {/if}
  </div>
</section>

<section class="group settle" style:--i={3}>
  <h2>Picture</h2>
  <div>
    {#if snap.windows}
      <Row name="What to record" effect={does.capture}>
        <span class="spot" data-tour="capture">
          <Choice
            label="What to record"
            value={s.capture}
            options={[["game", "Fullscreen game"], ["screen", "Whole screen"]]}
            onchange={(capture) => set({ capture })}
          />
        </span>
      </Row>
    {/if}
    <Row name="On a slower PC" effect={light ? "Records in 720p at 30 frames per second, for a fraction of the work, memory and space." : "openclip records as lightly as it can. Raise anything below if your PC has room to spare."}>
      <button class="button" disabled={!light} onclick={() => light && set(light)}>
        {light ? "Record lighter" : "Recording lighter"}
      </button>
    </Row>
    <Row name="Resolution" effect={does.height}>
      <Choice
        label="Resolution"
        value={s.output_height}
        options={[[720, "720p"], [1080, "1080p"], [1440, "1440p"], [null, "Same as screen"]]}
        other={(v) => `${v}p`}
        onchange={(output_height) => set({ output_height })}
      />
    </Row>
    <Row name="Frames per second" effect={does.fps}>
      <Choice
        label="Frame rate"
        value={s.fps}
        options={[[30, "30"], [60, "60"], [120, "120"]]}
        onchange={(fps) => set({ fps })}
      />
    </Row>
    <Row name="Quality, in megabits" effect={does.quality}>
      <Choice
        label="Quality"
        value={s.bitrate_kbps}
        options={[[10_000, "10"], [20_000, "20"], [40_000, "40"], [80_000, "80"]]}
        other={(v) => String(v / 1000)}
        onchange={(bitrate_kbps) => set({ bitrate_kbps })}
      />
    </Row>
  </div>
</section>

<section class="group settle" style:--i={4}>
  <h2>Sound</h2>
  <div>
    <Row name="Game sound" effect={does.game}>
      <Switch
        label="Game sound"
        checked={s.game_audio}
        onchange={(game_audio) => set({ game_audio })}
      />
    </Row>
    {#if snap.windows && s.game_audio && s.capture === "game"}
      <Row
        name="Whose sound"
        effect={s.only_game_audio
          ? "Turn this back to Everything if you want your friends' voices in clips."
          : "Choose Only the game to leave out music and voice chat."}
      >
        <Choice
          label="Whose sound"
          value={s.only_game_audio}
          options={[[false, "Everything"], [true, "Only the game"]]}
          onchange={(only_game_audio) => set({ only_game_audio })}
        />
      </Row>
    {/if}
    <Row
      name="Microphone"
      effect={unplugged
        ? `${s.microphone_device!.name} isn't plugged in. Your voice is missing until it is.`
        : does.mic}
    >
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
    </Row>
  </div>
</section>

<section class="group settle" style:--i={5}>
  <h2>Storage</h2>
  <div>
    <Row
      name="Recordings folder"
      effect={snap.moving === null
        ? folderEffect(snap.elsewhere)
        : "You can keep playing. Each one stays where it was until it's safe in the new folder."}
    >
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
        {#if snap.moving === null && (snap.recordings.length || snap.undecided.count)}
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
    </Row>
    <Row name="Space to use, in gigabytes" effect={does.limit}>
      <Limit
        label="Space to use"
        value={s.storage_limit_gb}
        options={[10, 25, 50, 100, 250, 0]}
        {attempt}
        onset={(storage_limit_gb) => set({ storage_limit_gb })}
      />
    </Row>
  </div>
</section>

<section class="group settle" style:--i={6}>
  <h2>openclip</h2>
  <div>
    <Row
      name="Check for updates"
      effect={looked ? `You have ${snap.version}, the newest version.` : does.updates}
    >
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
    </Row>
    {#if snap.discord}
      <Row name="Show on Discord" effect={does.discord}>
        <Switch
          label="Show on Discord"
          checked={s.discord_presence}
          onchange={(discord_presence) => set({ discord_presence })}
        />
      </Row>
    {/if}
    <Row name="Tour" effect="Points out each button again, one at a time.">
      <button class="button" onclick={onreplay}>Replay tour</button>
    </Row>
  </div>
</section>

{#if snap.status.encoder}
  <p class="mono muted encoder">Encoder {snap.status.encoder}</p>
  {#if snap.status.encoder === "obs_x264"}
    <p class="muted encoder">
      Your processor does the recording, which games need too. Record lighter, under Picture, takes the
      least of it. If your graphics card can record, a
      newer driver may bring that back.
    </p>
  {/if}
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
    .encoder {
      margin-left: 0;
    }
  }
</style>
