<script lang="ts">
  import type { Recording } from "./api";
  import { duration, size } from "./format";

  interface Props {
    recording: Recording;
    mediaUrl: string;
    onopen: () => void;
    onfavorite: () => void;
  }
  let { recording, mediaUrl, onopen, onfavorite }: Props = $props();
  let noPicture = $state(false);
  const when = $derived(
    new Date(recording.created_at).toLocaleString([], { dateStyle: "medium", timeStyle: "short" }),
  );
</script>

<article>
  <button class="picture" onclick={onopen} aria-label={`Play ${recording.title}`}>
    {#if !noPicture}
      <img
        src={`${mediaUrl}/thumbnail/${recording.id}`}
        alt=""
        loading="lazy"
        onerror={() => (noPicture = true)}
      />
    {/if}
    <span class="length">{duration(recording.duration_ms)}</span>
    {#if recording.kind === "session"}<span class="kind">Session</span>{/if}
  </button>
  <div class="row">
    <div class="text">
      <p class="title" title={recording.title}>{recording.title}</p>
      <p class="dim">{when} · {size(recording.size_bytes)}</p>
    </div>
    <button
      class={["plain star", { on: recording.favorite }]}
      aria-pressed={recording.favorite}
      aria-label="Favorite"
      title="Favorites are never deleted to save space"
      onclick={onfavorite}>{recording.favorite ? "★" : "☆"}</button
    >
  </div>
</article>

<style>
  article { min-width: 0; }
  .picture {
    position: relative;
    display: block;
    width: 100%;
    aspect-ratio: 16 / 9;
    padding: 0;
    overflow: hidden;
    background: #000;
  }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .length, .kind {
    position: absolute;
    bottom: 8px;
    padding: 1px 7px;
    border-radius: 5px;
    background: #000b;
    font-size: 12px;
  }
  .length { right: 8px; }
  .kind { left: 8px; }
  .row { display: flex; align-items: flex-start; margin-top: 8px; }
  .text { min-width: 0; flex: 1; font-size: 12.5px; }
  .title { font-size: 14px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .star { font-size: 18px; line-height: 1; }
  .star.on { color: var(--yellow); }
</style>
