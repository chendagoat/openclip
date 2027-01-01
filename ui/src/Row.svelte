<script lang="ts">
  import { getContext, type Snippet } from "svelte";
  import { fits } from "./find";

  interface Props {
    name: string;
    /** What it does, as it is set now. */
    effect: string;
    /** What else someone may search for to find this. */
    also?: string;
    children: Snippet;
  }
  let { name, effect, also = "", children }: Props = $props();
  /** What the page is searched for, if it can be. */
  const sought = getContext<(() => string) | undefined>("sought");
  // Not by its effect, which changes with the setting: the row would vanish while it's used.
  const shown = $derived(!sought || fits(`${name} ${also}`, sought()));
</script>

{#if shown}
<div class="row">
  <p class="what">{name}</p>
  <div>
    {@render children()}
    {#key effect}<p class="effect muted">{effect}</p>{/key}
  </div>
</div>
{/if}

<style>
  .row {
    display: grid;
    grid-template-columns: 176px minmax(0, 1fr);
    gap: 8px 24px;
    padding: 16px 0;
  }
  .row:first-child {
    padding-top: 8px;
  }
  .row + :global(.row) {
    border-top: 1px solid var(--hairline);
  }
  .what {
    padding-top: 4px;
    font-weight: 550;
  }
  .effect {
    max-width: 58ch;
    margin-top: 6px;
    font-size: 13px;
    line-height: 1.5;
    animation: settle-in 420ms var(--settle);
  }
  @media (max-width: 960px) {
    .row {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
