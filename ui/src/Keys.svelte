<script lang="ts">
  import { hotkeyLabel } from "./format";
  let { keys }: { keys: string } = $props();
</script>

{#if keys}<kbd class="mono">{hotkeyLabel(keys)}</kbd>{/if}

<style>
  kbd {
    padding: 1px 7px;
    border: 1px solid currentColor;
    border-bottom-width: 2px;
    border-radius: 5px;
    font-size: 11px;
    opacity: 0.62;
    white-space: nowrap;
  }
</style>
