<script lang="ts">
  import { onMount, type Snippet } from "svelte";

  interface Props {
    label: string;
    /** Put off until the window is next opened. */
    onlater: () => void;
    children: Snippet;
  }
  let { label, onlater, children }: Props = $props();
  let dialog: HTMLDialogElement;
  onMount(() => dialog.showModal());
</script>

<dialog bind:this={dialog} aria-label={label} onclose={onlater}>
  {@render children()}
</dialog>

<style>
  dialog {
    width: min(460px, 100vw - 48px);
    max-height: calc(100vh - 48px);
    padding: 20px;
    background: var(--surface);
    border: 1px solid var(--hairline);
    border-radius: 16px;
    box-shadow: var(--shade);
    color: var(--text);
    animation: settle-in 420ms var(--settle);
  }
  dialog::backdrop {
    background: rgba(18, 16, 13, 0.66);
  }
</style>
