<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Keys from "./Keys.svelte";

  interface Props extends HTMLButtonAttributes {
    /** What it does. Also its name for screen readers. */
    label: string;
    keys?: string;
    /** Something was changed with it. */
    changed?: boolean;
    /** Whether it says so in a tooltip. */
    tip?: boolean;
    /** Its tooltip reaches to the right, for the ones at the left edge. */
    left?: boolean;
    /** What is drawn in it, on a square of 20 by 20. */
    children: Snippet;
  }
  let { label, keys, changed, tip = true, left, children, ...rest }: Props = $props();
</script>

<span class="tool">
  <button type="button" class={{ changed }} aria-label={label} {...rest}>
    {@render children()}
  </button>
  {#if tip}<span class={["tip", { left }]} aria-hidden="true">{label} {#if keys}<Keys {keys} />{/if}</span>{/if}
</span>

<style>
  .tool {
    position: relative;
    display: inline-flex;
    flex: none;
  }
  button {
    display: grid;
    place-items: center;
    min-width: 36px;
    height: 36px;
    padding: 0 9px;
    background: transparent;
    border: 0;
    border-radius: 8px;
    color: var(--text);
    cursor: pointer;
    transition:
      background-color 200ms var(--settle),
      color 200ms var(--settle),
      opacity 200ms var(--settle),
      transform 200ms var(--settle);
  }
  button :global(svg) {
    width: 18px;
    height: 18px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  button:hover:not(:disabled) {
    background: rgba(255, 244, 226, 0.14);
  }
  button:active:not(:disabled) {
    transform: scale(0.94);
  }
  button:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .changed {
    color: var(--amber);
  }

  .tip {
    position: absolute;
    z-index: 1;
    right: 0;
    bottom: calc(100% + 8px);
    padding: 3px 10px;
    background: var(--raised);
    border: 1px solid var(--hairline);
    border-radius: 8px;
    box-shadow: var(--shade);
    font-size: 12px;
    white-space: nowrap;
    opacity: 0;
    visibility: hidden;
    pointer-events: none;
    transition:
      opacity 150ms var(--settle),
      visibility 150ms;
  }
  .tip.left {
    right: auto;
    left: 0;
  }
  /* Not while the pointer only passes by. */
  button:hover + .tip {
    opacity: 1;
    visibility: visible;
    transition-delay: 250ms;
  }
  button:focus-visible + .tip {
    opacity: 1;
    visibility: visible;
  }
</style>
