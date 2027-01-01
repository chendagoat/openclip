<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    name: string;
    /** What it does, as it is set now. */
    effect: string;
    children: Snippet;
  }
  let { name, effect, children }: Props = $props();
</script>

<div class="row">
  <p class="what">{name}</p>
  <div>
    {@render children()}
    {#key effect}<p class="effect muted">{effect}</p>{/key}
  </div>
</div>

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
