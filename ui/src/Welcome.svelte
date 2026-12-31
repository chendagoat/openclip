<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, type Settings, type Snapshot } from "./api";
  import { spoken } from "./effects";
  import Choice from "./Choice.svelte";
  import Keys from "./Keys.svelte";

  interface Props {
    snap: Snapshot;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
  }
  let { snap, attempt }: Props = $props();
  const s = $derived(snap.settings);
  let busy = $state(false);

  const set = (change: Partial<Settings>) =>
    api.updateSettings({ ...$state.snapshot(s), ...change });

  async function chooseFolder() {
    const folder = await open({ directory: true, defaultPath: snap.recordings_dir });
    if (folder) attempt(() => set({ recordings_dir: folder }));
  }

  async function begin() {
    busy = true;
    await attempt(async () => {
      if (!snap.status.buffering) await api.toggleRecorder();
      await set({ welcomed: true, start_buffer_on_launch: true });
    });
    busy = false;
  }

  // Leaves the recorder off next time too, since nobody has asked for it yet.
  const lookAround = () => attempt(() => set({ welcomed: true, start_buffer_on_launch: false }));
</script>

<main>
  <div class="page">
    <header class="settle">
      <p class="name">openclip</p>
      <h1>Nothing is recording yet.</h1>
      <p class="lead">
        Once you start it, openclip holds the last {spoken(s.buffer_seconds).replace(/^1 /, "")} of play
        in memory. They're only written to disk when you save a clip. No account, and nothing is uploaded.
      </p>
    </header>

    <dl class="settle" style:--i={1}>
      {#if snap.windows}
        <div>
          <dt>It records</dt>
          <dd>
            <Choice
              label="What to record"
              value={s.capture}
              options={[["game", "Fullscreen game"], ["screen", "Whole screen"]]}
              onchange={(capture) => attempt(() => set({ capture }))}
            />
            <p class="muted">
              {s.capture === "game"
                ? "Only the game you're playing fullscreen. Your desktop and other windows stay out of it."
                : "Everything on your main screen, messages and notifications included."}
            </p>
          </dd>
        </div>
      {/if}
      <div>
        <dt>Clips go to</dt>
        <dd>
          <button class="button folder" onclick={chooseFolder} title="Choose another folder">
            <span class="mono">{snap.recordings_dir}</span>
            <span class="change">Change</span>
          </button>
          <p class="muted">
            Updating or uninstalling openclip never touches this folder.
            {#if s.storage_limit_gb}
              Past {s.storage_limit_gb} GB, the oldest recordings make room for new ones. Favorites stay.
            {/if}
          </p>
        </dd>
      </div>
      <div>
        <dt>To save one</dt>
        <dd>
          {#if snap.wayland}
            <p>Press Save clip in openclip. Settings explains how to add a hotkey on your desktop.</p>
          {:else if snap.problems.hotkeys.includes(s.clip_hotkey)}
            <p>
              <Keys keys={s.clip_hotkey} /> is taken by another program. You can pick a different key in
              Settings.
            </p>
          {:else}
            <p>Press <Keys keys={s.clip_hotkey} /> while you play. You can change the key in Settings.</p>
          {/if}
        </dd>
      </div>
    </dl>

    <div class="go settle" style:--i={2}>
      <button class="button main" disabled={!snap.status.ready || busy} onclick={begin}>
        {snap.status.ready || snap.problems.engine ? "Start the recorder" : "Getting ready"}
      </button>
      <button class="button quiet" disabled={busy} onclick={lookAround}>Look around first</button>
    </div>
    <p class="muted small settle" style:--i={3}>
      {#if snap.problems.engine}
        openclip can't record: {snap.problems.engine}
      {:else}
        After this, the recorder starts whenever you open openclip, and closing the window leaves it
        running in the tray. Both the switch and the tray menu turn it off.
      {/if}
    </p>
  </div>
</main>

<style>
  main {
    height: 100%;
    overflow-y: auto;
    padding: 48px 40px 48px clamp(40px, 14vw, 176px);
  }
  .page {
    max-width: 680px;
  }
  .name {
    margin-bottom: 32px;
    color: var(--amber);
    font: 500 24px/1.2 var(--serif);
    letter-spacing: -0.02em;
  }
  h1 {
    margin-bottom: 12px;
    font-size: 38px;
    line-height: 1.15;
  }
  .lead {
    max-width: 58ch;
    font-size: 16px;
  }
  dl {
    margin: 32px 0;
    border-block: 1px solid var(--hairline);
  }
  dl > div {
    display: grid;
    grid-template-columns: 112px minmax(0, 1fr);
    gap: 8px 24px;
    padding: 16px 0;
  }
  dl > div + div {
    border-top: 1px solid var(--hairline);
  }
  dt {
    padding-top: 2px;
    font: 450 17px/1.5 var(--serif);
  }
  dd {
    margin: 0;
  }
  dd .muted {
    margin-top: 8px;
    font-size: 13px;
    line-height: 1.5;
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
  .go {
    display: flex;
    gap: 8px;
  }
  .go .main {
    min-height: 48px;
    padding: 0 24px;
    font-size: 15px;
  }
  .go .quiet {
    min-height: 48px;
  }
  .small {
    max-width: 58ch;
    margin-top: 16px;
    font-size: 13px;
  }
</style>
