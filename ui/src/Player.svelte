<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { api, type Recording } from "./api";
  import Confirm from "./Confirm.svelte";
  import { clock, displayTitle, size, timecode } from "./format";
  import Keys from "./Keys.svelte";
  import Discord from "./Discord.svelte";
  import Star from "./Star.svelte";
  import TimeField from "./TimeField.svelte";

  interface Props {
    recording: Recording;
    mediaUrl: string;
    canTrim: boolean;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    /** How far along this recording's copy for Discord is, from 0 to 1. */
    copying?: number;
    /** A copy of another recording is being made. */
    copyBusy: boolean;
    oncopy: (start: number, end: number) => void;
    onsaved: (clip: Recording) => void;
    ondeleted: (recording: Recording) => void;
    onclose: () => void;
  }
  let {
    recording,
    mediaUrl,
    canTrim,
    attempt,
    copying,
    copyBusy,
    oncopy,
    onsaved,
    ondeleted,
    onclose,
  }: Props = $props();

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
  /** The handle under the pointer right now. */
  let held = $state<"start" | "end">();
  let resume = false;

  const total = $derived(Math.max(1, recording.duration_ms));
  // The handles move in tenths of a second, so their scale ends on one too.
  const stop = $derived(Math.ceil(total / 100) * 100);
  const trimmed = $derived(start > 0 || end < total);
  const cutBytes = $derived((recording.size_bytes * (end - start)) / total);
  const second = $derived(
    [1, 5, 10, 30, 60, 300, 600, 1800].find((s) => total / 1000 / s <= 40) ?? 3600,
  );
  const percent = (ms: number) => `${(ms / total) * 100}%`;

  onMount(() => {
    dialog.showModal();
    playButton.focus({ preventScroll: true, focusVisible: false } as FocusOptions); // so Space plays, rather than typing in the title
  });

  $effect(() => {
    if (!playing) return;
    // Reading the position every frame keeps the playhead gliding instead of hopping.
    let frame = requestAnimationFrame(function follow() {
      if (!video.seeking) {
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
    start = Math.round(Math.max(0, Math.min(value, end - 500)));
    seek(start);
  }
  function moveEnd(value: number) {
    end = Math.round(Math.min(total, Math.max(value, start + 500)));
    seek(end);
  }

  // Holding a handle freezes the picture on the exact frame. Letting go plays the new cut.
  function hold(which: "start" | "end") {
    held = which;
    resume = !video.paused;
    video.pause();
  }
  function letGo() {
    if (!held) return;
    if (resume) {
      seek(held === "end" ? Math.max(start, end - 1500) : start);
      video.play().catch(() => {});
    }
    held = undefined;
  }
  function reset() {
    start = 0;
    end = total;
  }

  function onkeydown(e: KeyboardEvent) {
    const target = e.target as HTMLElement;
    if (e.key === "Escape" && confirming) {
      confirming = false;
      e.preventDefault();
      return;
    }
    if (confirming || (target instanceof HTMLInputElement && target.type === "text")) return;
    const letter = e.ctrlKey || e.altKey || e.metaKey ? "" : e.key.toLowerCase();
    if (e.key === " " && !(target instanceof HTMLButtonElement)) toggle();
    else if (canTrim && letter === "i") moveStart(now);
    else if (canTrim && letter === "o") moveEnd(now);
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
    if (await attempt(() => api.remove(recording.id))) ondeleted(recording);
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

<svelte:window onpointerup={letGo} onpointercancel={letGo} />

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
  <div class={["stage", { dimmed: confirming }]}>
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

  <div class={["side", { asking: confirming }]}>
    <input
      class="name editable"
      type="text"
      aria-label="Title"
      spellcheck="false"
      bind:value={title}
      onchange={rename}
      onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
    />
    <dl class="mono">
      {#if canTrim}
        <dt>Start</dt>
        <dd><TimeField label="Start" value={start} changed={start > 0} onchange={moveStart} /></dd>
        <dt>End</dt>
        <dd><TimeField label="End" value={end} changed={end < total} onchange={moveEnd} /></dd>
        <dt>Length</dt>
        <dd>
          <TimeField
            label="Length"
            value={end - start}
            changed={trimmed}
            onchange={(ms) => moveEnd(start + ms)}
          />
        </dd>
      {:else}
        <dt>Length</dt>
        <dd>{timecode(recording.duration_ms)}</dd>
      {/if}
      <dt>Size</dt>
      <dd class={{ cut: trimmed }}>{trimmed ? `about ${size(cutBytes)}` : size(recording.size_bytes)}</dd>
      <dt>Made</dt>
      <dd>
        {created.toLocaleDateString([], {
          day: "numeric",
          month: "short",
          year: created.getFullYear() === new Date().getFullYear() ? undefined : "numeric",
        })},
        {clock(created)}
      </dd>
    </dl>
    <div class="keep">
      <Star
        on={recording.favorite}
        onclick={() => attempt(() => api.setFavorite(recording.id, !recording.favorite))}
      />
      <span class="muted">{recording.favorite ? "Favorite, always kept" : "Favorite"}</span>
    </div>

    {#if canTrim}
      <Discord
        length={end - start}
        bytes={recording.size_bytes}
        {trimmed}
        {copying}
        busy={copyBusy}
        onmake={() => oncopy(start, end)}
      />
    {/if}

    <div class="end">
      {#if confirming}
        <Confirm
          question={`Delete “${shownTitle}”?`}
          effect={`It frees ${size(recording.size_bytes)} and can't be brought back.`}
          keep="Keep it"
          go="Delete for good"
          onkeep={() => (confirming = false)}
          ongo={remove}
        />
      {:else}
        <button
          class="button quiet delete"
          onclick={() => {
            video.pause();
            confirming = true;
          }}>Delete recording</button
        >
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
      <div class="rail" style:--second={percent(second * 1000)}></div>
      <div class={["kept", { held }]} style:left={percent(start)} style:right={percent(total - end)}></div>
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
          onpointerdown={() => hold("start")}
          min="0"
          max={stop}
          step="100"
          value={start}
          oninput={(e) => {
            moveStart(+e.currentTarget.value);
            e.currentTarget.value = String(start);
          }}
        />
        <div class={["grip", { held: held === "start" }]} style:left={percent(start)} aria-hidden="true">
          <span class="mono">{timecode(start)}</span>
        </div>
        <input
          class="handle"
          type="range"
          aria-label="Trim end"
          aria-valuetext={timecode(end)}
          onpointerdown={() => hold("end")}
          min="0"
          max={stop}
          step="100"
          value={end}
          oninput={(e) => {
            moveEnd(+e.currentTarget.value);
            e.currentTarget.value = String(end);
          }}
        />
        <div class={["grip", { held: held === "end" }]} style:left={percent(end)} aria-hidden="true">
          <span class="mono">{timecode(end)}</span>
        </div>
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
    <p class="plan muted">
      {#if trimmed}
        The part in amber becomes a new clip. This one stays as it is.
      {:else if canTrim}
        <Keys keys="I" /> starts the cut here, <Keys keys="O" /> ends it, <Keys keys="Space" /> plays.
      {/if}
    </p>
    {#if trimmed}
      <button class="button quiet" onclick={reset}>Undo cut</button>
    {/if}
    <button class="button" onclick={close}>Close <Keys keys="Esc" /></button>
    {#if canTrim}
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
  .stage video {
    transition: opacity 420ms var(--settle);
  }
  .dimmed video {
    opacity: 0.35;
  }

  .name {
    flex: none;
    width: calc(100% + 8px);
    margin-left: -8px;
    padding: 4px 8px;
    font: 450 22px/1.3 var(--serif);
  }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    align-items: baseline;
    gap: 2px 8px;
    margin: 16px 0 12px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    line-height: 26px;
    transition: color 250ms var(--settle);
  }
  /* In line with the text inside the fields. */
  dd:not(:has(input)) {
    padding-left: 9px;
  }
  .cut {
    color: var(--amber);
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
  .delete {
    margin-left: -16px;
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
  /* Marks along the film, one every second or so. */
  .rail {
    background: linear-gradient(to right, rgba(255, 236, 204, 0.13) 1px, transparent 1px) left
      bottom / var(--second) 8px repeat-x var(--pressed);
  }
  .kept {
    background: var(--amber-tint);
    border-block: 1px solid var(--hairline-warm);
    border-radius: 0;
    transition:
      left 320ms var(--settle),
      right 320ms var(--settle),
      background-color 250ms var(--settle);
  }
  .kept.held {
    background: rgba(229, 169, 60, 0.2);
    transition: background-color 250ms var(--settle);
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
    pointer-events: auto;
    cursor: ew-resize;
  }
  /* What a handle looks like. The input over it does the work. */
  .grip {
    position: absolute;
    top: 4px;
    bottom: 4px;
    width: 14px;
    margin-left: -7px;
    background: linear-gradient(var(--on-amber), var(--on-amber)) center / 2px 12px no-repeat
      var(--amber);
    border-radius: 5px;
    pointer-events: none;
    transition:
      left 320ms var(--settle),
      background-color 200ms var(--settle),
      box-shadow 250ms var(--settle),
      transform 250ms var(--settle);
  }
  .handle:hover + .grip {
    background-color: var(--amber-lit);
    transform: scaleY(1.14);
  }
  .handle:focus-visible + .grip {
    box-shadow:
      0 0 0 2px var(--surface),
      0 0 0 4px var(--amber);
  }
  .grip.held.held {
    background-color: var(--amber-lit);
    box-shadow: 0 0 0 5px rgba(229, 169, 60, 0.16);
    transform: scale(1.14, 1.2);
    transition:
      background-color 200ms var(--settle),
      box-shadow 250ms var(--settle),
      transform 250ms var(--settle);
  }
  .grip span {
    position: absolute;
    bottom: calc(100% + 10px);
    left: 50%;
    padding: 0 8px;
    background: var(--raised);
    border: 1px solid var(--hairline-warm);
    border-radius: 6px;
    color: var(--amber);
    line-height: 22px;
    opacity: 0;
    transform: translate(-50%, 4px);
    transition:
      opacity 200ms var(--settle),
      transform 250ms var(--settle);
  }
  .handle:hover + .grip span,
  .handle:focus-visible + .grip span,
  .grip.held span {
    opacity: 1;
    transform: translate(-50%, 0);
  }

  .foot {
    min-height: 40px;
  }
  .foot .mono {
    font-size: 13px;
  }
  .plan {
    flex: 1;
    min-width: 0;
    padding: 0 16px;
    font-size: 13px;
    line-height: 1.5;
  }

  @media (max-width: 960px) {
    dialog {
      width: calc(100vw - 24px);
      max-height: calc(100vh - 24px);
    }
    dialog[open] {
      grid-template-columns: minmax(0, 1fr) 208px;
      gap: 8px 16px;
    }
    dl {
      margin: 8px 0 4px;
    }
    /* A small window has no room for both the details and the question. */
    .asking dl,
    .asking .keep {
      display: none;
    }
  }
</style>
