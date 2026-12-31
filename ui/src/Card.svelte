<script lang="ts">
  import { untrack } from "svelte";
  import type { Recording } from "./api";
  import { clock, displayTitle, duration, size } from "./format";
  import { glow } from "./glow";
  import Star from "./Star.svelte";

  interface Props {
    recording: Recording;
    mediaUrl: string;
    /** Its place in line as the list settles in. */
    order: number;
    onopen: () => void;
    onfavorite: () => void;
  }
  let { recording, mediaUrl, order, onopen, onfavorite }: Props = $props();
  // Later arrivals push this one along, which must not replay its entrance.
  const place = untrack(() => Math.min(order, 12));
  let picture = $state<"loading" | "ready" | "none">("loading");
  const created = $derived(new Date(recording.created_at));
  const title = $derived(displayTitle(recording.title, created));
</script>

<article class="settle" style:--i={place}>
  <button class="open lit" onclick={onopen} aria-label={`Watch ${title}`} {@attach glow}>
    <span class="frame">
      {#if picture !== "none"}
        <img
          class={{ ready: picture === "ready" }}
          src={`${mediaUrl}/thumbnail/${recording.id}`}
          alt=""
          loading="lazy"
          onload={() => (picture = "ready")}
          onerror={() => (picture = "none")}
        />
      {/if}
      <span class="tag mono">
        {#if recording.kind === "session"}session{/if}
        {duration(recording.duration_ms)}
      </span>
    </span>
    <span class="title" {title}>{title}</span>
    <span class="meta mono muted">{clock(created)} / {size(recording.size_bytes)}</span>
  </button>
  <span class="star"><Star on={recording.favorite} onclick={onfavorite} /></span>
</article>

<style>
  article {
    position: relative;
    min-width: 0;
  }
  .open {
    display: block;
    width: 100%;
    padding: 8px 8px 14px;
    background: var(--surface);
    border: 1px solid var(--hairline);
    border-radius: 14px;
    text-align: left;
    cursor: pointer;
    transition:
      background-color 200ms var(--settle),
      border-color 250ms var(--settle),
      box-shadow 320ms var(--settle),
      transform 320ms var(--settle),
      outline-color 250ms var(--settle),
      outline-offset 250ms var(--settle);
  }
  .open:hover {
    background: #252421;
    border-color: rgba(229, 169, 60, 0.2);
    box-shadow: var(--shade);
    transform: translateY(-2px);
  }
  .open:active {
    transform: scale(0.98);
    transition-duration: 80ms;
  }
  .frame {
    position: relative;
    display: block;
    aspect-ratio: 16 / 9;
    overflow: hidden;
    background: var(--pressed);
    border-radius: 8px;
  }
  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0;
    filter: sepia(1) saturate(1.6) brightness(0.45);
    transition:
      opacity 480ms var(--settle),
      filter 1100ms var(--settle);
  }
  /* Comes up under amber light, like a print in the tray. */
  img.ready {
    opacity: 1;
    filter: none;
  }
  .tag {
    position: absolute;
    left: 8px;
    bottom: 8px;
    padding: 0 7px;
    background: rgba(24, 23, 21, 0.84);
    border-radius: 5px;
    font-size: 11px;
    line-height: 20px;
  }
  .title,
  .meta {
    display: block;
    padding: 0 6px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    margin-top: 12px;
    padding-right: 38px;
    font-weight: 600;
  }
  .meta {
    font-size: 11.5px;
  }
  .star {
    position: absolute;
    right: 8px;
    bottom: 24px;
  }
  @media (prefers-reduced-motion: reduce) {
    .open:hover,
    .open:active {
      transform: none;
    }
  }
</style>
