<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { api, type Recording } from "./api";
  import { clock, displayTitle, size, timecode } from "./format";
  import Star from "./Star.svelte";

  interface Props {
    recording: Recording;
    mediaUrl: string;
    canTrim: boolean;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    onsaved: (clip: Recording) => void;
    onclose: () => void;
  }
  let { recording, mediaUrl, canTrim, attempt, onsaved, onclose }: Props = $props();

  let dialog: HTMLDialogElement;
  let video: HTMLVideoElement;
  let playButton: HTMLButtonElement;
  const created = $derived(new Date(recording.created_at));
  const shownTitle = $derived(displayTitle(recording.title, created));
  let title = $state(untrack(() => shownTitle));
  let start = $state(0);
  let end = $state(untrack(() => recording.duration_ms));
  let now = $state(0);
  let playing = $state(false);
  let muted = $state(false);
  let saving = $state(false);
  let confirming = $state(false);
  let closing = $state(false);
  let unplayable = $state(false);

  const total = $derived(Math.max(1, recording.duration_ms));
  // The handles move in tenths of a second, so their scale ends on one too.
  const stop = $derived(Math.ceil(total / 100) * 100);
  const trimmed = $derived(start > 0 || end < total);
  const percent = (ms: number) => `${(ms / total) * 100}%`;

  onMount(() => {
    dialog.showModal();
    playButton.focus({ preventScroll: true, focusVisible: false } as FocusOptions); // so Space plays, rather than typing in the title
    // Reading the position every frame keeps the playhead gliding instead of hopping.
    let frame = requestAnimationFrame(function follow() {
      if (playing && !video.seeking) {
        now = Math.min(total, video.currentTime * 1000);
        if (trimmed && now >= end) {
          video.pause();
          seek(start);
        }
      }
      frame = requestAnimationFrame(follow);
    });
    return () => cancelAnimationFrame(frame);
  });

  function seek(ms: number) {
    now = Math.max(0, Math.min(total, ms));
    video.currentTime = now / 1000;
  }
  function toggle() {
    if (!video.paused) return video.pause();
    if (now >= end - 50 || now < start) seek(start);
    video.play().catch(() => {});
  }
  // The handles stop half a second apart, so there is always something left to save.
  function moveStart(value: number) {
    start = Math.max(0, Math.min(value, end - 500));
    seek(start);
  }
  function moveEnd(value: number) {
    end = Math.min(total, Math.max(value, start + 500));
    seek(end);
  }

  function onkeydown(e: KeyboardEvent) {
    const target = e.target as HTMLElement;
    if (target instanceof HTMLInputElement && target.type === "text") return;
    if (e.key === " " && !(target instanceof HTMLButtonElement)) toggle();
    else if (target instanceof HTMLInputElement) return;
    else if (e.key === "ArrowLeft") seek(now - 1000);
    else if (e.key === "ArrowRight") seek(now + 1000);
    else return;
    e.preventDefault();
  }

  function close() {
    closing = true;
    setTimeout(() => dialog.close(), 160);
  }

  async function saveTrim() {
    saving = true;
    let clip: Recording | undefined;
    await attempt(async () => (clip = await api.trim(recording.id, start, end)));
    saving = false;
    if (clip) onsaved(clip);
  }

  async function remove() {
    // Windows can't delete a file that is still being played.
    video.removeAttribute("src");
    video.load();
    if (await attempt(() => api.remove(recording.id))) onclose();
    else {
      confirming = false;
      video.src = `${mediaUrl}/video/${recording.id}`;
    }
  }

  function rename() {
    title = title.trim() || shownTitle;
    if (title !== shownTitle) attempt(() => api.rename(recording.id, title));
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog
  bind:this={dialog}
  class={{ closing }}
  aria-label={shownTitle}
  {onclose}
  {onkeydown}
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
>
  <div class="stage">
    <!-- svelte-ignore a11y_media_has_caption, a11y_autoplay -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <video
      bind:this={video}
      src={`${mediaUrl}/video/${recording.id}`}
      autoplay
      bind:muted
      onclick={toggle}
      onplay={() => (playing = true)}
      onpause={() => (playing = false)}
      onerror={() => (unplayable = !confirming)}
    ></video>
    {#if unplayable}
      <p>This computer can't play the video in here. The file itself is fine.</p>
    {/if}
  </div>

  <div class="side">
    <input
      class="name"
      type="text"
      aria-label="Title"
      spellcheck="false"
      bind:value={title}
      onchange={rename}
      onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
    />
    <dl class="mono">
      <dt>Made</dt>
      <dd>
        {created.toLocaleDateString([], { day: "numeric", month: "short", year: "numeric" })},
        {clock(created)}
      </dd>
      <dt>Length</dt>
      <dd>{timecode(recording.duration_ms)}</dd>
      <dt>Size</dt>
      <dd>{size(recording.size_bytes)}</dd>
    </dl>
    <div class="keep">
      <Star
        on={recording.favorite}
        onclick={() => attempt(() => api.setFavorite(recording.id, !recording.favorite))}
      />
      <span class="muted">{recording.favorite ? "Stays when space runs low" : "Favorite"}</span>
    </div>

    <div class="end">
      {#if confirming}
        <p>Delete this recording? It can't be brought back.</p>
        <div class="pair">
          <button class="button" onclick={remove}>Delete</button>
          <button class="button quiet" onclick={() => (confirming = false)}>Keep it</button>
        </div>
      {:else}
        <div class="pair">
          <button class="button" onclick={close}>Close</button>
          <button class="button quiet" onclick={() => (confirming = true)}>Delete</button>
        </div>
      {/if}
    </div>
  </div>

  <div class="deck">
    <button
      bind:this={playButton}
      class="button round"
      aria-label={playing ? "Pause" : "Play"}
      onclick={toggle}
    >
      <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true" fill="currentColor">
        {#if playing}
          <rect x="5" y="4" width="3.5" height="12" rx="1" />
          <rect x="11.5" y="4" width="3.5" height="12" rx="1" />
        {:else}
          <path d="M6.5 4.2v11.6a.6.6 0 0 0 .9.5l9-5.8a.6.6 0 0 0 0-1l-9-5.8a.6.6 0 0 0-.9.5z" />
        {/if}
      </svg>
    </button>

    <div class="track">
      <div class="rail"></div>
      <div class="kept" style:left={percent(start)} style:right={percent(total - end)}></div>
      <input
        class="seek"
        type="range"
        aria-label="Position"
        min="0"
        max={stop}
        step="100"
        value={now}
        oninput={(e) => seek(+e.currentTarget.value)}
      />
      <div class="head" style:left={percent(now)}></div>
      {#if canTrim}
        <input
          class="handle"
          type="range"
          aria-label="Trim start"
          aria-valuetext={timecode(start)}
          min="0"
          max={stop}
          step="100"
          value={start}
          oninput={(e) => {
            moveStart(+e.currentTarget.value);
            e.currentTarget.value = String(start);
          }}
        />
        <input
          class="handle"
          type="range"
          aria-label="Trim end"
          aria-valuetext={timecode(end)}
          min="0"
          max={stop}
          step="100"
          value={end}
          oninput={(e) => {
            moveEnd(+e.currentTarget.value);
            e.currentTarget.value = String(end);
          }}
        />
      {/if}
    </div>

    <button
      class="button quiet round"
      aria-label={muted ? "Turn sound on" : "Turn sound off"}
      onclick={() => (muted = !muted)}
    >
      <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
        <path d="M3 8v4h3l4 3.5v-11L6 8z" fill="currentColor" />
        <path
          d={muted ? "M13 8l4 4m0-4l-4 4" : "M13 7.5a3.5 3.5 0 0 1 0 5M15 5.2a6.5 6.5 0 0 1 0 9.6"}
          fill="none"
          stroke="currentColor"
          stroke-width="1.5"
          stroke-linecap="round"
        />
      </svg>
    </button>
    <button
      class="button quiet round"
      aria-label="Fill the screen"
      onclick={() => attempt(() => video.requestFullscreen())}
    >
      <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
        <path
          d="M4 8V4h4M12 4h4v4M16 12v4h-4M8 16H4v-4"
          fill="none"
          stroke="currentColor"
          stroke-width="1.5"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </svg>
    </button>
  </div>

  <div class="foot">
    <p class="mono">
      {timecode(now)} <span class="muted">/ {timecode(total)}</span>
    </p>
    {#if canTrim}
      <p class={["mono range", { on: trimmed }]}>
        {#if trimmed}
          {timecode(start)} to {timecode(end)}, {timecode(end - start)} long
        {:else}
          Drag either end to trim
        {/if}
      </p>
      <button class="button main" disabled={!trimmed || saving} onclick={saveTrim}>
        {saving ? "Saving…" : "Save as new clip"}
      </button>
    {/if}
  </div>
</dialog>

<style>
  dialog {
    width: min(1240px, 100vw - 48px);
    max-width: none;
    max-height: calc(100vh - 48px);
    padding: 16px;
    background: var(--surface);
    border: 1px solid var(--hairline);
    border-radius: 16px;
    box-shadow: var(--shade);
    color: var(--text);
    outline: none;
    transition:
      opacity 160ms var(--settle),
      transform 160ms var(--settle);
  }
  dialog[open] {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 232px;
    gap: 16px 24px;
    animation: settle-in 420ms var(--settle);
  }
  dialog::backdrop {
    background: rgba(18, 16, 13, 0.76);
    animation: dim 420ms var(--settle);
    transition: opacity 160ms var(--settle);
  }
  dialog.closing {
    opacity: 0;
    transform: translateY(8px);
  }
  dialog.closing::backdrop {
    opacity: 0;
  }
  @keyframes dim {
    from {
      opacity: 0;
    }
  }

  .stage {
    position: relative;
    aspect-ratio: 16 / 9;
    width: 100%;
    max-height: calc(100vh - 232px);
  }
  video {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    background: #12110f;
    border-radius: 10px;
    object-fit: contain;
    outline: none;
  }
  .stage p {
    position: absolute;
    left: 24px;
    bottom: 24px;
    max-width: 36ch;
  }

  .side {
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: 8px 8px 0 0;
  }
  .name {
    width: calc(100% + 16px);
    margin: 0 -8px;
    padding: 4px 8px;
    background: transparent;
    border: 1px solid transparent;
    border-radius: 8px;
    font: 450 22px/1.3 var(--serif);
    text-overflow: ellipsis;
    user-select: text;
    transition:
      background-color 250ms var(--settle),
      border-color 250ms var(--settle),
      box-shadow 250ms var(--settle);
  }
  .name:hover {
    background: var(--raised);
  }
  .name:focus {
    background: var(--pressed);
    border-color: var(--hairline-warm);
    box-shadow: 0 0 0 4px rgba(229, 169, 60, 0.07);
    outline-color: transparent;
  }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 6px 16px;
    margin: 16px 0;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
  .keep {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-left: -8px;
  }
  .end {
    margin-top: auto;
  }
  .end p {
    margin-bottom: 12px;
  }
  .pair {
    display: flex;
    gap: 8px;
  }

  .deck,
  .foot {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .round {
    flex: none;
    width: 40px;
    padding: 0;
  }
  .track {
    position: relative;
    flex: 1;
    height: 40px;
    margin: 0 16px;
  }
  .rail,
  .kept {
    position: absolute;
    inset: 4px 0;
    border-radius: 6px;
  }
  .rail {
    background: var(--pressed);
  }
  .kept {
    background: var(--amber-tint);
    border-block: 1px solid var(--hairline-warm);
    border-radius: 0;
  }
  .head {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    margin-left: -1px;
    background: var(--text);
    border-radius: 1px;
    pointer-events: none;
  }
  /* Each input is one thumb wider than the track, so a thumb's middle marks its time. */
  .track input {
    position: absolute;
    top: 0;
    left: -7px;
    width: calc(100% + 14px);
    height: 40px;
    margin: 0;
    appearance: none;
    background: none;
    border-radius: 8px;
    cursor: pointer;
  }
  .track input::-webkit-slider-runnable-track {
    background: none;
  }
  .track input::-webkit-slider-thumb {
    appearance: none;
    width: 14px;
    height: 32px;
    background: transparent;
    border: 0;
  }
  .track .handle {
    pointer-events: none;
    outline: none;
  }
  .track .handle::-webkit-slider-thumb {
    background: linear-gradient(var(--on-amber), var(--on-amber)) center / 2px 12px no-repeat
      var(--amber);
    border-radius: 5px;
    pointer-events: auto;
    cursor: ew-resize;
    transition:
      background-color 200ms var(--settle),
      box-shadow 250ms var(--settle),
      transform 200ms var(--settle);
  }
  .track .handle::-webkit-slider-thumb:hover {
    background-color: var(--amber-lit);
    transform: scaleY(1.12);
  }
  .track .handle::-webkit-slider-thumb:active {
    transform: scaleY(0.96);
  }
  .track .handle:focus-visible::-webkit-slider-thumb {
    box-shadow:
      0 0 0 2px var(--surface),
      0 0 0 4px var(--amber);
  }

  .foot {
    min-height: 40px;
    gap: 24px;
  }
  .foot .mono {
    font-size: 13px;
  }
  .range {
    margin-left: auto;
    color: var(--muted);
    transition: color 250ms var(--settle);
  }
  .range.on {
    color: var(--amber);
  }

  @media (max-width: 960px) {
    dialog {
      width: calc(100vw - 24px);
      max-height: calc(100vh - 24px);
    }
    dialog[open] {
      grid-template-columns: minmax(0, 1fr) 192px;
      gap: 8px 16px;
    }
  }
</style>
