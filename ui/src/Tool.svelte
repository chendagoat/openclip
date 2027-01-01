<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Keys from "./Keys.svelte";

  interface Props extends HTMLButtonAttributes {
    /** What it does. Also its name for screen readers. */
    label: string;
    keys?: string;
    /** The one that finishes the job. */
    main?: boolean;
    /** Something was changed with it. */
    changed?: boolean;
    /** Where its tooltip goes, so that it stays in the window. */
    tip?: "up" | "down" | "up-left" | "down-left";
    /** What is drawn in it, on a square of 20 by 20. */
    children: Snippet;
  }
  let { label, keys, main, changed, tip = "up", children, ...rest }: Props = $props();
</script>

<span class={["tool", tip]}>
  <button type="button" class={{ main, changed }} aria-label={label} {...rest}>
    {@render children()}
  </button>
  <span class="tip" aria-hidden="true">{label} {#if keys}<Keys {keys} />{/if}</span>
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
  .main:not(:disabled) {
    background: var(--amber);
    color: var(--on-amber);
  }
  .main:hover:not(:disabled) {
    background: var(--amber-lit);
  }

  .tip {
    position: absolute;
    z-index: 1;
    left: 50%;
    padding: 3px 10px;
    background: var(--raised);
    border: 1px solid var(--hairline);
    border-radius: 8px;
    box-shadow: var(--shade);
    font-size: 12px;
    white-space: nowrap;
    opacity: 0;
    visibility: hidden;
    transform: translate(-50%, 0);
    pointer-events: none;
    transition:
      opacity 150ms var(--settle),
      visibility 150ms;
  }
  .up .tip,
  .up-left .tip {
    bottom: calc(100% + 8px);
  }
  .down .tip,
  .down-left .tip {
    top: calc(100% + 8px);
  }
  .up-left .tip,
  .down-left .tip {
    left: auto;
    right: 0;
    transform: none;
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
