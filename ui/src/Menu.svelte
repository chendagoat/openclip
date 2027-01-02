<script lang="ts" module>
  export interface Item {
    name: string;
    run: () => void;
    /** What it's set to now, in a list to pick from. */
    checked?: boolean;
    /** The key that does the same without the menu. */
    keys?: string;
    disabled?: boolean;
    /** Kept apart from the rest by a line. */
    apart?: boolean;
    /** Leaves the menu open, to ask something first. */
    stay?: boolean;
  }
</script>

<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    label: string;
    /** Where it opens, in pixels from the window's top left corner. */
    x: number;
    y: number;
    items: Item[];
    /** Shown in place of the items. */
    question?: Snippet;
    onclose: () => void;
  }
  let { label, x, y, items, question, onclose }: Props = $props();

  let menu: HTMLElement;
  let width = $state(0);
  let height = $state(0);
  let windowWidth = $state(0);
  let windowHeight = $state(0);
  const EDGE = 8;
  const left = $derived(Math.max(EDGE, Math.min(x, windowWidth - width - EDGE)));
  const top = $derived(Math.max(EDGE, Math.min(y, windowHeight - height - EDGE)));

  function open(el: HTMLElement) {
    const before = document.activeElement;
    el.showPopover();
    el.focus();
    return () => {
      // Unless a click has already taken it somewhere else.
      if (!document.activeElement || document.activeElement === document.body)
        if (before instanceof HTMLElement) before.focus({ preventScroll: true });
    };
  }

  function onkeydown(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault(); // or it would also close the player that it's in
      return onclose();
    }
    if (question) return;
    const all = [...menu.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const next = {
      ArrowDown: at + 1,
      ArrowUp: at < 0 ? all.length - 1 : at - 1,
      Home: 0,
      End: all.length - 1,
    }[e.key];
    if (e.key === "Tab") onclose();
    else if (next !== undefined) all[(next + all.length) % all.length]?.focus();
    else return;
    e.preventDefault();
  }
</script>

<svelte:window
  bind:innerWidth={windowWidth}
  bind:innerHeight={windowHeight}
  onblur={() => !question && onclose()}
  onpointerdowncapture={(e) => !menu.contains(e.target as Node) && onclose()}
/>

<!-- Not an "auto" popover: letting go of the right button would close it again right away. -->
<div
  bind:this={menu}
  bind:offsetWidth={width}
  bind:offsetHeight={height}
  class={{ asking: question }}
  role={question ? "group" : "menu"}
  aria-label={label}
  tabindex="-1"
  popover="manual"
  style:left={`${left}px`}
  style:top={`${top}px`}
  {onkeydown}
  {@attach open}
>
  {#if question}
    {@render question()}
  {:else}
    {#each items as { name, keys, run, checked, disabled, apart, stay }}
      <button
        class={{ apart }}
        role={checked === undefined ? "menuitem" : "menuitemradio"}
        aria-checked={checked}
        {disabled}
        onpointermove={(e) => e.currentTarget.focus()}
        onclick={() => {
          if (!stay) onclose();
          run();
        }}
      >
        {name}{#if keys}<span class="mono" aria-hidden="true">{keys}</span>{/if}
      </button>
    {/each}
  {/if}
</div>

<style>
  div {
    position: fixed;
    inset: auto;
    min-width: 200px;
    max-width: min(400px, calc(100vw - 16px));
    max-height: calc(100vh - 16px);
    margin: 0;
    padding: 5px;
    overflow-y: auto;
    background: var(--raised);
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 12px;
    box-shadow: var(--shade);
    color: var(--text);
    outline: none;
    animation: settle-in 240ms var(--settle);
  }
  div.asking {
    width: 340px;
    padding: 0;
  }
  button {
    display: block;
    width: 100%;
    padding: 6px 12px;
    overflow: hidden;
    background: transparent;
    border: 0;
    border-radius: 8px;
    text-align: left;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background-color 160ms var(--settle),
      color 160ms var(--settle),
      transform 160ms var(--settle);
  }
  button span {
    float: right;
    margin-left: 24px;
    color: var(--muted);
    font-size: 11px;
    line-height: 22px;
  }
  button:focus {
    background: rgba(255, 255, 255, 0.05);
    outline: none;
  }
  button:focus-visible {
    background: var(--amber-tint);
  }
  button:active:not(:disabled) {
    transform: scale(0.98);
  }
  button:disabled {
    color: var(--muted);
    opacity: 0.55;
    cursor: default;
  }
  button[aria-checked="true"] {
    background: var(--amber-tint);
    color: var(--amber);
  }
  .apart {
    position: relative;
    margin-top: 11px;
    color: var(--muted);
    overflow: visible;
  }
  .apart::before {
    content: "";
    position: absolute;
    inset: -6px 7px auto;
    height: 1px;
    background: var(--hairline);
  }
  .apart:focus {
    color: var(--text);
  }
</style>
