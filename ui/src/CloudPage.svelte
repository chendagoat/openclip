<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { onDestroy, untrack } from "svelte";
  import { api, type Recording, type Snapshot, type StoredCopy } from "./api";
  import Confirm from "./Confirm.svelte";
  import { overLimit, progressText, turnOffEffect } from "./copies";
  import { displayTitle, size } from "./format";
  import { oneAtATime } from "./once";
  import Row from "./Row.svelte";
  import Strip from "./Strip.svelte";

  interface Props {
    snap: Snapshot;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    say: (message: { text: string; note?: string; bad?: boolean }) => void;
    /** How far along the clip that is being brought back is, from 0 to 1. */
    fetching?: { id: string; done: number };
    onfetch: (copy: StoredCopy) => void;
    onlargest: () => void;
  }
  let { snap, attempt, say, fetching, onfetch, onlargest }: Props = $props();
  const x = $derived(snap.extension);

  /** What extensions are planned for. Nothing here can be used yet, and the page says so. */
  const planned = [
    ["More storage", "Google Drive and Dropbox, without a folder in between."],
    ["Free up space", "Move older clips to your own cloud storage, and still find them here."],
    ["Share a link", "Send a clip that is too large for Discord."],
  ];

  let asking = $state<"on" | "off">();
  let busy = $state(false);

  async function choose() {
    busy = true;
    const folder = await open({ directory: true, title: "Keep copies in" }).catch(() => null);
    if (folder && (await attempt(() => api.turnOnFolder(folder)))) asking = undefined;
    busy = false;
  }

  async function turnOff() {
    if (await attempt(api.turnOffExtension)) asking = undefined;
  }

  // Ones that are favorites and have no copy, as far as known.
  const favorites = $derived(
    snap.recordings.filter(
      (r: Recording) => r.favorite && r.kind === "clip" && (!r.copy || r.copy.state === "gone"),
    ),
  );
  async function backUpFavorites() {
    const ids = favorites.map((r) => r.id);
    if (await attempt(() => api.backUp(ids))) say({ text: "Backing up your favorites" });
  }

  let copies = $state.raw<StoredCopy[]>();
  let problem = $state<string>();
  const PAGE = 50;
  let room = $state(PAGE);
  async function look() {
    try {
      const all = await api.copies();
      [copies, problem] = [all, undefined];
    } catch (e) {
      [copies, problem] = [undefined, String(e)];
    }
  }
  // Each look reads about every clip in the folder, which takes long on a slow one.
  const looking = oneAtATime(look);
  onDestroy(looking.stop);
  const folder = $derived(x.on && x.folder);
  const copied = $derived(x.copied);
  // Apart from the rest, which is new with every percent of a copy.
  const recordings = $derived(snap.recordings);
  const known = $derived(recordings.map((r) => `${r.id}${r.favorite}${r.title}`).join());
  let last: { folder?: typeof folder; known?: string } = {};
  // Again once something may have changed in it: another folder, another copy, another recording.
  $effect(() => {
    void copied;
    const now = { folder, known };
    if (now.folder && now.folder !== last.folder) looking.now();
    // While clips are on their way, every one of them would ask for it.
    else if (now.folder) looking.soon(now.known === last.known && untrack(() => x.waiting) ? 10_000 : 300);
    last = now;
  });
  const only = $derived(copies?.filter((c) => c.here === null && !c.missing).length);

  const day = new Intl.DateTimeFormat([], { day: "numeric", month: "short", year: "numeric" });
  const title = (c: StoredCopy) => displayTitle(c.title, new Date(c.recorded_at));
  const over = $derived(overLimit(snap));
</script>

<header class="settle">
  <h1>Cloud</h1>
  <p class="muted">
    {x.on ? "The clips you choose are copied to your folder." : "Your recordings are only on this computer."}
  </p>
</header>

{#if x.lost || x.newer}
  <div class="notice settle" role="status">
    {#if x.newer}
      <strong>A newer openclip has set this up.</strong>
      Get the newest version to go on. Until then openclip copies nothing, and deletes nothing to make room.
    {:else}
      <strong>openclip's notes about your copies are lost.</strong>
      The copies themselves aren't touched. openclip deletes nothing to make room until you choose the folder
      again, or say that you don't use one.
      <div class="buttons">
        <button class="button" disabled={busy} onclick={choose}>Choose the folder</button>
        <button class="button quiet" onclick={turnOff}>I don't use one</button>
      </div>
    {/if}
  </div>
{/if}
{#if over}
  <div class="notice settle" role="status">
    <strong>You're over your storage limit.</strong>
    {over}
    <div class="buttons"><button class="button" onclick={onlargest}>Show the largest</button></div>
  </div>
{/if}

<section class="group settle" style:--i={1}>
  <h2>Extensions</h2>
  <div>
    <Row
      name="A folder"
      effect="Copies the clips you choose. New clips aren't copied by themselves, and this doesn't free space yet. Good for another drive, or a folder that the app of iCloud, Proton, OneDrive or another cloud sends on."
    >
      {#if asking === "on"}
        <div class="ask">
          <Confirm
            question="Turn on copies to a folder?"
            effect="Your storage limit stops deleting. The drive can fill up, and then F8 can't save."
            keep="Not now"
            go="Choose a folder"
            onkeep={() => (asking = undefined)}
            ongo={choose}
          />
        </div>
      {:else if asking === "off"}
        <div class="ask">
          <Confirm
            question="Stop keeping copies?"
            effect={turnOffEffect(only)}
            keep="Keep it on"
            go="Turn off"
            onkeep={() => (asking = undefined)}
            ongo={turnOff}
          />
        </div>
      {:else if x.on}
        <div class="buttons">
          <button class="button folder" disabled={busy} title="Choose another folder" onclick={choose}>
            <span class="mono">{x.folder}</span>
            <span class="change">Change</span>
          </button>
          <button class="button quiet" onclick={() => (asking = "off")}>Turn off</button>
        </div>
        {#if x.same_drive}
          <p class="warning">
            This is on the same drive as your recordings. If that drive fails, both are gone.
          </p>
        {/if}
      {:else}
        <button class="button" disabled={x.newer} onclick={() => (asking = "on")}>Turn on</button>
      {/if}
    </Row>
    {#if x.on}
      <Row
        name="Back up"
        effect="Right-click a clip and choose Back up, or take all your favorites. Sessions can't be backed up yet."
      >
        <p role="status">{progressText(x)}</p>
        {#if x.problem}<p class="warning">{x.problem}</p>{/if}
        {#if x.sending !== null}
          <div class="strip"><Strip label="Copying a clip" done={x.sending} /></div>
        {/if}
        <div class="buttons">
          <button class="button" disabled={!favorites.length} onclick={backUpFavorites}>
            Back up {favorites.length ? `${favorites.length} ` : ""}favorite{favorites.length === 1 ? "" : "s"}
          </button>
          {#if x.waiting || x.paused}
            <button class="button" onclick={() => attempt(() => api.pauseCopies(!x.paused))}>
              {x.paused ? "Continue" : "Pause"}
            </button>
          {/if}
          {#if x.waiting}
            <button class="button quiet" onclick={() => attempt(() => api.cancelBackUp(null))}>Cancel all</button>
          {/if}
          {#if x.problem}
            <button class="button quiet" onclick={() => attempt(api.retryCopies)}>Try again</button>
          {/if}
        </div>
      </Row>
    {/if}
  </div>
</section>

{#if x.on}
  <section class="group settle" style:--i={2}>
    <h2>Your copies</h2>
    <div>
      {#if problem}
        <p class="first">openclip can't look at your copies now.</p>
        <p class="muted">{problem}</p>
        <div class="buttons"><button class="button" onclick={looking.now}>Look again</button></div>
      {:else if !copies}
        <p class="first muted">Looking…</p>
      {:else}
        <ul>
          {#each copies.slice(0, room) as c (c.id)}
            <li class="copy">
              <div>
                <strong>{title(c)}{#if c.favorite}<span class="star" title="Favorite"> ★</span>{/if}</strong>
                <span class="mono muted">
                  {[c.game, day.format(new Date(c.recorded_at)), size(c.size_bytes), c.highlight && "highlight"]
                    .filter(Boolean)
                    .join(" / ")}
                </span>
              </div>
              {#if fetching?.id === c.id}
                <span class="mono muted">{Math.round(fetching.done * 100)}%</span>
                <button class="button quiet" onclick={() => attempt(api.cancelGetBack)}>Stop</button>
              {:else if c.here !== null}
                <span class="muted">On this computer</span>
              {:else if c.missing}
                <span class="muted">The video is missing</span>
              {:else}
                <button
                  class="button"
                  disabled={!!fetching}
                  aria-label={`Get ${title(c)} back`}
                  onclick={() => onfetch(c)}>Get it back</button
                >
              {/if}
            </li>
          {:else}
            <li class="muted">Nothing yet.</li>
          {/each}
        </ul>
        {#if copies.length > room}
          <button class="button quiet" onclick={() => (room += PAGE)}>Show more</button>
        {/if}
      {/if}
    </div>
  </section>
{/if}

<section class="group settle" style:--i={3}>
  <h2>Planned</h2>
  <ul>
    {#each planned as [name, what] (name)}
      <li>
        <strong>{name}</strong>
        <span class="muted">{what}</span>
      </li>
    {/each}
  </ul>
</section>

<style>
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 16px;
    margin-bottom: 32px;
  }
  h1 {
    font-size: 30px;
    line-height: 1.2;
  }
  .notice {
    max-width: 640px;
    margin-bottom: 24px;
    padding: 12px 16px;
    background: var(--amber-tint);
    border-radius: 12px;
  }
  .notice strong,
  .change,
  .star {
    color: var(--amber);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  p + .buttons,
  .notice .buttons,
  .strip + .buttons {
    margin-top: 12px;
  }
  .ask {
    max-width: 440px;
  }
  .folder {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 100%;
    gap: 16px;
  }
  .folder .mono {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .warning {
    max-width: 58ch;
    margin-top: 8px;
    color: var(--amber);
    font-size: 13px;
  }
  .strip {
    max-width: 320px;
    margin-top: 8px;
  }
  .first {
    padding-top: 9px;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: grid;
    grid-template-columns: 176px minmax(0, 1fr);
    gap: 4px 24px;
    padding: 14px 0;
  }
  li:first-child {
    padding-top: 10px;
  }
  li + li {
    border-top: 1px solid var(--hairline);
  }
  strong {
    font-weight: 550;
  }
  li .muted {
    font-size: 13px;
    line-height: 1.7;
  }
  .copy {
    display: flex;
    align-items: center;
    gap: 16px;
  }
  .copy div {
    display: grid;
    flex: 1;
    min-width: 0;
  }
  .copy strong,
  .copy .mono {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .copy .button {
    flex: none;
  }
  @media (max-width: 960px) {
    li:not(.copy) {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
