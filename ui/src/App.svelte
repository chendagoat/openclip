<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import { api, type Recording, type Snapshot } from "./api";
  import { byDay, displayTitle, duration, size } from "./format";
  import { discord, spoken } from "./effects";
  import Card from "./Card.svelte";
  import Confirm from "./Confirm.svelte";
  import Keys from "./Keys.svelte";
  import Menu, { type Item } from "./Menu.svelte";
  import Player from "./Player.svelte";
  import Recorder from "./Recorder.svelte";
  import SettingsPage from "./SettingsPage.svelte";
  import Tour from "./Tour.svelte";

  type Shelf = "all" | "clip" | "session" | "favorite";
  const shelves: { id: Shelf; name: string; empty: string }[] = [
    { id: "all", name: "Everything", empty: "" },
    { id: "clip", name: "Clips", empty: "No clips yet. Sessions you've recorded are under Sessions." },
    { id: "session", name: "Sessions", empty: "No sessions yet. Record one to keep a whole match." },
    {
      id: "favorite",
      name: "Favorites",
      empty: "Star a recording and it stays here, even when space runs low.",
    },
  ];

  let snap = $state<Snapshot>();
  let view = $state<Shelf | "settings">("all");
  let openId = $state<number>();
  let cuts = $state(0);
  let touring = $state(false);
  let main = $state<HTMLElement>();
  let copy = $state<{ id: number; done: number }>();
  let toast = $state<{
    text: string;
    note?: string;
    bad?: boolean;
    action?: { name: string; run: () => void };
  }>();
  /** The right-click menu of a recording. */
  let menu = $state.raw<{ id: number; x: number; y: number }>();
  let deleting = $state(false);
  let renamingId = $state<number>();
  let toastTimer: ReturnType<typeof setTimeout>;

  const on = (shelf: Shelf, r: Recording) =>
    shelf === "all" || (shelf === "favorite" ? r.favorite : r.kind === shelf);
  const recordings = $derived(snap?.recordings ?? []);
  const mediaUrl = $derived(snap?.media_url ?? "");
  const shelf = $derived(shelves.find((s) => s.id === view));
  const shown = $derived(
    shelf ? recordings.filter((r) => on(shelf.id, r)) : [],
  );
  const days = $derived(byDay(shown));
  const order = $derived(new Map(shown.map((r, i) => [r.id, i])));
  const open = $derived(recordings.find((r) => r.id === openId));
  const pointedAt = $derived(recordings.find((r) => r.id === menu?.id));
  const full = $derived(
    snap?.settings.storage_limit_gb
      ? Math.min(1, snap.total_bytes / (snap.settings.storage_limit_gb * 1e9))
      : 0,
  );

  function show(next: typeof view) {
    view = next;
    main?.scrollTo(0, 0);
  }

  let asked = 0;
  async function refresh() {
    const mine = ++asked;
    const next = await api.snapshot();
    if (mine === asked || !snap) snap = next; // a slow answer must not replace a newer one
  }

  function say(next: NonNullable<typeof toast>) {
    clearTimeout(toastTimer);
    toast = next;
    toastTimer = setTimeout(() => (toast = undefined), next.bad ? 9000 : 5000);
  }

  /** Runs a request, says why if it fails, and reports whether it worked. */
  async function attempt(request: () => Promise<unknown>): Promise<boolean> {
    try {
      await request();
      return true;
    } catch (e) {
      say({ text: "That didn't work", note: String(e), bad: true });
      return false;
    }
  }

  /** The tour opens by itself once, however it ends. */
  async function firstLaunch() {
    await refresh();
    if (!snap || snap.settings.toured) return;
    touring = true;
    attempt(() => api.changeSettings({ toured: true }));
  }

  async function copyForDiscord(id: number, start: number, end: number) {
    copy = { id, done: 0 };
    try {
      const made = await api.copyForDiscord(id, start, end);
      say({
        text: made.on_clipboard ? "Copied. Paste it in Discord." : "Ready for Discord",
        note: size(made.size_bytes),
        action: { name: "Show file", run: () => attempt(api.showDiscordCopy) },
      });
    } catch (e) {
      if (e !== "cancelled") say({ text: "That didn't work", note: String(e), bad: true });
    }
    copy = undefined;
  }

  function choices(r: Recording): Item[] {
    return [
      { name: "Watch", run: () => watch(r.id) },
      {
        name: r.favorite ? "Remove from favorites" : "Add to favorites",
        run: () => attempt(() => api.setFavorite(r.id, !r.favorite)),
      },
      { name: "Rename", run: () => (renamingId = r.id) },
      {
        name: "Copy for Discord",
        disabled:
          !snap?.has_ffmpeg || !!copy || !discord(r.duration_ms, r.size_bytes, false).fits,
        run: () => copyForDiscord(r.id, 0, r.duration_ms),
      },
      { name: "Show in folder", run: () => attempt(() => api.showRecording(r.id)) },
      { name: "Delete", apart: true, stay: true, run: () => (deleting = true) },
    ];
  }

  async function rename(r: Recording, title?: string) {
    if (renamingId !== r.id) return;
    renamingId = undefined;
    title = title?.trim();
    if (title && title !== displayTitle(r.title, new Date(r.created_at)))
      await attempt(() => api.rename(r.id, title));
  }

  function deleted(gone: Recording) {
    openId = undefined;
    say({ text: "Deleted", note: `${size(gone.size_bytes)} freed` });
  }

  function watch(id: number) {
    toast = undefined;
    openId = id;
  }

  onMount(() => {
    firstLaunch();
    const stops = [
      listen("changed", refresh),
      listen<Recording>("saved", ({ payload: r }) => {
        if (r.kind === "clip") cuts += 1;
        say({
          text: r.kind === "clip" ? "Clip saved" : "Session saved",
          note: `${duration(r.duration_ms)}, ${size(r.size_bytes)}`,
          action: openId === undefined ? { name: "Watch", run: () => watch(r.id) } : undefined,
        });
      }),
      listen<number>("shrinking", ({ payload: done }) => {
        if (copy) copy.done = done;
      }),
      listen<number>("moving", ({ payload: done }) => {
        if (snap?.moving != null) snap.moving = done;
      }),
      listen<boolean>("restarted", ({ payload: kept }) =>
        say({
          text: "Recording stopped by itself",
          note: `It's back on now.${kept ? " Your session up to then is saved." : ""}`,
          bad: true,
        }),
      ),
      listen<string>("failed", (e) =>
        say({ text: "That didn't work", note: e.payload, bad: true }),
      ),
    ];
    return () => stops.forEach((stop) => stop.then((f) => f()));
  });
</script>

<!-- The browser's own menu has nothing for anyone here, except where there is text to paste. -->
<svelte:window
  oncontextmenu={(e) => {
    if (!(e.target instanceof HTMLInputElement && e.target.type === "text")) e.preventDefault();
  }}
/>

{#if snap}
  <div class="app">
    <aside>
      <p class="name">openclip</p>
      <Recorder {snap} {cuts} {attempt} />
      <nav aria-label="Library">
        {#each shelves as { id, name }}
          <button data-tour={`shelf-${id}`} aria-current={view === id ? "page" : undefined} onclick={() => show(id)}>
            {name}
            <span class="mono">{recordings.filter((r) => on(id, r)).length}</span>
          </button>
        {/each}
        <button
          class="apart"
          data-tour="settings"
          aria-current={view === "settings" ? "page" : undefined}
          onclick={() => show("settings")}>Settings</button
        >
      </nav>
      <div class="space">
        {#if snap.update}
          <button class="button update settle" onclick={() => attempt(api.openUpdate)}>
            Get openclip {snap.update.version}
          </button>
        {/if}
        {#if snap.settings.storage_limit_gb}
          <div class="meter" aria-hidden="true"><i style:transform={`scaleX(${full})`}></i></div>
        {/if}
        <p class="mono muted">
          {size(snap.total_bytes)}
          {snap.settings.storage_limit_gb ? `of ${snap.settings.storage_limit_gb} GB` : "used"}
        </p>
      </div>
    </aside>

    <main bind:this={main}>
      {#if snap.problems.engine}
        <div class="notice settle">
          <strong>openclip can't record.</strong>
          {snap.problems.engine}
        </div>
      {/if}
      {#if snap.problems.hotkeys.length}
        <div class="notice settle">
          {#each snap.problems.hotkeys as keys, i}{i ? " and " : ""}<Keys {keys} />{/each}
          <strong>{snap.problems.hotkeys.length > 1 ? "are" : "is"} taken.</strong>
          Another program got there first. Pick a different key in Settings.
        </div>
      {/if}
      {#if snap.problems.same_hotkeys}
        <div class="notice settle">
          <Keys keys={snap.settings.clip_hotkey} />
          <strong>is set for clips and for sessions.</strong>
          It only saves clips now. Pick a different key for sessions in Settings.
        </div>
      {/if}
      {#if !snap.has_ffmpeg}
        <div class="notice settle">
          <strong>ffmpeg isn't installed.</strong>
          You can still record and watch, but trimming and thumbnails need it.
        </div>
      {/if}

      {#key view}
        {#if !shelf}
          <SettingsPage
            {snap}
            {attempt}
            {say}
            onreplay={() => {
              show("all");
              touring = true;
            }}
          />
        {:else}
          <header class="settle">
            <h1>{shelf.name}</h1>
            {#if shown.length}
              <p class="mono muted">
                {duration(shown.reduce((sum, r) => sum + r.duration_ms, 0))} of footage
              </p>
            {/if}
          </header>
          {#each days as day (day.key)}
            <section class="day">
              <div class="when">
                <h2>{day.name}</h2>
                <p class="mono muted">{day.date}</p>
              </div>
              <div class="cards">
                {#each day.items as recording (recording.id)}
                  <Card
                    {recording}
                    {mediaUrl}
                    order={order.get(recording.id) ?? 0}
                    onopen={() => watch(recording.id)}
                    onfavorite={() =>
                      attempt(() => api.setFavorite(recording.id, !recording.favorite))}
                    onmenu={(x, y) => {
                      deleting = false;
                      menu = { id: recording.id, x, y };
                    }}
                    copying={copy?.id === recording.id ? copy.done : undefined}
                    renaming={renamingId === recording.id}
                    onrename={(title) => rename(recording, title)}
                  />
                {/each}
              </div>
            </section>
          {:else}
            <div class="empty settle" style:--i={1}>
              {#if recordings.length}
                <p>{shelf.empty}</p>
              {:else}
                <p>
                  Nothing on the roll yet. Go play, and when something good happens press
                  {#if snap.settings.clip_hotkey && !snap.wayland}
                    <Keys keys={snap.settings.clip_hotkey} />
                  {:else}
                    <strong>Save clip</strong>
                  {/if}. The last {spoken(snap.settings.buffer_seconds).replace(/^1 /, "")} will come up here.
                </p>
                {#if snap.wayland}
                  <p class="muted">Settings explains how to add a hotkey on your desktop.</p>
                {/if}
              {/if}
            </div>
          {/each}
        {/if}
      {/key}
    </main>
  </div>

  {#if open}
    {#key open.id}
      <Player
        recording={open}
        {mediaUrl}
        canTrim={snap.has_ffmpeg}
        copying={copy?.id === open.id ? copy.done : undefined}
        copyBusy={!!copy && copy.id !== open.id}
        oncopy={(start, end) => copyForDiscord(open.id, start, end)}
        {attempt}
        onsaved={async (clip) => {
          await refresh();
          watch(clip.id);
          await tick(); // the new clip opens first, so the message lands on top of it
          say({ text: "Saved as a new clip", note: duration(clip.duration_ms) });
        }}
        ondeleted={deleted}
        onclose={() => (openId = undefined)}
      />
    {/key}
  {/if}
{/if}

{#if menu && pointedAt}
  {const r = $derived(pointedAt)}
  {#key menu}
    {#snippet sure()}
      <Confirm
        question={`Delete “${displayTitle(r.title, new Date(r.created_at))}”?`}
        effect={`It frees ${size(r.size_bytes)} and can't be brought back.`}
        keep="Keep it"
        go="Delete for good"
        onkeep={() => (menu = undefined)}
        ongo={async () => {
          const gone = await attempt(() => api.remove(r.id));
          menu = undefined;
          if (gone) deleted(r);
        }}
      />
    {/snippet}
    <Menu
      label={displayTitle(r.title, new Date(r.created_at))}
      x={menu.x}
      y={menu.y}
      items={choices(r)}
      question={deleting ? sure : undefined}
      onclose={() => (menu = undefined)}
    />
  {/key}
{/if}

{#if touring && snap}
  <Tour {snap} {cuts} {view} onshow={show} onclose={() => (touring = false)} />
{/if}

{#if toast}
  {#key toast}
    <!-- A popover, so it shows above the open player. -->
    <div class="toast" role="alert" popover="manual" {@attach (el) => el.showPopover()}>
      <div>
        <strong>{toast.text}</strong>
        {#if toast.note}
          <span class={["muted", { mono: !toast.bad }]}>{toast.note}</span>
        {/if}
      </div>
      {#if toast.action}
        <button class="button quiet" onclick={toast.action.run}>{toast.action.name}</button>
      {/if}
    </div>
  {/key}
{/if}

<style>
  .app {
    display: grid;
    grid-template-columns: 288px minmax(0, 1fr);
    height: 100%;
  }
  aside {
    display: flex;
    flex-direction: column;
    gap: 24px;
    padding: 24px 0 24px 24px;
    overflow-y: auto;
  }
  .name {
    padding-left: 4px;
    font: 500 24px/1.2 var(--serif);
    letter-spacing: -0.02em;
  }
  nav {
    display: grid;
    gap: 2px;
  }
  nav button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 7px 12px;
    background: transparent;
    border: 0;
    border-radius: 8px;
    color: var(--muted);
    font-weight: 550;
    text-align: left;
    cursor: pointer;
    transition:
      background-color 200ms var(--settle),
      color 200ms var(--settle),
      transform 200ms var(--settle),
      outline-color 250ms var(--settle),
      outline-offset 250ms var(--settle);
  }
  nav button:focus-visible {
    outline-offset: -2px;
  }
  nav button:hover {
    background: var(--surface);
    color: var(--text);
  }
  nav button:active {
    transform: scale(0.98);
  }
  nav button[aria-current] {
    background: var(--amber-tint);
    color: var(--amber);
  }
  .apart {
    margin-top: 14px;
  }
  .space {
    margin-top: auto;
    padding: 0 12px;
  }
  .update {
    width: calc(100% + 24px);
    margin: 0 -12px 20px;
    background: var(--amber-tint);
    border-color: var(--hairline-warm);
    color: var(--amber);
  }
  .meter {
    height: 4px;
    margin-bottom: 8px;
    overflow: hidden;
    background: var(--raised);
    border-radius: 2px;
  }
  .meter i {
    display: block;
    height: 100%;
    background: var(--muted);
    border-radius: 2px;
    transform-origin: left;
    transition: transform 600ms var(--settle);
  }

  main {
    position: relative;
    padding: 24px 40px 64px;
    overflow-y: auto;
    scrollbar-gutter: stable;
  }
  header {
    display: flex;
    align-items: baseline;
    gap: 16px;
    margin-bottom: 32px;
  }
  h1 {
    font-size: 30px;
    line-height: 1.2;
  }
  .day {
    display: grid;
    grid-template-columns: 104px minmax(0, 1fr);
    gap: 24px;
    margin-bottom: 40px;
  }
  .when {
    position: sticky;
    top: 0;
    align-self: start;
    padding-top: 8px;
  }
  .when h2 {
    font-size: 17px;
    line-height: 1.4;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(208px, 1fr));
    gap: 16px;
  }
  .empty {
    max-width: 44ch;
    font-size: 16px;
  }
  .empty strong {
    color: var(--amber);
    font-weight: 600;
  }
  .notice {
    max-width: 640px;
    margin-bottom: 24px;
    padding: 12px 16px;
    background: var(--amber-tint);
    border-radius: 12px;
    user-select: text;
  }
  .notice strong {
    color: var(--amber);
    font-weight: 600;
  }

  .toast {
    position: fixed;
    inset: auto 24px 24px auto;
    display: flex;
    align-items: center;
    gap: 16px;
    max-width: min(440px, 80vw);
    min-height: 56px;
    margin: 0;
    padding: 8px 8px 8px 16px;
    background: var(--raised);
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 12px;
    box-shadow: var(--shade);
    color: var(--text);
    animation: settle-in 480ms var(--settle);
  }
  .toast > div {
    padding-right: 8px;
  }
  .toast strong {
    display: block;
    font-weight: 600;
    line-height: 1.4;
  }
  .toast .button {
    color: var(--amber);
  }

  @media (max-width: 960px) {
    .app {
      grid-template-columns: 256px minmax(0, 1fr);
    }
    aside {
      padding: 16px 0 16px 16px;
      gap: 16px;
    }
    main {
      padding: 16px 24px 48px;
    }
    .day {
      grid-template-columns: minmax(0, 1fr);
      gap: 12px;
    }
    .when {
      position: static;
      display: flex;
      align-items: baseline;
      gap: 12px;
      padding: 0;
    }
  }
</style>
