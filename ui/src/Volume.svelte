<script lang="ts">
  import Keys from "./Keys.svelte";
  import Tool from "./Tool.svelte";

  interface Props {
    kind: "game" | "microphone" | "everything";
    keys: string;
    /** From 0 to 1. */
    level: number;
  }
  let { kind, keys, level = $bindable() }: Props = $props();
  const name = $derived(
    { game: "Game sound", microphone: "Microphone", everything: "Sound" }[kind],
  );
  let before = 1;

  export function toggle() {
    if (level > 0) [before, level] = [level, 0];
    else level = before;
  }
</script>

<span class="volume">
  <!-- Above the button, so that it takes nothing from the timeline beside it. -->
  <span class="slide">
    <label>
      {name}
      <input
        type="range"
        aria-label={`${name} volume`}
        min="0"
        max="1"
        step="0.05"
        bind:value={level}
        style:--level={`${level * 100}%`}
      />
    </label>
    <Keys {keys} />
  </span>
  <Tool
    label={`${name} ${level > 0 ? "off" : "on"}`}
    tip={false}
    changed={level < 1}
    onclick={toggle}
  >
    <svg viewBox="0 0 20 20" aria-hidden="true">
      {#if kind === "microphone"}
        <rect x="7.5" y="2.5" width="5" height="9" rx="2.5" />
        <path d="M4.5 9.5a5.5 5.5 0 0 0 11 0M10 15v2.5" />
      {:else if kind === "game"}
        <path
          d="M6.5 6h7a4 4 0 0 1 3.9 3.2l.7 3.6a2 2 0 0 1-3.5 1.7L13 12.5H7l-1.6 2a2 2 0 0 1-3.5-1.7l.7-3.6A4 4 0 0 1 6.5 6zM6 9.3h2.4M7.2 8.1v2.4M13 9.3h.01"
        />
      {:else}
        <path d="M3 8v4h3l4 3.5v-11L6 8zM13 7.5a3.5 3.5 0 0 1 0 5M15 5.2a6.5 6.5 0 0 1 0 9.6" />
      {/if}
      {#if level === 0}<path d="M3.5 3.5l13 13" />{/if}
    </svg>
  </Tool>
</span>

<style>
  .volume {
    position: relative;
    display: inline-flex;
  }
  /* Out of the way until the pointer or the keyboard gets here. */
  .slide {
    position: absolute;
    z-index: 1;
    right: 0;
    bottom: calc(100% + 8px);
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 5px 10px 5px 12px;
    background: var(--raised);
    border: 1px solid var(--hairline);
    border-radius: 8px;
    box-shadow: var(--shade);
    font-size: 12px;
    white-space: nowrap;
    opacity: 0;
    visibility: hidden;
    transition:
      opacity 150ms var(--settle),
      visibility 150ms;
  }
  /* So that the pointer can get there without losing it. */
  .slide::after {
    content: "";
    position: absolute;
    inset: 100% 0 -9px;
  }
  .volume:hover .slide,
  .volume:has(:focus-visible) .slide {
    opacity: 1;
    visibility: visible;
  }
  .volume:hover .slide {
    transition-delay: 100ms;
  }
  label {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  input {
    width: 96px;
    height: 24px;
    margin: 0;
    appearance: none;
    background: none;
    border-radius: 6px;
    cursor: pointer;
  }
  input::-webkit-slider-runnable-track {
    height: 4px;
    background: linear-gradient(var(--text), var(--text)) left / var(--level) 100% no-repeat
      rgba(255, 244, 226, 0.25);
    border-radius: 2px;
  }
  input::-webkit-slider-thumb {
    appearance: none;
    width: 12px;
    height: 12px;
    margin-top: -4px;
    background: var(--text);
    border: 0;
    border-radius: 50%;
  }
</style>
