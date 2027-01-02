<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import { api, type Copied, type Cut, type Recording, type Snapshot, type StoredCopy } from "./api";
  import { overLimit } from "./copies";
  import { byDay, displayTitle, duration, largestFirst, size } from "./format";
  import { find, gamesIn } from "./find";
  import { offered } from "./games";
  import { discord, driveWarning, lost, roomAsksItself, roomQuestion, type PutOff, spoken, warnings } from "./effects";
  import AfterGame from "./AfterGame.svelte";
  import Card from "./Card.svelte";
  import CloudPage from "./CloudPage.svelte";
  import DeleteQuestion from "./DeleteQuestion.svelte";
  import DriveWarning from "./DriveWarning.svelte";
  import GameNotice from "./GameNotice.svelte";
  import GameOffer from "./GameOffer.svelte";
  import GamesPage from "./GamesPage.svelte";
  import { beside, readShelf, reloads } from "./library";
  import Keys from "./Keys.svelte";
  import Menu, { type Item } from "./Menu.svelte";
  import Player from "./Player.svelte";
  import Recorder from "./Recorder.svelte";
  import RoomQuestion from "./RoomQuestion.svelte";
  import Search from "./Search.svelte";
  import SettingsPage from "./SettingsPage.svelte";
  import UpdateButton from "./UpdateButton.svelte";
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

  // Raw, so it is only ever replaced: following every field of thousands of recordings takes long.
  let snap = $state.raw<Snapshot>();
  let view = $state<Shelf | "games" | "cloud" | "settings">(
    readShelf(localStorage.getItem("shelf"), shelves.map((s) => s.id)),
  );
  let openId = $state<number>();
  let cuts = $state(0);
  let touring = $state(false);
  let main = $state<HTMLElement>();
  let copy = $state<{ id: number; done: number }>();
  /** The clip that is being brought back from the cloud. */
  let fetching = $state<{ id: string; done: number }>();
  let toast = $state<{
    text: string;
    note?: string;
    bad?: boolean;
    action?: { name: string; run: () => void };
  }>();
  /** The right-click menu of a recording. */
  let menu = $state.raw<{ id: number; x: number; y: number }>();
  /** What the player put off until the window is next opened. */
  let later = $state({ notice: false, offer: false, highlights: false, drive: false });
  let putOff = $state.raw<PutOff>({});
  /** The player wants to answer now whether the limits may delete. */
  let deciding = $state(false);
  let largest = $state(localStorage.getItem("sort") === "largest");
  let deleting = $state(false);
  let renamingId = $state<number>();
  let sought = $state("");
  let only = $state<string>();
  let marked = $state(false);
  /** What was listed when the player opened, to go through with it. Stays when a star comes off. */
  let line = $state.raw<number[]>([]);
  let searchField = $state<HTMLInputElement>();
  let settingsField = $state<HTMLInputElement>();
  /** How many recordings are laid out. More follow as they come into reach. */
  const PAGE = 60;
  let room = $state(PAGE);
  let toastTimer: ReturnType<typeof setTimeout>;

  const on = (shelf: Shelf, r: Recording) =>
    shelf === "all" || (shelf === "favorite" ? r.favorite : r.kind === shelf);
  const recordings = $derived(snap?.recordings ?? []);
  const mediaUrl = $derived(snap?.media_url ?? "");
  const shelf = $derived(shelves.find((s) => s.id === view));
  const shelved = $derived(shelf ? recordings.filter((r) => on(shelf.id, r)) : []);
  const played = $derived(gamesIn(shelved));
  /** The chosen game, unless there is nothing of it on this shelf. */
  const game = $derived(played.length > 1 && played.some((g) => g.name === only) ? only : undefined);
  const ofGame = $derived(game ? shelved.filter((r) => r.game === game) : shelved);
  const marks = $derived(ofGame.filter((r) => r.highlight));
  /** Only highlights, unless there are none here. */
  const picked = $derived(marked && marks.length > 0);
  const found = $derived(find(picked ? marks : ofGame, sought));
  const shown = $derived(largest ? largestFirst(found) : found);
  const days = $derived(
    largest && shown.length
      ? [{ key: "largest", name: "Largest", date: "first", items: shown.slice(0, room) }]
      : byDay(shown.slice(0, room)),
  );
  const order = $derived(new Map(shown.slice(0, 13).map((r, i) => [r.id, i])));
  const open = $derived(recordings.find((r) => r.id === openId));
  const there = $derived(new Set(recordings.map((r) => r.id)));
  const sides = $derived(openId === undefined ? {} : beside(line, openId, there));
  const pointedAt = $derived(recordings.find((r) => r.id === menu?.id));
  const full = $derived(
    snap?.settings.storage_limit_gb
      ? Math.min(1, snap.total_bytes / (snap.settings.storage_limit_gb * 1e9))
      : 0,
  );

  // One thing at a time: the tour, the notice, and then the question.
  const calm = $derived(!!snap?.settings.toured && !touring && !open);
  const gone = $derived(snap && lost(snap));
  const notice = $derived(!!snap?.settings.cs2_highlights && !snap.settings.cs2_told);
  const offer = $derived(snap && offered(snap));
  const playing = $derived(snap?.games.some((g) => g.state === "connected"));
  $effect(() => {
    if (playing) later.highlights = false; // there is something new to ask about afterwards
  });
  const crowded = $derived(snap && roomQuestion(snap));
  const filling = $derived(snap && driveWarning(snap));
  const over = $derived(snap && overLimit(snap));
  $effect(() => {
    if (crowded) return;
    deciding = false;
    putOff = {};
  });
  $effect(() => {
    if (!snap?.drive_warning) later.drive = false; // it may fill up again
  });
  const highlights = $derived(recordings.filter((r) => r.highlight));
  /** The player is shown once what highlights are, after the first game with some. */
  const firstTime = $derived(
    !!snap?.games.some((g) => g.state !== "off") &&
      !snap.settings.cs2_shown &&
      highlights.length + snap.undecided.count > 0,
  );

  /** Gone for now. Only "later" keeps it away: more kills may still be on their way to be saved. */
  async function closeAfterGame(wait: boolean) {
    later.highlights = true;
    if (firstTime) await attempt(api.closeFirstHighlights);
    await refresh();
    later.highlights = wait;
  }

  // Both are put away first: on a full drive, noting it down can fail.
  async function putOffRoom() {
    deciding = false;
    if (!snap) return;
    const { room, settings: s } = snap;
    const [storage, highlights] = [room.storage.count > 0, room.highlights.count > 0];
    putOff = {
      storage: storage ? s.storage_limit_gb : putOff.storage,
      highlights: highlights ? s.highlight_limit_gb : putOff.highlights,
    };
    if ((storage && !s.storage_room_asked) || (highlights && !s.highlight_room_asked))
      await attempt(() => api.putOffRoom(storage, highlights));
  }
  async function closeDriveWarning() {
    later.drive = true;
    await attempt(api.closeDriveWarning);
  }
  function showLargest() {
    largest = true;
    sought = "";
    only = undefined;
    marked = false;
    show("all");
  }

  function show(next: typeof view) {
    view = next;
    toTop();
  }
  function toTop() {
    room = PAGE;
    main?.scrollTo(0, 0);
  }

  /** Lays out more once the end of the list is nearly in view. */
  function more(end: Element) {
    const watcher = new IntersectionObserver(
      ([e]) => {
        if (e.isIntersecting) room += PAGE;
      },
      { root: main, rootMargin: "1200px" },
    );
    watcher.observe(end);
    return () => watcher.disconnect();
  }

  async function onkeydown(e: KeyboardEvent) {
    if (reloads(e)) return e.preventDefault();
    if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== "f") return;
    e.preventDefault(); // the browser's own search knows nothing of what isn't laid out
    if (document.querySelector("dialog[open]")) return;
    if (view === "settings") return settingsField?.select();
    if (!recordings.length) return;
    if (!shelf) show("all");
    await tick();
    searchField?.select();
  }

  let asked = 0;
  async function refresh() {
    const mine = ++asked;
    const next = await api.snapshot();
    if (mine === asked || !snap) snap = next; // a slow answer must not replace a newer one
  }

  function say(next: NonNullable<typeof toast>) {
    toast = next;
    fade();
  }
  function fade() {
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = undefined), toast?.bad ? 9000 : 5000);
  }
  const stay = () => clearTimeout(toastTimer);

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

  function copied(what: Copied, where: string) {
    say({
      text: what.on_clipboard ? `Copied. Paste it ${where}.` : "The file is ready",
      note: size(what.size_bytes),
      action: { name: "Show file", run: () => attempt(api.showCopy) },
    });
  }

  async function copyForDiscord(id: number, cut: Cut) {
    copy = { id, done: 0 };
    try {
      copied(await api.copyForDiscord(id, cut), "in Discord");
    } catch (e) {
      if (e !== "cancelled") say({ text: "That didn't work", note: String(e), bad: true });
    }
    copy = undefined;
  }

  const copyFile = (id: number, cut: Cut) =>
    attempt(async () => copied(await api.copyFile(id, cut), "anywhere"));

  async function getBack({ id }: StoredCopy) {
    fetching = { id, done: 0 };
    try {
      const r = await api.getBack(id);
      await refresh();
      say({
        text: "Back with your clips",
        note: size(r.size_bytes),
        action: { name: "Watch", run: () => watch(r.id) },
      });
    } catch (e) {
      if (e !== "cancelled") say({ text: "That didn't work", note: String(e), bad: true });
    }
    fetching = undefined;
  }

  /** Nothing without an extension, or for a session. */
  function backUp(r: Recording): Item[] {
    if (!snap?.extension.on || r.kind !== "clip") return [];
    const waits = r.copy?.state === "waiting" || r.copy?.state === "sending";
    if (waits) return [{ name: "Don't back up", run: () => attempt(() => api.cancelBackUp(r.id)) }];
    const name = r.copy?.state === "copied" ? "Check the copy" : "Back up";
    return [{ name, run: () => attempt(() => api.backUp([r.id])) }];
  }

  const whole = (r: Recording): Cut => ({
    startMs: 0,
    endMs: r.duration_ms,
    levels: { game: 1, microphone: 1 },
  });

  function choices(r: Recording): Item[] {
    return [
      { name: "Watch", keys: "Enter", run: () => watch(r.id) },
      {
        name: r.favorite ? "Remove from favorites" : "Add to favorites",
        keys: "F",
        run: () => attempt(() => api.setFavorite(r.id, !r.favorite)),
      },
      { name: "Rename", keys: "F2", run: () => (renamingId = r.id) },
      {
        name: "Copy for Discord",
        disabled:
          !snap?.has_ffmpeg ||
          !!copy ||
          !discord(r.duration_ms, r.size_bytes, false, snap.settings.discord_limit_mb).fits,
        run: () => copyForDiscord(r.id, whole(r)),
      },
      { name: "Copy file", keys: "C", run: () => copyFile(r.id, whole(r)) },
      { name: "Show in folder", run: () => attempt(() => api.showRecording(r.id)) },
      ...backUp(r),
      { name: "Delete", keys: "Delete", apart: true, stay: true, run: () => (deleting = true) },
    ];
  }

  async function rename(r: Recording, title?: string) {
    if (renamingId !== r.id) return;
    renamingId = undefined;
    title = title?.trim();
    if (title && title !== displayTitle(r.title, new Date(r.created_at)))
      await attempt(() => api.rename(r.id, title));
  }

  /** `next` takes its place if it was open. */
  function deleted(gone: Recording, next?: number) {
    if (openId === gone.id) openId = next;
    say({ text: "Deleted", note: `${size(gone.size_bytes)} freed` });
  }

  function watch(id: number) {
    toast = undefined;
    if (openId === undefined || !line.includes(id)) line = shown.map((r) => r.id);
    openId = id;
  }

  onMount(() => {
    firstLaunch();
    const stops = [
      listen("changed", refresh),
      listen<Recording>("saved", async ({ payload: r }) => {
        if (r.kind === "clip") cuts += 1;
        await refresh(); // whether there was anything to see
        const blind = r.kind === "clip" && snap?.status.condition.blind;
        say({
          text: r.kind === "clip" ? "Clip saved" : "Session saved",
          note: blind
            ? "It may be black, because openclip saw no fullscreen game."
            : `${duration(r.duration_ms)}, ${size(r.size_bytes)}`,
          bad: blind,
          action: !open ? { name: "Watch", run: () => watch(r.id) } : undefined,
        });
      }),
      listen<string>("session", ({ payload: note }) => say({ text: "Session started", note })),
      listen<number>("shrinking", ({ payload: done }) => {
        if (copy) copy.done = done;
      }),
      listen<number>("copying", ({ payload: sending }) => {
        if (snap?.extension.on) snap = { ...snap, extension: { ...snap.extension, sending } };
      }),
      listen<number>("fetching", ({ payload: done }) => {
        if (fetching) fetching.done = done;
      }),
      listen<number>("moving", ({ payload: done }) => {
        if (snap?.moving != null) snap = { ...snap, moving: done };
      }),
      listen<number>("updating", ({ payload: done }) => {
        if (snap?.updating != null) snap = { ...snap, updating: done };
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
  {onkeydown}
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
          <button data-tour={`shelf-${id}`} aria-current={view === id ? "page" : undefined} onclick={() => {
              show(id);
              localStorage.setItem("shelf", id);
            }}>
            {name}
            <span class="mono">{recordings.filter((r) => on(id, r)).length}</span>
          </button>
        {/each}
        <span class="apart"></span>
        {#if snap.games.length}
          <button aria-current={view === "games" ? "page" : undefined} onclick={() => show("games")}>
            <svg viewBox="0 0 20 20" aria-hidden="true">
              <path
                d="M6.5 6h7a4 4 0 0 1 3.9 3.2l.7 3.6a2 2 0 0 1-3.5 1.7L13 12.5H7l-1.6 2a2 2 0 0 1-3.5-1.7l.7-3.6A4 4 0 0 1 6.5 6zM6 9.3h2.4M7.2 8.1v2.4M13 9.3h.01"
              />
            </svg>
            Games
          </button>
        {/if}
        <button aria-current={view === "cloud" ? "page" : undefined} onclick={() => show("cloud")}>
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <path d="M6 15.5a3.5 3.5 0 0 1-.5-7 4.8 4.8 0 0 1 9.2-.6 3.8 3.8 0 0 1-.5 7.6z" />
          </svg>
          Cloud
        </button>
        <button
          data-tour="settings"
          aria-current={view === "settings" ? "page" : undefined}
          onclick={() => show("settings")}
        >
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <path d="M3 6h7M14.5 6H17M3 14h2.5M10 14h7" />
            <circle cx="12.2" cy="6" r="2.2" /><circle cx="7.8" cy="14" r="2.2" />
          </svg>
          Settings
        </button>
      </nav>
      <div class="space">
        <UpdateButton {snap} {attempt} wide />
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
          {#if snap.status.retrying}openclip goes on trying to turn the recorder back on.{/if}
        </div>
      {/if}
      {#if gone}
        <div class="notice settle" role="status">
          <strong>{gone.strong}</strong>
          {gone.text}
          <button class="button" disabled={snap.searching} onclick={() => attempt(api.acceptLibrary)}>
            {snap.searching ? "Finding your videos…" : gone.button}
          </button>
        </div>
      {/if}
      {#if crowded}
        <div class="notice settle" role="status">
          <strong>You're over your storage limit.</strong>
          {crowded.over} openclip deletes none of them until you say so, and that can fill your drive.
          <button class="button" onclick={() => (deciding = true)}>Make room</button>
        </div>
      {/if}
      {#if snap.extension.lost && view !== "cloud"}
        <div class="notice settle" role="status">
          <strong>openclip's notes about your copies are lost.</strong>
          It deletes nothing to make room until you've answered.
          <button class="button" onclick={() => show("cloud")}>Open Cloud</button>
        </div>
      {/if}
      {#if over && view !== "cloud"}
        <div class="notice settle" role="status">
          <strong>You're over your storage limit.</strong>
          {over}
          <button class="button" onclick={showLargest}>Show the largest</button>
        </div>
      {/if}
      {#if filling}
        <div class="notice settle" role="status">
          <strong>{filling.strong}</strong>
          {filling.text}
          <button class="button" onclick={showLargest}>Show the largest</button>
        </div>
      {/if}
      {#each warnings(snap) as { strong, text, screen, lighter } (strong)}
        <div class="notice settle" role="status">
          <strong>{strong}</strong>
          {text}
          {#if screen}
            <button
              class="button"
              onclick={() => attempt(() => api.changeSettings({ capture: "screen" }))}
            >
              Record the whole screen
            </button>
          {/if}
          {#if lighter}
            <button class="button" onclick={() => attempt(() => api.changeSettings(lighter))}>
              Record lighter
            </button>
          {/if}
        </div>
      {/each}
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
        {#if view === "games"}
          <GamesPage {snap} {attempt} />
        {:else if view === "cloud"}
          <CloudPage {snap} {attempt} {say} {fetching} onfetch={getBack} onlargest={showLargest} />
        {:else if !shelf}
          <SettingsPage
            {snap}
            {attempt}
            {say}
            bind:field={settingsField}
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
            {#if shelved.length}
              <button
                class="button quiet sort"
                title={largest ? "Show the newest first" : "Show the largest first"}
                onclick={() => {
                  largest = !largest;
                  localStorage.setItem("sort", largest ? "largest" : "newest");
                  toTop();
                }}
              >
                {largest ? "Largest first" : "Newest first"}
              </button>
              <Search label="Search recordings" bind:value={sought} bind:field={searchField} oninput={toTop} />
            {/if}
          </header>
          {#if played.length > 1 || marks.length}
            <div class="games settle" role="group" aria-label="Show only">
              {#each played.length > 1 ? [undefined, ...played] : [] as g (g?.name)}
                <button
                  aria-pressed={game === g?.name}
                  onclick={() => {
                    only = g?.name;
                    toTop();
                  }}
                >
                  {g?.name ?? "All games"}
                  {#if g}<span class="mono">{g.count}</span>{/if}
                </button>
              {/each}
              {#if marks.length}
                <button
                  aria-pressed={picked}
                  onclick={() => {
                    marked = !picked;
                    toTop();
                  }}
                >
                  Highlights<span class="mono">{marks.length}</span>
                </button>
              {/if}
            </div>
          {/if}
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
                    sized={largest}
                    thumbnailsUrl={snap.thumbnails_url}
                    order={order.get(recording.id) ?? (room > PAGE ? 0 : 12)}
                    onopen={() => watch(recording.id)}
                    onfavorite={() =>
                      attempt(() => api.setFavorite(recording.id, !recording.favorite))}
                    onmenu={(x, y) => {
                      deleting = false;
                      menu = { id: recording.id, x, y };
                    }}
                    oncopy={() => copyFile(recording.id, whole(recording))}
                    ondelete={(x, y) => {
                      deleting = true;
                      menu = { id: recording.id, x, y };
                    }}
                    onstartrename={() => (renamingId = recording.id)}
                    copying={copy?.id === recording.id ? copy.done : undefined}
                    renaming={renamingId === recording.id}
                    onrename={(title) => rename(recording, title)}
                  />
                {/each}
              </div>
            </section>
          {:else}
            <div class="empty settle" style:--i={1}>
              {#if shelved.length}
                <p>
                  Nothing here matches “{sought.trim()}”. You can search for a title, a game or a day.
                </p>
              {:else if recordings.length}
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
          {#if room < shown.length}
            {#key room}<div {@attach more}></div>{/key}
          {/if}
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
        extension={!!snap.extension.on}
        limit={snap.settings.discord_limit_mb}
        onlimit={(discord_limit_mb) => attempt(() => api.changeSettings({ discord_limit_mb }))}
        compressing={copy?.id === open.id ? copy.done : undefined}
        busy={!!copy && copy.id !== open.id}
        oncompress={(cut) => copyForDiscord(open.id, cut)}
        oncopy={(cut) => copyFile(open.id, cut)}
        {attempt}
        onsaved={async (clip) => {
          await refresh();
          say({
            text: "Saved as a new clip",
            note: duration(clip.duration_ms),
            action: { name: "Watch", run: () => watch(clip.id) },
          });
        }}
        ondeleted={deleted}
        {...sides}
        ongo={(id) => (openId = id)}
        onclose={() => (openId = undefined)}
        {message}
      />
    {/key}
  {/if}
{/if}

{#if menu && pointedAt}
  {const r = $derived(pointedAt)}
  {#key menu}
    {#snippet sure()}
      <DeleteQuestion
        recording={r}
        extension={!!snap?.extension.on}
        onkeep={() => (menu = undefined)}
        ongo={async () => {
          const it = r; // it leaves the list before the answer comes
          const mine = menu; // and another one may be open by then
          const gone = await attempt(() => api.remove(it.id));
          if (menu === mine) menu = undefined;
          if (gone) deleted(it);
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

{#if snap && calm}
  {#if notice && !later.notice}
    <GameNotice {attempt} onlater={() => (later.notice = true)} />
  {:else if offer && !later.offer}
    <GameOffer game={offer} {attempt} onlater={() => (later.offer = true)} />
  {:else if (snap.undecided.count || firstTime) && !playing && !later.highlights}
    <AfterGame
      first={firstTime}
      {highlights}
      undecided={snap.undecided}
      thumbnailsUrl={snap.thumbnails_url}
      {attempt}
      onwatch={(id) => {
        closeAfterGame(false);
        watch(id);
      }}
      onanswered={() => closeAfterGame(false)}
      onlater={() => closeAfterGame(true)}
    />
  {:else if crowded && (deciding || (!playing && roomAsksItself(snap, putOff)))}
    <RoomQuestion
      {...crowded}
      storage={snap.room.storage.count > 0}
      highlights={snap.room.highlights.count > 0}
      {attempt}
      onlater={putOffRoom}
      onlimit={() => {
        show(snap?.room.storage.count ? "settings" : "games");
        putOffRoom();
      }}
    />
  {:else if filling && snap.drive_warning && !later.drive && !playing}
    <DriveWarning
      {...filling}
      onread={closeDriveWarning}
      onlargest={() => {
        showLargest();
        closeDriveWarning();
      }}
    />
  {/if}
{/if}

{#if touring && snap}
  <Tour {snap} {cuts} {view} onshow={show} onclose={() => (touring = false)} />
{/if}

{#if !open}{@render message()}{/if}

<!-- Inside the player while that is open, because nothing behind it can be clicked or read out. -->
{#snippet message()}
{#if toast}
  {#key toast}
    <div class={["toast", { over: open }]} role="alert" popover="manual" onpointerenter={stay} onpointerleave={fade} onfocusin={stay} onfocusout={fade} {@attach (el) => el.showPopover()}>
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
{/snippet}

<style>
  .app {
    display: grid;
    grid-template-columns: 288px minmax(0, 1fr);
    height: 100%;
  }
  aside {
    display: flex;
    flex-direction: column;
    gap: 20px;
    padding: 20px 0 20px 24px;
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
    gap: 10px;
    padding: 5px 12px;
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
  nav .mono {
    margin-left: auto;
  }
  nav svg {
    flex: none;
    width: 17px;
    height: 17px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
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
    margin-top: 8px;
  }
  .space {
    margin-top: auto;
    padding: 0 12px;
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
  .sort {
    align-self: center;
    min-height: 36px;
    margin-left: auto;
    padding: 0 12px;
    font-size: 13px;
  }
  .sort + :global(input) {
    margin-left: 0;
  }
  .games {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin: -12px 0 32px;
  }
  .games button {
    max-width: 240px;
    padding: 3px 12px;
    overflow: hidden;
    background: var(--surface);
    border: 1px solid var(--hairline);
    border-radius: 8px;
    color: var(--muted);
    font-size: 13px;
    font-weight: 550;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background-color 200ms var(--settle),
      color 200ms var(--settle),
      transform 200ms var(--settle);
  }
  .games button:hover {
    color: var(--text);
  }
  .games button:active {
    transform: scale(0.98);
  }
  .games button[aria-pressed="true"] {
    background: var(--amber-tint);
    border-color: var(--hairline-warm);
    color: var(--amber);
  }
  .games .mono {
    margin-left: 4px;
    font-size: 11px;
    opacity: 0.7;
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
  .notice .button {
    display: flex;
    margin-top: 12px;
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
  /* Clear of the player's buttons. */
  .toast.over {
    inset: 88px auto auto 50%;
    translate: -50%;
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

  @media (max-height: 760px) {
    aside {
      gap: 14px;
      padding-block: 14px;
    }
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
