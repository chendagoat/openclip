<script module lang="ts">
  /** The shape of the last video, which the next one most likely has too. */
  let lastShape = 16 / 9;
</script>

<script lang="ts">
  import { onMount, untrack, type Snippet } from "svelte";
  import { api, type Cut, type Recording } from "./api";
  import Confirm from "./Confirm.svelte";
  import { discord } from "./effects";
  import { clock, displayTitle, size, timecode } from "./format";
  import Sounds from "./Sounds.svelte";
  import Star from "./Star.svelte";
  import Tool from "./Tool.svelte";
  import { clampEnd, clampStart, inside, snap, soundNote } from "./trim";
  import Volume from "./Volume.svelte";

  interface Props {
    recording: Recording;
    mediaUrl: string;
    canTrim: boolean;
    /** What a copy for Discord has to fit in, in megabytes. */
    limit: number;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    /** How far along this recording's copy for Discord is, from 0 to 1. */
    compressing?: number;
    /** A copy of another recording is being made. */
    busy: boolean;
    onlimit: (megabytes: number) => void;
    oncompress: (cut: Cut) => void;
    oncopy: (cut: Cut) => Promise<unknown>;
    /** `from` is the recording it was cut from, unless the player is being closed. */
    onsaved: (clip: Recording, from?: number) => void;
    ondeleted: (recording: Recording) => void;
    onclose: () => void;
    /** What openclip has to say, if anything. */
    message: Snippet;
  }
  let {
    recording,
    mediaUrl,
    canTrim,
    limit,
    attempt,
    compressing,
    busy,
    onlimit,
    oncompress,
    oncopy,
    onsaved,
    ondeleted,
    onclose,
    message,
  }: Props = $props();

  let dialog: HTMLDialogElement;
  let stage: HTMLElement;
  let track: HTMLElement;
  let video = $state<HTMLVideoElement>()!;
  let playButton: HTMLElement;
  let gameVolume = $state<Volume>();
  let microphoneVolume = $state<Volume>();
  const created = $derived(new Date(recording.created_at));
  const shownTitle = $derived(displayTitle(recording.title, created));
  let title = $state(untrack(() => shownTitle));
  const total = $derived(Math.max(1, recording.duration_ms));
  let start = $state(0);
  let end = $state(untrack(() => total));
  let now = $state(0);
  let playing = $state(false);
  let working = $state(false);
  let confirming = $state(false);
  let closing = $state(false);
  let unplayable = $state(false);
  /** The game and the microphone have a sound track each. */
  let split = $state(false);
  let levels = $state({ game: 1, microphone: 1 });
  /** They were changed once, and are played apart from the video from then on. */
  let apart = $state(false);
  /** The handle under the pointer right now. */
  let held = $state<"start" | "end">();
  /** Where the playhead was when it was taken. Handles are pulled towards it. */
  let mark = $state(0);
  let resume = false;
  let shape = $state(lastShape);
  /** When the picture on screen begins, and how long one lasts, in milliseconds. */
  let picture: number | undefined;
  let frame = 1000 / 60;
  /** Where to go once the video has arrived at the last place. */
  let next: number | undefined;
  let jumping = false;
  /** Whether the controls show. They fade while nobody does anything. */
  let awake = $state(true);
  let onControls = false;
  let sleep: ReturnType<typeof setTimeout>;

  const trimmed = $derived(start > 0 || end < total);
  const sound = $derived(canTrim ? soundNote(levels, split) : ""); // else only how loud it plays here
  const changed = $derived(trimmed || !!sound);
  const cutBytes = $derived((recording.size_bytes * (end - start)) / total);
  const plan = $derived(discord(end - start, recording.size_bytes, changed, limit));
  const second = $derived(
    [1, 5, 10, 30, 60, 300, 600, 1800].find((s) => total / 1000 / s <= 40) ?? 3600,
  );
  const percent = (ms: number) => `${(ms / total) * 100}%`;
  const cut = (): Cut => {
    const [from, to] = inside(start, end);
    const loud = canTrim ? $state.snapshot(levels) : { game: 1, microphone: 1 };
    return { startMs: from, endMs: to, levels: loud };
  };

  onMount(() => {
    dialog.showModal();
    watchPictures();
    // So Space plays, rather than typing in the title.
    playButton.querySelector("button")!.focus({ preventScroll: true, focusVisible: false } as FocusOptions);
    dialog.querySelector(".name")!.scrollLeft = 0; // opening it had put the cursor at the end
    wake();
    if (canTrim) api.isSplit(recording.id).then((found) => (split = found), () => {});
    return () => clearTimeout(sleep);
  });

  $effect(() => {
    if (!split) video.volume = levels.game;
    else if (levels.game < 1 || levels.microphone < 1) apart = true;
  });

  const place = () => Math.min(total, video.currentTime * 1000);
  function wake(after = 2200) {
    if (!awake && !jumping) now = place();
    awake = true;
    clearTimeout(sleep);
    sleep = setTimeout(rest, after);
  }
  function rest() {
    const typing = document.activeElement?.matches(".name");
    if (onControls || held || confirming || typing || unplayable) wake();
    else awake = false;
  }
  function moved(e: PointerEvent) {
    // Browsers also report a pointer that lies still, when something under it changes.
    if (e.movementX || e.movementY || e.type === "pointerdown") wake();
  }

  $effect(() => {
    if (!playing) return;
    // Reading the position every frame keeps the playhead gliding instead of hopping.
    let frame = requestAnimationFrame(function follow() {
      if (!jumping) {
        const at = place();
        if (awake) now = at; // nobody sees it otherwise
        if (trimmed && at >= end) {
          video.pause();
          seek(start);
        }
      }
      frame = requestAnimationFrame(follow);
    });
    return () => cancelAnimationFrame(frame);
  });

  /** Learns from the video as it plays where its pictures begin and how long they last. */
  function watchPictures() {
    if (!("requestVideoFrameCallback" in video)) return;
    const gaps: number[] = [];
    video.requestVideoFrameCallback(function shown(_, { mediaTime }) {
      const at = mediaTime * 1000;
      if (playing && picture !== undefined && at > picture && gaps.length < 21) {
        gaps.push(at - picture);
        frame = [...gaps].sort((a, b) => a - b)[gaps.length >> 1];
      }
      picture = at;
      video.requestVideoFrameCallback(shown);
    });
  }

  // One jump at a time, and each until its picture is drawn. While a handle is dragged, every new
  // one would otherwise replace the one before it unseen.
  function seek(ms: number) {
    now = Math.max(0, Math.min(total, ms));
    if (jumping) next = now;
    else jump(now);
  }
  function jump(ms: number) {
    jumping = true;
    next = undefined;
    video.currentTime = ms / 1000;
  }
  function arrived() {
    const onward = () => {
      clearTimeout(unseen);
      if (!jumping) return;
      jumping = false;
      if (next !== undefined) jump(next);
    };
    // The same picture as before isn't drawn again.
    const unseen = setTimeout(onward, 50);
    if ("requestVideoFrameCallback" in video) video.requestVideoFrameCallback(onward);
    else requestAnimationFrame(onward);
  }
  function step(frames: number) {
    video.pause();
    // The middle of a picture, so rounding can't end up in the one beside it.
    const from = jumping || picture === undefined ? now : picture + frame / 2;
    seek(from + frames * frame);
  }
  /** The picture on screen, if the video stands still on it. */
  const still = () => (video.paused && !jumping ? picture : undefined);
  function startHere() {
    start = clampStart(still() ?? now, end);
  }
  function endHere() {
    const at = still();
    end = clampEnd(at === undefined ? now : at + frame, start, total); // the one on screen stays in
  }
  function toggle() {
    if (!video.paused) return video.pause();
    if (now >= end - 50 || now < start) seek(start);
    video.play().catch(() => {});
  }
  /** Moves a handle and shows the first or the last picture that stays. */
  function move(which: "start" | "end", to: number) {
    if (which === "start") start = clampStart(to, end);
    else end = clampEnd(to, start, total);
    seek(which === "start" ? start + 1 : end - 1);
  }
  function drag(which: "start" | "end", input: HTMLInputElement) {
    const near = (8 / track.clientWidth) * total;
    move(which, snap(+input.value, [mark, which === "start" ? 0 : total], held ? near : 0));
    input.value = String(which === "start" ? start : end);
  }

  // Holding a handle freezes the picture on the exact frame. Letting go plays the new cut.
  function hold(which: "start" | "end") {
    held = which;
    mark = now;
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
    [start, end] = [0, total];
    levels = { game: 1, microphone: 1 };
  }

  function onkeydown(e: KeyboardEvent) {
    wake();
    const target = e.target as HTMLElement;
    if (e.key === "Escape" && confirming) {
      confirming = false;
      e.preventDefault();
      return;
    }
    if (confirming || (target instanceof HTMLInputElement && target.type === "text")) return;
    if (e.altKey || ((e.ctrlKey || e.metaKey) && !/^[cs]$/i.test(e.key))) return;
    const key = e.key.toLowerCase();
    const handle = target.dataset.handle as "start" | "end" | undefined;
    if (key === " " && !(target instanceof HTMLButtonElement)) {
      if (!e.repeat) toggle();
    }
    else if (key === "arrowleft" || key === "arrowright") {
      if (target.matches(".volume input")) return;
      const by = (key === "arrowleft" ? -1 : 1) * (e.shiftKey ? 1000 / frame : 1);
      if (handle) move(handle, (handle === "start" ? start : end) + by * frame);
      else step(by);
    } else if (e.repeat) return;
    else if (key === "i" && canTrim) startHere();
    else if (key === "o" && canTrim) endHere();
    else if (key === "r") reset();
    else if (key === "g" || (key === "m" && !split)) gameVolume?.toggle();
    else if (key === "m") microphoneVolume?.toggle();
    else if (key === "d" && canTrim) compress();
    else if (key === "c") copy();
    else if (key === "s" && canTrim) saveClip();
    else if (key === "f") fill();
    else if (key === "delete") ask();
    else return;
    e.preventDefault();
  }

  function fill() {
    attempt(() =>
      document.fullscreenElement ? document.exitFullscreen() : stage.requestFullscreen(),
    );
  }
  function close() {
    if (closing) return;
    closing = true;
    setTimeout(() => dialog?.close(), 160);
  }
  function ask() {
    video.pause();
    confirming = true;
  }

  function compress() {
    if (compressing !== undefined) api.cancelDiscordCopy();
    else if (plan.fits && !busy) oncompress(cut());
  }
  /** One at a time, because each of them writes a file. */
  async function write(job: () => Promise<unknown>) {
    if (working) return;
    working = true;
    await job();
    working = false;
  }
  const copy = () => write(() => oncopy(cut()));
  const saveClip = () =>
    write(async () => {
      if (!changed) return;
      const from = recording.id;
      await attempt(async () => {
        const clip = await api.trim(from, cut());
        onsaved(clip, closing ? undefined : from);
      });
    });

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

  const noSound = () =>
    attempt(() => Promise.reject("The sounds couldn't be told apart to play them. What you save has them as you set them."));

  function rename() {
    title = title.trim() || shownTitle;
    if (title !== shownTitle) attempt(() => api.rename(recording.id, title));
  }
</script>

<!-- Not on the dialog: a button that goes away takes the focus out of it. -->
<svelte:window {onkeydown} onpointerup={letGo} onpointercancel={letGo} />

{#snippet handle(which: "start" | "end", at: number)}
  <input
    class="handle"
    type="range"
    data-handle={which}
    aria-label={which === "start" ? "Trim start" : "Trim end"}
    aria-valuetext={timecode(at)}
    onpointerdown={() => hold(which)}
    ondblclick={() => move(which, which === "start" ? 0 : total)}
    min="0"
    max={total}
    step="1"
    value={at}
    oninput={(e) => drag(which, e.currentTarget)}
  />
  <div class={["grip", which, { held: held === which }]} style:left={percent(at)} aria-hidden="true">
    <span class="mono">{timecode(at)}</span>
  </div>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog
  bind:this={dialog}
  class={{ closing }}
  aria-label={shownTitle}
  style:--shape={shape}
  {onclose}
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={stage}
    class={["stage", { asleep: !awake, confirming }]}
    onpointermove={moved}
    onpointerdown={moved}
    onpointerleave={() => wake(500)}
    onfocusin={() => wake()}
  >
    <!-- svelte-ignore a11y_media_has_caption, a11y_autoplay -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <video
      bind:this={video}
      src={`${mediaUrl}/video/${recording.id}`}
      autoplay
      onclick={toggle}
      ondblclick={fill}
      onloadedmetadata={() => {
        if (video.videoHeight) shape = lastShape = video.videoWidth / video.videoHeight;
      }}
      onseeked={arrived}
      onplay={() => (playing = true)}
      onpause={() => (playing = false)}
      onerror={() => (unplayable = !confirming)}
    ></video>
    {#if apart}
      <Sounds {video} url={`${mediaUrl}/sound/${recording.id}`} {levels} onfail={noSound} />
    {/if}
    {#if unplayable}
      <p class="sorry">This computer can't play the video in here. The file itself is fine.</p>
    {/if}

    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="controls top"
      inert={confirming}
      onpointerenter={() => (onControls = true)}
      onpointerleave={() => (onControls = false)}
    >
      <input
        class="name editable"
        type="text"
        aria-label="Title"
        spellcheck="false"
        bind:value={title}
        onchange={rename}
        onkeydown={(e) => {
          if (e.key !== "Enter" && e.key !== "Escape") return;
          if (e.key === "Escape") title = shownTitle;
          e.preventDefault(); // or Esc would close the player
          e.currentTarget.blur();
        }}
      />
      <p class="mono facts">
        {created.toLocaleDateString([], {
          day: "numeric",
          month: "short",
          year: created.getFullYear() === new Date().getFullYear() ? undefined : "numeric",
        })}, {clock(created)} · {size(recording.size_bytes)}
      </p>
      <Star
        on={recording.favorite}
        onclick={() => attempt(() => api.setFavorite(recording.id, !recording.favorite))}
      />
      <Tool label="Delete" keys="Delete" tip="down-left" onclick={ask}>
        <svg viewBox="0 0 20 20" aria-hidden="true">
          <path d="M3.5 5.5h13M8 5.5v-2h4v2M5 5.5l.8 11h8.4l.8-11M8.5 8.5v5M11.5 8.5v5" />
        </svg>
      </Tool>
      <Tool label="Close" keys="Esc" tip="down-left" onclick={close}>
        <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M5 5l10 10M15 5L5 15" /></svg>
      </Tool>
    </div>

    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="controls bottom"
      inert={confirming}
      onpointerenter={() => (onControls = true)}
      onpointerleave={() => (onControls = false)}
    >
      <div class="track" bind:this={track}>
        <div class="rail" style:--second={percent(second * 1000)}></div>
        <div class={["kept", { held }]} style:left={percent(start)} style:right={percent(total - end)}></div>
        <input
          class="seek"
          type="range"
          aria-label="Position"
          aria-valuetext={timecode(now)}
          min="0"
          max={total}
          step="1"
          value={now}
          oninput={(e) => seek(+e.currentTarget.value)}
        />
        {#if held}
          <div class={["mark", { met: mark === (held === "start" ? start : end) }]} style:left={percent(mark)}></div>
        {/if}
        <div class="head" style:left={percent(now)}></div>
        {#if canTrim}
          {@render handle("start", start)}
          {@render handle("end", end)}
        {/if}
      </div>

      <div class="bar">
        <span bind:this={playButton}>
          <Tool label={playing ? "Pause" : "Play"} keys="Space" onclick={toggle}>
            <svg class="solid" viewBox="0 0 20 20" aria-hidden="true">
              {#if playing}
                <rect x="5" y="4" width="3.5" height="12" rx="1" />
                <rect x="11.5" y="4" width="3.5" height="12" rx="1" />
              {:else}
                <path d="M6.5 4.2v11.6a.6.6 0 0 0 .9.5l9-5.8a.6.6 0 0 0 0-1l-9-5.8a.6.6 0 0 0-.9.5z" />
              {/if}
            </svg>
          </Tool>
        </span>
        <p class="mono time">{timecode(now)} <span>/ {timecode(total)}</span></p>
        {#if changed}
          <p class="mono kept-note">
            {[trimmed && `${timecode(end - start)}, about ${size(cutBytes)}`, sound].filter(Boolean).join(", ")}
          </p>
          <Tool label="Undo all changes" keys="R" onclick={reset}>
            <svg viewBox="0 0 20 20" aria-hidden="true">
              <path d="M4 4v4.5h4.5M4.5 8.2a6.2 6.2 0 1 1-.6 3.8" />
            </svg>
          </Tool>
        {/if}
        <span class="room"></span>

        {#if split}
          <Volume bind:this={gameVolume} kind="game" keys="G" bind:level={levels.game} />
          <Volume bind:this={microphoneVolume} kind="microphone" keys="M" bind:level={levels.microphone} />
        {:else}
          <Volume bind:this={gameVolume} kind="everything" keys="M" bind:level={levels.game} />
        {/if}
        <i></i>
        {#if canTrim}
          <Tool
            label={compressing !== undefined
              ? "Stop compressing"
              : busy
                ? "Another one is still being compressed"
                : `Compress for Discord. ${plan.effect}`}
            keys={plan.fits && !busy ? "D" : ""}
            tip="up-left"
            changed={compressing !== undefined}
            disabled={compressing === undefined && (!plan.fits || busy)}
            onclick={compress}
          >
            {#if compressing !== undefined}
              <span class="mono" role="status">{Math.round(compressing * 100)}%</span>
            {:else}
              <svg viewBox="0 0 20 20" aria-hidden="true">
                <path d="M10 2.5v5M7.5 5.5L10 8l2.5-2.5M10 17.5v-5M7.5 14.5L10 12l2.5 2.5M3.5 10h13" />
              </svg>
            {/if}
          </Tool>
          <Tool
            label={limit === 10 ? "Fit it in 25 MB instead" : "Fit it in 10 MB instead"}
            tip="up-left"
            disabled={compressing !== undefined}
            onclick={() => onlimit(limit === 10 ? 25 : 10)}
          >
            <span class="mono">{limit} MB</span>
          </Tool>
        {/if}
        <Tool label="Copy file" keys="C" tip="up-left" disabled={working} onclick={copy}>
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <rect x="7" y="7" width="9.5" height="9.5" rx="2" />
            <path d="M4.5 13A1 1 0 0 1 3.5 12V5.5a2 2 0 0 1 2-2H12a1 1 0 0 1 1 1" />
          </svg>
        </Tool>
        {#if canTrim}
          <Tool
            label={changed ? "Save as a new clip. This one stays as it is" : "Save as a new clip, once you've changed something"}
            keys={changed ? "S" : ""}
            tip="up-left"
            main
            disabled={!changed || working}
            onclick={saveClip}
          >
            <svg viewBox="0 0 20 20" aria-hidden="true">
              <path d="M10 3v9M6.5 8.8L10 12.3l3.5-3.5M3.5 13v2a1.5 1.5 0 0 0 1.5 1.5h10a1.5 1.5 0 0 0 1.5-1.5v-2" />
            </svg>
          </Tool>
        {/if}
        <Tool label="Fill the screen" keys="F" tip="up-left" onclick={fill}>
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <path d="M4 8V4h4M12 4h4v4M16 12v4h-4M8 16H4v-4" />
          </svg>
        </Tool>
      </div>
    </div>

    {#if confirming}
      <div class="sure">
        <Confirm
          question={`Delete “${shownTitle}”?`}
          effect={`It frees ${size(recording.size_bytes)} and can't be brought back.`}
          keep="Keep it"
          go="Delete for good"
          onkeep={() => (confirming = false)}
          ongo={remove}
        />
      </div>
    {/if}
  </div>
  {@render message()}
</dialog>

<style>
  dialog {
    /* The video and nothing around it, as large as the window allows. */
    width: min(100vw - 48px, max(640px, (100vh - 48px) * var(--shape)));
    max-width: none;
    max-height: calc(100vh - 48px);
    padding: 0;
    overflow: visible;
    background: none;
    border: 0;
    color: var(--text);
    outline: none;
    transition:
      opacity 160ms var(--settle),
      transform 160ms var(--settle);
  }
  dialog[open] {
    animation: settle-in 420ms var(--settle);
  }
  dialog::backdrop {
    background: rgba(18, 16, 13, 0.86);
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
    aspect-ratio: var(--shape);
    width: 100%;
    min-height: 240px;
    max-height: calc(100vh - 48px);
    background: #12110f;
    border-radius: 12px;
    box-shadow: var(--shade);
  }
  .stage:fullscreen {
    max-height: none;
    border-radius: 0;
  }
  video {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    object-fit: contain;
    outline: none;
    transition: opacity 420ms var(--settle);
  }
  .confirming video {
    opacity: 0.35;
  }
  .sorry {
    position: absolute;
    left: 24px;
    top: 50%;
    max-width: 36ch;
  }
  .sure {
    position: absolute;
    top: 50%;
    left: 50%;
    width: min(400px, 100% - 48px);
    transform: translate(-50%, -50%);
  }

  /* Only their opacity changes, which costs the graphics card next to nothing during a game. */
  .controls {
    position: absolute;
    left: 0;
    right: 0;
    display: flex;
    text-shadow: 0 0 8px rgba(12, 10, 7, 0.7);
    transition: opacity 250ms var(--settle);
  }
  .asleep {
    cursor: none;
  }
  .asleep video {
    cursor: none;
  }
  .asleep .controls,
  .confirming .controls {
    opacity: 0;
    pointer-events: none;
    transition-duration: 600ms;
  }
  .top {
    top: 0;
    align-items: center;
    gap: 4px;
    padding: 12px 12px 40px 16px;
    background: linear-gradient(rgba(18, 16, 13, 0.78), transparent);
    border-radius: 12px 12px 0 0;
  }
  .bottom {
    bottom: 0;
    flex-direction: column;
    gap: 6px;
    padding: 48px 12px 10px;
    background: linear-gradient(transparent, rgba(18, 16, 13, 0.86) 60%);
    border-radius: 0 0 12px 12px;
  }
  .stage:fullscreen .controls {
    border-radius: 0;
  }
  .name {
    flex: 0 1 auto;
    min-width: 80px;
    field-sizing: content;
    padding: 2px 8px;
    font: 450 19px/1.3 var(--serif);
  }
  .name:not(:hover, :focus) {
    background-image: none;
  }
  .facts {
    flex: 1;
    min-width: 0;
    margin-left: 8px;
    overflow: hidden;
    opacity: 0.75;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bar {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .bar p {
    white-space: nowrap;
  }
  .bar i {
    width: 1px;
    height: 18px;
    margin: 0 6px;
    background: rgba(255, 244, 226, 0.2);
  }
  .room {
    flex: 1;
  }
  .solid {
    fill: currentColor !important;
    stroke: none !important;
  }
  .time {
    margin: 0 8px 0 4px;
  }
  .time span {
    opacity: 0.6;
  }
  .kept-note {
    min-width: 0;
    overflow: hidden;
    color: var(--amber);
    text-overflow: ellipsis;
  }

  .track {
    position: relative;
    height: 28px;
    margin: 0 10px;
  }
  .rail,
  .kept {
    position: absolute;
    inset: 9px 0;
    border-radius: 3px;
  }
  /* Marks along the film, one every second or so. */
  .rail {
    background: linear-gradient(to right, rgba(18, 16, 13, 0.55) 1px, transparent 1px) left / var(--second)
      100% repeat-x rgba(255, 244, 226, 0.24);
  }
  .kept {
    background: rgba(229, 169, 60, 0.5);
    border-radius: 0;
    transition: background-color 250ms var(--settle);
  }
  .kept.held {
    background: rgba(229, 169, 60, 0.7);
  }
  .head,
  .mark {
    position: absolute;
    top: 3px;
    bottom: 3px;
    width: 2px;
    margin-left: -1px;
    background: var(--text);
    border-radius: 1px;
    pointer-events: none;
  }
  .mark {
    background: rgba(255, 244, 226, 0.5);
  }
  .mark.met {
    top: -3px;
    bottom: -3px;
    background: var(--amber-lit);
  }
  /* Each input is one thumb wider than the track, so a thumb's middle marks its time. */
  .track input {
    position: absolute;
    top: 0;
    left: -7px;
    width: calc(100% + 14px);
    height: 28px;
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
    height: 28px;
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
    top: 3px;
    bottom: 3px;
    width: 8px;
    margin-left: -8px;
    background: var(--amber);
    border-radius: 4px 0 0 4px;
    pointer-events: none;
    transition:
      background-color 200ms var(--settle),
      box-shadow 250ms var(--settle),
      transform 250ms var(--settle);
  }
  .grip.end {
    margin-left: 0;
    border-radius: 0 4px 4px 0;
  }
  .handle:hover + .grip,
  .grip.held {
    background-color: var(--amber-lit);
    transform: scaleY(1.2);
  }
  .handle:focus-visible + .grip {
    box-shadow:
      0 0 0 2px #12110f,
      0 0 0 4px var(--amber);
  }
  .grip span {
    position: absolute;
    bottom: calc(100% + 8px);
    left: 50%;
    padding: 0 8px;
    background: var(--raised);
    border-radius: 6px;
    color: var(--amber);
    line-height: 22px;
    text-shadow: none;
    opacity: 0;
    transform: translateX(-50%);
    transition: opacity 200ms var(--settle);
  }
  .handle:hover + .grip span,
  .handle:focus-visible + .grip span,
  .grip.held span {
    opacity: 1;
  }

  @media (max-width: 860px) {
    dialog {
      width: calc(100vw - 24px);
    }
    .facts {
      visibility: hidden;
    }
    .time span {
      display: none;
    }
  }
</style>
