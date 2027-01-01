<script lang="ts">
  import { hotkeyCaps } from "./format";
  interface Props {
    keys: string;
    /** Changing this presses the caps down once. */
    press?: number;
  }
  let { keys, press = 0 }: Props = $props();
</script>

{#if keys}
  {#key press}
    <span class={{ pressed: press > 0 }}>
      {#each hotkeyCaps(keys) as cap}<kbd>{cap}</kbd>{/each}
    </span>
  {/key}
{/if}

<style>
  span {
    display: inline-flex;
    gap: 4px;
    margin-inline: 2px;
    vertical-align: baseline;
  }
  /* A cap with a lit top edge and a skirt under it, so it looks like it would go down. */
  kbd {
    min-width: 24px;
    padding: 0 7px;
    background: linear-gradient(#3a3632, #2f2c29);
    border-radius: 5px;
    box-shadow:
      inset 0 1px 0 rgba(255, 236, 204, 0.12),
      0 0 0 1px rgba(12, 10, 7, 0.4),
      0 2px 0 1px #1a1816;
    color: #e3cfa6;
    font: 550 11px/20px var(--mono);
    font-feature-settings: "calt" 0;
    text-align: center;
    white-space: nowrap;
    transition:
      transform 200ms var(--settle),
      box-shadow 200ms var(--settle);
  }
  :global(.button.main:not(:disabled)) kbd {
    background: linear-gradient(#f6cd80, #ecb958);
    box-shadow:
      inset 0 1px 0 rgba(255, 246, 226, 0.5),
      0 0 0 1px rgba(94, 62, 8, 0.25),
      0 2px 0 1px #a8761d;
    color: var(--on-amber);
  }
  :global(button:active:not(:disabled)) kbd {
    transform: translateY(2px);
    transition-duration: 60ms;
  }
  .pressed kbd {
    animation: press 420ms var(--settle);
  }
  @keyframes press {
    30% {
      transform: translateY(2px);
    }
  }
</style>
