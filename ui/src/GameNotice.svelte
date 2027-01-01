<script lang="ts">
  import { api } from "./api";
  import Ask from "./Ask.svelte";

  interface Props {
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    onlater: () => void;
  }
  let { attempt, onlater }: Props = $props();
  let busy = $state(false);

  async function answer(request: () => Promise<unknown>) {
    busy = true;
    await attempt(request);
    busy = false;
  }
</script>

<Ask label="openclip saves your CS2 kills now" {onlater}>
  <h2>openclip saves your CS2 kills now</h2>
  <ul>
    <li>Every kill becomes a short clip, a highlight, without pressing anything.</li>
    <li>The recorder turns on when you open CS2, and off again after you close it.</li>
    <li>For this, openclip added a small file to CS2's folder. If CS2 is open, restart it once.</li>
  </ul>
  <p class="muted">You can turn it off at any time under Games.</p>
  <div class="answers">
    <button class="button main" disabled={busy} onclick={() => answer(api.closeGameNotice)}>
      Got it
    </button>
    <button class="button quiet" disabled={busy} onclick={() => answer(() => api.switchHighlights("cs2", false))}>
      Turn it off
    </button>
  </div>
</Ask>

<style>
  h2 {
    font-size: 22px;
    line-height: 1.3;
  }
  ul {
    display: grid;
    gap: 8px;
    margin: 12px 0;
    padding-left: 18px;
  }
  li::marker {
    color: var(--amber);
  }
  .muted {
    font-size: 13px;
  }
  .answers {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 16px;
  }
</style>
