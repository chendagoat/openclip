<script lang="ts">
  import { untrack } from "svelte";
  import type { Recording } from "./api";
  import { markOf } from "./copies";
  import { cardKey, spokenCard } from "./library";
  import { clock, displayTitle, duration, size } from "./format";
  import { glow } from "./glow";
  import Star from "./Star.svelte";

  interface Props {
    recording: Recording;
    thumbnailsUrl: string;
    /** Say how large it is and not which game it's from. */
    sized?: boolean;
    /** Its place in line as the list settles in. */
    order: number;
    onopen: () => void;
    onfavorite: () => void;
    onmenu: (x: number, y: number) => void;
    /** The same with the keyboard. */
    oncopy: () => void;
    ondelete: (x: number, y: number) => void;
    onstartrename: () => void;
    /** How far along a copy for Discord is, from 0 to 1. */
    copying?: number;
    /** The title is being typed. */
    renaming: boolean;
    onrename: (title?: string) => void;
  }
  let {
    recording,
    thumbnailsUrl,
    sized = false,
    order,
    onopen,
    onfavorite,
    onmenu,
    oncopy,
    ondelete,
    onstartrename,
    copying,
    renaming,
    onrename,
  }: Props = $props();
  // Later arrivals push this one along, which must not replay its entrance.
  const place = untrack(() => Math.min(order, 12));
  let picture = $state<"loading" | "ready" | "none">("loading");
  const created = $derived(new Date(recording.created_at));
  const title = $derived(displayTitle(recording.title, created));
  const mark = $derived(markOf(recording.copy));
  let button: HTMLButtonElement;

  function onkeydown(e: KeyboardEvent) {
    const does = cardKey(e);
    if (!does) return;
    e.preventDefault();
    if (does === "star") onfavorite();
    else if (does === "copy") oncopy();
    else if (does === "rename") onstartrename();
    else {
      const at = button.getBoundingClientRect();
      ondelete(at.left + 16, at.top + 16);
    }
  }
</script>

<script module lang="ts">
  // Without days beside the list, the time alone says little.
  const day = new Intl.DateTimeFormat([], { day: "numeric", month: "short", year: "numeric" });
</script>

<!-- Everything in the menu can be reached in other ways too. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<article
  class="settle"
  style:--i={place}
  oncontextmenu={(e) => {
    if (renaming) return;
    e.preventDefault();
    onmenu(e.clientX, e.clientY);
  }}
>
  <button
    bind:this={button}
    class="open lit"
    onclick={onopen}
    {onkeydown}
    aria-label={spokenCard(recording)}
    aria-keyshortcuts="F F2 C Delete"
    {@attach glow}
  >
    <span class="frame">
      {#if picture !== "none"}
        <img
          class={{ ready: picture === "ready" }}
          src={`${thumbnailsUrl}/thumbnail/${recording.id}`}
          alt=""
          loading="lazy"
          onload={() => (picture = "ready")}
          onerror={() => (picture = "none")}
        />
      {/if}
      <span class="tag mono">
        {#if copying !== undefined}
          Discord copy {Math.round(copying * 100)}%
        {:else}
          {#if recording.kind === "session"}session{/if}
          {#if recording.highlight}<span class="auto">highlight</span>{/if}
          {duration(recording.duration_ms)}
        {/if}
      </span>
      {#if mark}<span class="tag mark mono" title={mark.long}>{mark.short}</span>{/if}
    </span>
    <span class="title" {title}>{title}</span>
    <span class="meta mono muted">{sized ? day.format(created) : clock(created)} / {(!sized && recording.game) || size(recording.size_bytes)}</span>
  </button>
  {#if renaming}
    <input
      class="name editable"
      type="text"
      aria-label="Title"
      spellcheck="false"
      value={title}
      {@attach (el) => {
        el.focus();
        el.select();
      }}
      onblur={(e) => onrename(e.currentTarget.value)}
      onkeydown={(e) => {
        if (e.key !== "Enter" && e.key !== "Escape") return;
        e.preventDefault(); // or Enter would also open it
        onrename(e.key === "Enter" ? e.currentTarget.value : undefined);
        button.focus();
      }}
    />
  {/if}
  <span class="star"><Star on={recording.favorite} name={title} key="F" onclick={onfavorite} /></span>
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
  .mark {
    left: auto;
    right: 8px;
  }
  .auto {
    color: var(--amber);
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
  .name {
    position: absolute;
    left: 8px;
    bottom: 34px;
    width: calc(100% - 50px);
    height: 28px;
    padding: 0 6px;
    background-color: var(--pressed);
    font-weight: 600;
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
