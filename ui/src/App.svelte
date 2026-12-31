<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { api, type Recording, type Snapshot } from "./api";
  import { hotkeyLabel, size } from "./format";
  import Card from "./Card.svelte";
  import Player from "./Player.svelte";
  import SettingsPage from "./SettingsPage.svelte";

  type Filter = "all" | "clip" | "session" | "favorite";
  const filters: [Filter, string][] = [
    ["all", "All"],
    ["clip", "Clips"],
    ["session", "Sessions"],
    ["favorite", "Favorites"],
  ];

  let snap = $state<Snapshot>();
  let page = $state<"library" | "settings">("library");
  let filter = $state<Filter>("all");
  let openId = $state<number>();
  let busy = $state(false);
  let toast = $state<{ text: string; bad: boolean }>();
  let toastTimer: ReturnType<typeof setTimeout>;

  const shown = $derived(
    (snap?.recordings ?? []).filter(
      (r) => filter === "all" || (filter === "favorite" ? r.favorite : r.kind === filter),
    ),
  );
  const open = $derived(snap?.recordings.find((r) => r.id === openId));
  const status = $derived.by(() => {
    if (!snap) return "";
    if (snap.problems.engine) return "Recorder not working";
    if (!snap.status.ready) return "Starting…";
    if (snap.status.session) return "Recording session";
    if (!snap.status.buffering) return "Recorder off";
    return `Keeping the last ${snap.settings.buffer_seconds} seconds`;
  });

  async function refresh() {
    snap = await api.snapshot();
  }

  function say(text: string, bad = false) {
    clearTimeout(toastTimer);
    toast = { text, bad };
    toastTimer = setTimeout(() => (toast = undefined), bad ? 8000 : 3000);
  }

  /** Runs a request, says why if it fails, and reports whether it worked. */
  async function attempt(request: () => Promise<unknown>): Promise<boolean> {
    busy = true;
    try {
      await request();
      return true;
    } catch (e) {
      say(`That didn't work: ${e}`, true);
      return false;
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    refresh();
    const stops = [
      listen("changed", refresh),
      listen<Recording>("saved", (e) =>
        say(e.payload.kind === "clip" ? "Clip saved" : "Session saved"),
      ),
      listen<string>("failed", (e) => say(`That didn't work: ${e.payload}`, true)),
    ];
    return () => stops.forEach((stop) => stop.then((f) => f()));
  });
</script>

{#if snap}
  <header>
    <h1>openclip</h1>
    <nav>
      <button class={["tab", { active: page === "library" }]} onclick={() => (page = "library")}>
        Library
      </button>
      <button class={["tab", { active: page === "settings" }]} onclick={() => (page = "settings")}>
        Settings
      </button>
    </nav>
    <span class="status" role="status">
      <i
        class={{
          on: snap.status.buffering,
          red: snap.status.session || snap.problems.engine,
        }}
      ></i>
      {status}
    </span>
    <button disabled={busy || !snap.status.ready} onclick={() => attempt(api.toggleRecorder)}>
      {snap.status.buffering ? "Turn off" : "Turn on"}
    </button>
    <button
      class={{ recording: snap.status.session }}
      disabled={busy || !snap.status.ready}
      onclick={() => attempt(api.toggleSession)}
    >
      {snap.status.session ? "Stop session" : "Record session"}
    </button>
    <button
      class="primary"
      disabled={busy || !snap.status.buffering}
      onclick={() => attempt(api.saveClip)}
    >
      Save clip
    </button>
  </header>

  {#if snap.problems.engine}
    <p class="banner">openclip can't record: {snap.problems.engine}</p>
  {/if}
  {#if snap.problems.hotkeys.length}
    <p class="banner">
      Another program is using {snap.problems.hotkeys.map(hotkeyLabel).join(" and ")}. Pick a
      different hotkey in Settings.
    </p>
  {/if}
  {#if !snap.has_ffmpeg}
    <p class="banner">Trimming and thumbnails need ffmpeg, which isn't installed.</p>
  {/if}

  <main>
    {#if page === "settings"}
      <SettingsPage {snap} {attempt} />
    {:else}
      <div class="bar">
        {#each filters as [id, label]}
          <button class={["chip", { active: filter === id }]} onclick={() => (filter = id)}>
            {label}
          </button>
        {/each}
        <span class="dim used">
          {size(snap.total_bytes)} used{snap.settings.storage_limit_gb
            ? ` of ${snap.settings.storage_limit_gb} GB`
            : ""}
        </span>
      </div>
      {#if shown.length}
        <div class="grid">
          {#each shown as recording (recording.id)}
            <Card
              {recording}
              mediaUrl={snap.media_url}
              onopen={() => (openId = recording.id)}
              onfavorite={() =>
                attempt(() => api.setFavorite(recording.id, !recording.favorite))}
            />
          {/each}
        </div>
      {:else if snap.recordings.length}
        <p class="empty dim">Nothing here yet.</p>
      {:else}
        <div class="empty">
          <h2>No clips yet</h2>
          <p class="dim">
            {#if snap.wayland}
              Play something, then press Save clip. Settings explains how to add a hotkey.
            {:else}
              Play something, then press {hotkeyLabel(snap.settings.clip_hotkey) || "Save clip"} to
              save the last {snap.settings.buffer_seconds} seconds.
            {/if}
          </p>
        </div>
      {/if}
    {/if}
  </main>

  {#if open}
    {#key open.id}
      <Player
        recording={open}
        mediaUrl={snap.media_url}
        canTrim={snap.has_ffmpeg}
        {attempt}
        onsaved={(clip) => {
          say("Trimmed clip saved");
          openId = clip.id;
        }}
        onclose={() => (openId = undefined)}
      />
    {/key}
  {/if}
{/if}

{#if toast}
  {#key toast}
    <!-- A popover, so it shows above the open player. -->
    <div
      class={["toast", { bad: toast.bad }]}
      role="alert"
      popover="manual"
      {@attach (el) => el.showPopover()}
    >
      {toast.text}
    </div>
  {/key}
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 20px;
    background: var(--panel);
    border-bottom: 1px solid var(--line);
  }
  h1 { font-size: 17px; }
  nav { display: flex; gap: 4px; margin: 0 auto 0 12px; }
  .tab, .chip { background: none; border-color: transparent; color: var(--dim); }
  .tab.active, .chip.active { background: var(--raised); color: var(--text); }
  .status { display: flex; align-items: center; gap: 8px; margin-right: 6px; }
  .status i { width: 9px; height: 9px; border-radius: 50%; background: var(--dim); }
  .status i.on { background: var(--green); }
  .status i.red { background: var(--red); }
  .banner {
    padding: 10px 20px;
    background: #33291a;
    color: var(--yellow);
    border-bottom: 1px solid var(--line);
    user-select: text;
  }
  main { padding: 16px 20px 40px; }
  .bar { display: flex; align-items: center; gap: 4px; margin-bottom: 14px; }
  .used { margin-left: auto; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 16px; }
  .empty { text-align: center; padding: 90px 20px; }
  .empty h2 { margin-bottom: 6px; }
  .toast {
    position: fixed;
    inset: auto auto 22px 50%;
    transform: translateX(-50%);
    max-width: 80vw;
    margin: 0;
    color: var(--text);
    padding: 10px 18px;
    background: var(--raised);
    border: 1px solid var(--green);
    border-radius: 10px;
  }
  .toast.bad { border-color: var(--red); }
  :global(#app) { overflow-y: auto; }
</style>
