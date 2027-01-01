<script lang="ts">
  interface Props {
    label: string;
    /** From 0 to 1. */
    done: number;
  }
  let { label, done }: Props = $props();
  const FRAMES = 20;
  const lit = $derived(Math.round(done * FRAMES));
</script>

<!-- The same strip of film as the recorder, filling as frames are done. -->
<div role="progressbar" aria-label={label} aria-valuenow={Math.round(done * 100)}>
  {#each { length: FRAMES } as _, i}<i class={{ on: i < lit }}></i>{/each}
</div>

<style>
  div {
    display: flex;
    justify-content: space-between;
    height: 40px;
    padding: 6px 0;
  }
  i {
    width: 5px;
    border-radius: 2px;
    background: #35322f;
    transform: scaleY(0.55);
    transition:
      background-color 480ms var(--settle),
      transform 480ms var(--settle);
  }
  i.on {
    background: var(--amber);
    transform: none;
  }
</style>
