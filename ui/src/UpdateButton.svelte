<script lang="ts">
  import { api, type Snapshot } from "./api";

  interface Props {
    snap: Snapshot;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    /** In the sidebar, as wide as it. */
    wide?: boolean;
  }
  let { snap, attempt, wide = false }: Props = $props();
  const done = $derived(snap.updating);
</script>

{#if snap.update}
  <button
    class={["button settle", { wide }]}
    disabled={done !== null}
    onclick={() => attempt(snap.update!.installs ? api.installUpdate : api.openUpdate)}
  >
    {#if done !== null}
      {#if done < 1}Downloading <span class="mono">{Math.round(done * 100)}%</span>{:else}Installing{/if}
    {:else}
      {snap.update.installs ? "Update to" : "Get openclip"} {snap.update.version}
    {/if}
  </button>
{/if}

<style>
  .wide {
    width: calc(100% + 24px);
    margin: 0 -12px 20px;
    background: var(--amber-tint);
    border-color: var(--hairline-warm);
    color: var(--amber);
  }
  .wide:disabled {
    opacity: 1;
  }
</style>
