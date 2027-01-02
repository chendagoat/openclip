<script module lang="ts">
  /** The shape of the last video, which the next one most likely has too. */
  let lastShape = 16 / 9;
  /** How fast they are watched, until the window closes. */
  let lastSpeed = 1;
  /** Cuts that weren't saved, by recording, until the window closes. */
  const unsaved = new Map<number, Edit>();
</script>

<script lang="ts">
  import { onMount, untrack, type Snippet } from "svelte";
  import { api, type Cut, type Recording } from "./api";
  import DeleteQuestion from "./DeleteQuestion.svelte";
  import Discord from "./Discord.svelte";
  import { discord } from "./effects";
  import { clock, displayTitle, size, timecode } from "./format";
  import Keys from "./Keys.svelte";
  import Sounds from "./Sounds.svelte";
  import Star from "./Star.svelte";
  import TimeField from "./TimeField.svelte";
  import Tool from "./Tool.svelte";
  import { clampEnd, clampStart, inside, snap, soundNote, typed } from "./trim";
  import Volume from "./Volume.svelte";
  import { faster, nextSpeed, sameEdit, type Edit } from "./watching";

  interface Props {
    recording: Recording;
    mediaUrl: string;
    canTrim: boolean;
    /** An extension is on, so there may be a copy. */
    extension: boolean;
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
    onsaved: (clip: Recording) => void;
    /** `next` is what to show in its place, unless the player is being closed. */
    ondeleted: (recording: Recording, next?: number) => void;
    /** The recordings beside this one, if it was opened from a list. */
    before?: number;
    after?: number;
    ongo: (id: number) => void;
    onclose: () => void;
    /** What openclip has to say, if anything. */
    message: Snippet;
  }
  let {
    recording,
    mediaUrl,
    canTrim,
    extension,
    limit,
    attempt,
    compressing,
    busy,
    onlimit,
    oncompress,
    oncopy,
    onsaved,
    ondeleted,
    before,
    after,
    ongo,
    onclose,
    message,
  }: Props = $props();

  let dialog: HTMLDialogElement;
  let sheet: HTMLElement;
  let track: HTMLElement;
  let video = $state<HTMLVideoElement>()!;
  let playButton: HTMLButtonElement;
  let gameVolume = $state<Volume>();
  let microphoneVolume = $state<Volume>();
  const created = $derived(new Date(recording.created_at));
  const shownTitle = $derived(displayTitle(recording.title, created));
  let title = $state(untrack(() => shownTitle));
  const total = $derived(Math.max(1, recording.duration_ms));
  const id = untrack(() => recording.id); // the player is a new one for each recording
  const left = unsaved.get(id);
  let start = $state(left?.start ?? 0);
  let end = $state(left?.end ?? untrack(() => total));
  /** A cut from earlier is back, and hasn't been undone. */
  let back = $state(!!left);
  let now = $state(0);
  let playing = $state(false);
  /** The file that is being written. */
  let working = $state<"clip" | "copy">();
  let confirming = $state(false);
  let closing = $state(false);
  let unplayable = $state(false);
  /** The game and the microphone have a sound track each. */
  let split = $state(false);
  let levels = $state(left ? { ...left.levels } : { game: 1, microphone: 1 });
  let speed = $state(lastSpeed);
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
  /** The browser tells when each picture is drawn. */
  let pictures = false;
  /** Where to go once the video has arrived at the last place. */
  let next: number | undefined;
  let jumping = false;
  let full = $state(false);
  /** Whether the controls show. With the screen filled they fade while nobody does anything. */
  let awake = $state(true);
  let onControls = false;
  let sleep: ReturnType<typeof setTimeout>;

  const trimmed = $derived(start > 0 || end < total);
  const sound = $derived(canTrim ? soundNote(levels, split) : ""); // else only how loud it plays here
  const changed = $derived(trimmed || !!sound);
  const cutBytes = $derived((recording.size_bytes * (end - start)) / total);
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
    playButton.focus({ preventScroll: true, focusVisible: false } as FocusOptions);
    dialog.querySelector(".name")!.scrollLeft = 0; // opening it had put the cursor at the end
    if (start) seek(start);
    if (canTrim) api.isSplit(recording.id).then((found) => (split = found), () => {});
    const player = video;
    return () => {
      clearTimeout(sleep);
      // Otherwise it may keep its pictures in memory long after the player was closed.
      player.removeAttribute("src");
      player.load();
    };
  });

  $effect(() => {
    if (!split) video.volume = levels.game;
    else if (levels.game < 1 || levels.microphone < 1) apart = true;
  });

  $effect(() => {
    // Loading another file goes back to the default one.
    video.defaultPlaybackRate = video.playbackRate = lastSpeed = speed;
  });

  const edit = (): Edit => ({ start, end, levels: $state.snapshot(levels) });
  $effect(() => {
    if (changed) unsaved.set(id, edit());
    else unsaved.delete(id);
  });

  const place = () => Math.min(total, video.currentTime * 1000);
  function wake(after = 2200) {
    if (!awake && !jumping) now = place();
    awake = true;
    clearTimeout(sleep);
    if (full) sleep = setTimeout(rest, after);
  }
  function rest() {
    if (onControls || held || unplayable) wake();
    else awake = false;
  }
  function moved(e: PointerEvent) {
    // Browsers also report a pointer that lies still, when something under it changes.
    if (e.movementX || e.movementY || e.type === "pointerdown") wake();
  }

  $effect(() => {
    // The end of the cut must not be missed, so this looks more often than the browser tells.
    if (!playing || (pictures && !trimmed)) return;
    let frame = requestAnimationFrame(function follow() {
      if (!jumping) {
        const at = place();
        if (awake && !pictures) now = at; // nobody sees it otherwise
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
    pictures = true;
    const gaps: number[] = [];
    video.requestVideoFrameCallback(function shown(_, { mediaTime }) {
      const at = mediaTime * 1000;
      // Faster than they were recorded, some pictures are left out.
      if (playing && video.playbackRate <= 1 && picture !== undefined && at > picture && gaps.length < 21) {
        gaps.push(at - picture);
        frame = [...gaps].sort((a, b) => a - b)[gaps.length >> 1];
      }
      picture = at;
      // Once for each picture, and not for each time the screen is drawn.
      if (playing && awake && !jumping) now = Math.min(total, at);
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
    next = undefined;
    // Nothing has loaded yet, so it begins there and never says that it has arrived.
    jumping = video.readyState > 0;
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
  function type(which: "start" | "end", to: number) {
    [start, end] = typed(which, to, start, end, total);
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
    back = false;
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
    const control = handle || target.matches(".volume input"); // has its own use for some keys
    if (key === " " && !(target instanceof HTMLButtonElement)) {
      if (!e.repeat) toggle();
    }
    else if (key === "arrowleft" || key === "arrowright") {
      if (target.matches(".volume input")) return;
      const by = (key === "arrowleft" ? -1 : 1) * (e.shiftKey ? 1000 / frame : 1);
      if (handle) move(handle, (handle === "start" ? start : end) + by * frame);
      else step(by);
    } else if (key === "j" || key === "l") seek(now + (key === "j" ? -10_000 : 10_000));
    else if (e.repeat) return;
    else if (key === "home" && !control) seek(start);
    else if (key === "end" && !control) {
      video.pause();
      seek(end - 1);
    } else if (key === "pageup") before !== undefined && ongo(before);
    else if (key === "pagedown") after !== undefined && ongo(after);
    else if (key === ">") speed = faster(speed, 1);
    else if (key === "<") speed = faster(speed, -1);
    else if (key === "b") star();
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

  /** A click leaves the focus on its button, and Space would then press that again. */
  function clicked(e: MouseEvent) {
    const button = (e.target as Element).closest("button");
    if (!e.detail || !button || button.ariaHasPopup || confirming) return; // no detail: from the keyboard
    playButton.focus({ preventScroll: true, focusVisible: false } as FocusOptions);
  }
  const star = () => attempt(() => api.setFavorite(recording.id, !recording.favorite));
  function fill() {
    if (confirming) return;
    attempt(() =>
      document.fullscreenElement ? document.exitFullscreen() : sheet.requestFullscreen(),
    );
  }
  function close() {
    if (closing) return;
    closing = true;
    setTimeout(() => dialog?.close(), 160);
  }
  async function ask() {
    video.pause();
    if (full) await document.exitFullscreen().catch(() => {}); // the question is beside the video
    confirming = true;
  }

  function compress() {
    if (compressing !== undefined) {
      if (!full) api.cancelDiscordCopy(); // there is no button for it then
    } else if (discord(end - start, recording.size_bytes, changed, limit).fits && !busy) oncompress(cut());
  }
  /** One at a time, because each of them writes a file. */
  async function write(what: "clip" | "copy", job: () => Promise<unknown>) {
    if (working) return;
    working = what;
    await job();
    working = undefined;
  }
  const copy = () => write("copy", () => oncopy(cut()));
  const saveClip = () =>
    write("clip", async () => {
      if (!changed) return;
      const saving = edit();
      await attempt(async () => {
        const clip = await api.trim(id, cut());
        if (sameEdit(saving, unsaved.get(id))) {
          // Ready for the next cut, with the sounds as they were set. There may be no player any more.
          unsaved.delete(id);
          if (trimmed) [start, end, back] = [0, total, false];
          else reset();
        }
        onsaved(clip);
      });
    });

  async function remove() {
    const it = recording; // it leaves the list before the answer comes
    const then = after ?? before;
    // Windows can't delete a file that is still being played.
    video.removeAttribute("src");
    video.load();
    if (await attempt(() => api.remove(it.id))) ondeleted(it, closing ? undefined : then);
    else {
      confirming = false;
      video.src = `${mediaUrl}/video/${it.id}`;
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
<svelte:document
  onfullscreenchange={() => {
    full = !!document.fullscreenElement;
    onControls = false;
    wake();
  }}
/>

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
  <div class={["grip", { held: held === which }]} style:left={percent(at)} aria-hidden="true">
    <span class="mono">{timecode(at)}</span>
  </div>
{/snippet}

{#snippet beside(label: string, keys: string, to: number | undefined, arrow: string)}
  <Tool {label} {keys} left disabled={to === undefined} onclick={() => to !== undefined && ongo(to)}>
    <svg viewBox="0 0 20 20" aria-hidden="true"><path d={arrow} /></svg>
  </Tool>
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
  <!-- A dialog can't fill the screen by itself, so this does. -->
  <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
  <div
    bind:this={sheet}
    class={["sheet", { asleep: full && !awake }]}
    onpointermove={moved}
    onpointerdown={moved}
    onclick={clicked}
  >
    <div class={["stage", { dimmed: confirming }]}>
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
        onemptied={() => {
          jumping = false;
          next = undefined;
        }}
        onplay={() => (playing = true)}
        onpause={() => {
          playing = false;
          if (!jumping) now = place();
        }}
        onerror={() => (unplayable = !confirming)}
      ></video>
      {#if apart}
        <Sounds {video} url={`${mediaUrl}/sound/${recording.id}`} {levels} onfail={noSound} />
      {/if}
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
        onkeydown={(e) => {
          if (e.key !== "Enter" && e.key !== "Escape") return;
          if (e.key === "Escape") title = shownTitle;
          e.preventDefault(); // or Esc would close the player
          e.currentTarget.blur();
        }}
      />
      <dl class="mono">
        {#if canTrim}
          <dt>Start</dt>
          <dd>
            <TimeField label="Start" value={start} changed={start > 0} onchange={(ms) => type("start", ms)} />
          </dd>
          <dt>End</dt>
          <dd><TimeField label="End" value={end} changed={end < total} onchange={(ms) => type("end", ms)} /></dd>
          <dt>Length</dt>
          <dd>
            <TimeField
              label="Length"
              value={end - start}
              changed={trimmed}
              onchange={(ms) => move("end", start + ms)}
            />
          </dd>
        {:else}
          <dt>Length</dt>
          <dd>{timecode(total)}</dd>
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
          name={shownTitle}
          key="B"
          onclick={star}
        />
        <span class="muted">{recording.favorite ? "Favorite, always kept" : "Favorite"}</span>
      </div>

      <div class="copies">
        {#if canTrim}
          <Discord
            length={end - start}
            bytes={recording.size_bytes}
            {changed}
            {limit}
            {compressing}
            {busy}
            onmake={compress}
            {onlimit}
          />
        {/if}
        <button class="button" title="Or press C" disabled={!!working} onclick={copy}>
          {working === "copy" ? "Copying" : "Copy file"}
        </button>
      </div>

      <div class="end">
        {#if confirming}
          <DeleteQuestion {recording} {extension} onkeep={() => (confirming = false)} ongo={remove} />
        {:else}
          <button class="button quiet delete" title="Or press Delete" onclick={ask}>Delete recording</button>
        {/if}
      </div>
    </div>

    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="deck"
      inert={confirming}
      onpointerenter={() => (onControls = true)}
      onpointerleave={() => (onControls = false)}
      onfocusin={() => wake()}
    >
      {#if before !== undefined || after !== undefined}
        {@render beside("Previous recording", "PageUp", before, "M12 5l-5 5 5 5")}
      {/if}
      <button
        bind:this={playButton}
        class="button play"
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

      {#if before !== undefined || after !== undefined}
        {@render beside("Next recording", "PageDown", after, "M8 5l5 5-5 5")}
      {/if}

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

      {#if full}
        <p class="mono">
          {#if compressing !== undefined}
            Making it fit {Math.round(compressing * 100)}%
          {:else if working}
            {working === "clip" ? "Saving" : "Copying"}
          {:else}
            {timecode(now)} / {timecode(total)}
          {/if}
        </p>
      {/if}
      <div class="tools">
        {#if split}
          <Volume bind:this={gameVolume} kind="game" keys="G" bind:level={levels.game} />
          <Volume bind:this={microphoneVolume} kind="microphone" keys="M" bind:level={levels.microphone} />
        {:else}
          <Volume bind:this={gameVolume} kind="everything" keys="M" bind:level={levels.game} />
        {/if}
        <Tool
          label="Speed, only for watching"
          keys="<+>"
          changed={speed !== 1}
          aria-label={`Speed ${speed}, only for watching`}
          onclick={() => (speed = nextSpeed(speed))}
        >
          <span class="mono speed">{speed}x</span>
        </Tool>
        <Tool label={full ? "Leave full screen" : "Fill the screen"} keys="F" onclick={fill}>
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <path d="M4 8V4h4M12 4h4v4M16 12v4h-4M8 16H4v-4" />
          </svg>
        </Tool>
      </div>
    </div>

    <div class="foot" inert={confirming}>
      <p class="mono">{timecode(now)} <span class="muted">/ {timecode(total)}</span></p>
      <p class="plan muted">
        {#if changed}
          {#if back && trimmed}
            Your last cut is still here{sound && ` (${sound})`}. Save it as a new clip, or undo it.
          {:else}
            {trimmed ? "The part in amber" : "This"} becomes a new clip{sound && ` (${sound})`}. This one stays
            as it is.
          {/if}
        {:else if canTrim}
          <Keys keys="I" /> starts the cut here, <Keys keys="O" /> ends it, <Keys keys="Space" /> plays, <Keys keys="J" />
          <Keys keys="L" /> jump 10 seconds.
        {/if}
      </p>
      {#if changed}
        <button class="button quiet" title="Or press R" onclick={reset}>{sound ? "Undo changes" : "Undo cut"}</button>
      {/if}
      <button class="button" onclick={close}>Close <Keys keys="Esc" /></button>
      {#if canTrim}
        <button class="button main" title="Or press S" disabled={!changed || !!working} onclick={saveClip}>
          {working === "clip" ? "Saving…" : "Save as new clip"}
        </button>
      {/if}
    </div>
  </div>
  {@render message()}
</dialog>

<style>
  dialog {
    /* As wide as the video can be without anything below it leaving the window. */
    width: min(100vw - 48px, max(672px, (100vh - 232px) * var(--shape) + 290px));
    max-width: none;
    max-height: calc(100vh - 48px);
    padding: 0;
    overflow: visible; /* tooltips may reach out of it */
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
    animation: settle-in 420ms var(--settle);
  }
  .sheet {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 232px;
    gap: 16px 24px;
    padding: 16px;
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
    aspect-ratio: var(--shape);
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
    /* As tall as the video, and scrolls if that is too little. */
    height: 0;
    min-height: 100%;
    min-width: 0;
    margin-left: -8px;
    padding: 8px 8px 0;
    overflow-y: auto;
  }
  .stage video {
    transition: opacity 420ms var(--settle);
  }
  .dimmed video {
    opacity: 0.35;
  }

  .name {
    flex: none;
    margin: 0 0 0 -8px;
    padding: 4px 8px;
    font: 450 22px/1.3 var(--serif);
  }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    align-items: baseline;
    gap: 0 8px;
    margin: 12px 0 8px;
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
  /* The question takes their place. */
  .asking :is(.keep, .copies) {
    display: none;
  }
  .copies {
    display: grid;
    gap: 8px;
    margin: 8px 0;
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
  .tools {
    display: flex;
    gap: 2px;
  }
  .speed {
    min-width: 34px;
    font-size: 12px;
  }
  .play {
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
  /* Where the playhead was. Handles are pulled towards it. */
  .mark {
    position: absolute;
    top: 4px;
    bottom: 4px;
    width: 2px;
    margin-left: -1px;
    background: rgba(255, 244, 226, 0.5);
    border-radius: 1px;
    pointer-events: none;
  }
  .mark.met {
    top: -2px;
    bottom: -2px;
    background: var(--amber-lit);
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
    z-index: 1;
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

  /* With the screen filled there is only the video, and the timeline over it. */
  .sheet:fullscreen {
    display: block;
    padding: 0;
    background: #12110f;
  }
  .sheet:fullscreen .stage {
    height: 100%;
    max-height: none;
  }
  .sheet:fullscreen video {
    border-radius: 0;
  }
  .sheet:fullscreen :is(.side, .foot) {
    display: none;
  }
  .sheet:fullscreen .deck {
    position: absolute;
    inset: auto 0 0;
    padding: 64px 24px 20px;
    background: linear-gradient(transparent, rgba(18, 16, 13, 0.86) 60%);
    transition: opacity 250ms var(--settle);
  }
  .asleep,
  .asleep video {
    cursor: none;
  }
  .asleep .deck {
    opacity: 0;
    pointer-events: none;
    transition-duration: 600ms;
  }

  @media (max-height: 600px) {
    .asking dl {
      display: none;
    }
  }
  @media (max-width: 960px) {
    dialog {
      width: calc(100vw - 24px);
      max-height: calc(100vh - 24px);
    }
    .sheet {
      grid-template-columns: minmax(0, 1fr) 208px;
      gap: 8px 16px;
    }
    dl {
      margin: 8px 0 4px;
    }
  }
</style>
