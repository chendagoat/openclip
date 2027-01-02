<script lang="ts">
  import { onMount } from "svelte";

  interface Props {
    question: string;
    effect: string;
    keep: string;
    go: string;
    /** Something has to be found out first. */
    waiting?: boolean;
    onkeep: () => void;
    ongo: () => unknown;
  }
  let { question, effect, keep, go, waiting = false, onkeep, ongo }: Props = $props();
  let safe: HTMLButtonElement;
  let busy = $state(false);
  // Enter right after asking keeps things as they are.
  onMount(() => safe.focus());
</script>

<div role="alertdialog" aria-label={question}>
  <p class="question">{question}</p>
  <p class="muted">{effect}</p>
  <div class="answers">
    <button class="button" bind:this={safe} onclick={onkeep}>{keep}</button>
    <button
      class="button quiet"
      disabled={busy || waiting}
      onclick={async () => {
        busy = true;
        await ongo();
        busy = false;
      }}>{go}</button
    >
  </div>
</div>

<style>
  div[role] {
    padding: 14px 16px;
    background: var(--raised);
    border: 1px solid var(--hairline);
    border-radius: 12px;
    animation: settle-in 420ms var(--settle);
  }
  .question {
    font: 450 17px/1.35 var(--serif);
    overflow-wrap: anywhere;
  }
  .muted {
    margin-top: 4px;
    font-size: 13px;
    line-height: 1.5;
  }
  .answers {
    display: flex;
    /* Where they stack, the safe answer sits lowest: right where "Delete" was just clicked. */
    flex-wrap: wrap-reverse;
    gap: 8px;
    margin-top: 12px;
  }
  .button {
    min-height: 36px;
    padding: 0 12px;
  }
</style>
