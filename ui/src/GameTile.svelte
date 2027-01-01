<script lang="ts">
  import type { Game } from "./games";
  import { glow } from "./glow";
  import Switch from "./Switch.svelte";

  interface Props {
    game: Game;
    /** Its place in line as the tiles settle in. */
    order: number;
    /** Its settings are the ones shown. */
    chosen: boolean;
    onchoose: () => void;
    onswitch: (on: boolean) => void;
  }
  let { game, order, chosen, onchoose, onswitch }: Props = $props();
</script>

<article class="settle" style:--i={order}>
  <button
    class={["tile lit", { on: game.on, live: game.live }]}
    aria-pressed={chosen}
    aria-label={`${game.name}, ${game.status}`}
    onclick={onchoose}
    {@attach glow}
  >
    <span class="frame" aria-hidden="true">{game.short}</span>
    <span class="name">{game.name}</span>
    <span class="status mono muted"><i></i>{game.status}</span>
  </button>
  <span class="switch">
    <Switch
      label={`Save highlights from ${game.name}`}
      checked={game.on}
      disabled={!game.on && !game.ready}
      onchange={onswitch}
    />
  </span>
</article>

<style>
  article {
    position: relative;
    min-width: 0;
  }
  .tile {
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
  .tile:hover {
    background: #252421;
    border-color: rgba(229, 169, 60, 0.2);
    box-shadow: var(--shade);
    transform: translateY(-2px);
  }
  .tile:active {
    transform: scale(0.98);
    transition-duration: 80ms;
  }
  .tile[aria-pressed="true"] {
    border-color: var(--hairline-warm);
  }
  .frame {
    display: grid;
    place-items: center;
    aspect-ratio: 16 / 9;
    overflow: hidden;
    background: var(--pressed);
    border-radius: 8px;
    color: var(--muted);
    font: 450 44px/1 var(--serif);
    letter-spacing: -0.02em;
    white-space: nowrap;
    transition:
      background-color 480ms var(--settle),
      color 480ms var(--settle);
  }
  /* Lit like the safelight while openclip watches this game. */
  .on .frame {
    background: var(--amber-tint);
    color: var(--amber);
  }
  .name,
  .status {
    padding: 0 60px 0 6px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    display: block;
    margin-top: 12px;
    font-weight: 600;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 11.5px;
  }
  i {
    flex: none;
    width: 7px;
    height: 7px;
    background: var(--muted);
    border-radius: 4px;
    transition: background-color 250ms var(--settle);
  }
  .live i {
    background: var(--amber);
  }
  .switch {
    position: absolute;
    right: 14px;
    bottom: 24px;
    display: flex;
  }
  @media (prefers-reduced-motion: reduce) {
    .tile:hover,
    .tile:active {
      transform: none;
    }
  }
</style>
