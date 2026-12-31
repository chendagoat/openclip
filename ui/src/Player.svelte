<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { onMount, untrack } from "svelte";
  import { api, type Recording } from "./api";
  import { duration } from "./format";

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
  let title = $state(untrack(() => recording.title));
  let start = $state(0);
  let end = $state(untrack(() => recording.duration_ms));
  let now = $state(0);
  let saving = $state(false);
  let unplayable = $state(false);

  const total = $derived(Math.max(1, recording.duration_ms));
  const trimmed = $derived(start > 0 || end < total);
  const percent = (ms: number) => `${(ms / total) * 100}%`;

  onMount(() => dialog.showModal());

  // The handles stop half a second apart, so there is always something left to save.
  function moveStart(value: number) {
    start = Math.max(0, Math.min(value, end - 500));
    video.currentTime = start / 1000;
  }
  function moveEnd(value: number) {
    end = Math.min(total, Math.max(value, start + 500));
    video.currentTime = end / 1000;
  }

  function tick() {
    now = video.currentTime * 1000;
    if (trimmed && !video.paused && now >= end) {
      video.pause();
      video.currentTime = start / 1000;
    }
  }

  async function saveTrim() {
    saving = true;
    let clip: Recording | undefined;
    await attempt(async () => (clip = await api.trim(recording.id, start, end)));
    saving = false;
    if (clip) onsaved(clip);
  }

  async function remove() {
    const sure = await ask(`Delete "${recording.title}"? This can't be undone.`, {
      title: "Delete recording",
      kind: "warning",
      okLabel: "Delete",
      cancelLabel: "Keep",
    });
    if (!sure) return;
    // Windows can't delete a file that is still being played.
    video.removeAttribute("src");
    video.load();
    if (await attempt(() => api.remove(recording.id))) onclose();
  }

  function rename() {
    if (!title.trim()) title = recording.title;
    else if (title.trim() !== recording.title) attempt(() => api.rename(recording.id, title));
  }
</script>

<dialog bind:this={dialog} {onclose}>
  <div class="top">
    <input
      type="text"
      aria-label="Title"
      bind:value={title}
      onchange={rename}
      onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
    />
    <button onclick={remove}>Delete</button>
    <button onclick={() => dialog.close()}>Close</button>
  </div>

  <!-- svelte-ignore a11y_media_has_caption, a11y_autoplay -->
  <video
    bind:this={video}
    src={`${mediaUrl}/video/${recording.id}`}
    controls
    autoplay
    ontimeupdate={tick}
    onerror={() => (unplayable = true)}
  ></video>
  {#if unplayable}
    <p class="note">This computer can't play the video here. The file itself is fine.</p>
  {/if}

  {#if canTrim}
    <div class="trim">
      <div class="track">
        <div class="kept" style:left={percent(start)} style:right={percent(total - end)}></div>
        <div class="now" style:left={percent(Math.min(now, total))}></div>
        <input
          type="range"
          aria-label="Trim start"
          min="0"
          max={total}
          step="100"
          value={start}
          oninput={(e) => {
            moveStart(+e.currentTarget.value);
            e.currentTarget.value = String(start);
          }}
        />
        <input
          type="range"
          aria-label="Trim end"
          min="0"
          max={total}
          step="100"
          value={end}
          oninput={(e) => {
            moveEnd(+e.currentTarget.value);
            e.currentTarget.value = String(end);
          }}
        />
      </div>
      <span class="dim range">{duration(start)} to {duration(end)}</span>
      <button class="primary" disabled={!trimmed || saving} onclick={saveTrim}>
        {saving ? "Saving…" : "Save trim as new clip"}
      </button>
    </div>
  {/if}
</dialog>

<style>
  dialog {
    width: min(1000px, 94vw);
    max-height: 94vh;
    padding: 16px;
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--line);
    border-radius: 14px;
  }
  dialog::backdrop { background: #000a; }
  .top { display: flex; gap: 8px; margin-bottom: 12px; }
  .top input { flex: 1; min-width: 0; font-size: 16px; }
  video { display: block; width: 100%; max-height: 68vh; background: #000; border-radius: 8px; }
  .note { margin-top: 10px; color: var(--yellow); }
  .trim { display: flex; align-items: center; gap: 14px; margin-top: 14px; }
  .range { min-width: 92px; font-variant-numeric: tabular-nums; }
  .track { position: relative; flex: 1; height: 30px; background: var(--raised); border-radius: 6px; }
  .kept {
    position: absolute;
    inset: 0;
    background: #3ddc9733;
    border: 2px solid var(--green);
    border-radius: 6px;
  }
  .now { position: absolute; top: 0; bottom: 0; width: 2px; background: #fff; }
  .track input {
    position: absolute;
    inset: 0;
    width: 100%;
    margin: 0;
    background: none;
    appearance: none;
    pointer-events: none;
  }
  .track input::-webkit-slider-runnable-track { background: none; }
  .track input::-webkit-slider-thumb {
    appearance: none;
    width: 14px;
    height: 30px;
    background: var(--green);
    border: 0;
    border-radius: 5px;
    pointer-events: auto;
    cursor: ew-resize;
  }
</style>
