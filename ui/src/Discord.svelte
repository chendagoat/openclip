<script lang="ts">
  import { api } from "./api";
  import { discord } from "./effects";

  interface Props {
    /** The part between the handles, in milliseconds. */
    length: number;
    /** The size of the whole recording. */
    bytes: number;
    trimmed: boolean;
    copying?: number;
    busy: boolean;
    onmake: () => void;
  }
  let { length, bytes, trimmed, copying, busy, onmake }: Props = $props();

  const FRAMES = 20;
  const plan = $derived(discord(length, bytes, trimmed));
  const lit = $derived(Math.round((copying ?? 0) * FRAMES));
</script>

<div class="discord">
  {#if copying === undefined}
    <button class="button" disabled={!plan.fits || busy} onclick={onmake}>Copy for Discord</button>
    <p class="muted">{busy ? "Another copy is still being made." : plan.effect}</p>
  {:else}
    <!-- The same strip of film as the recorder, filling as frames are done. -->
    <div
      class="strip"
      role="progressbar"
      aria-label="Copy for Discord"
      aria-valuenow={Math.round(copying * 100)}
    >
      {#each { length: FRAMES } as _, i}<i class={{ on: i < lit }}></i>{/each}
    </div>
    <div class="line">
      <span class="muted">Making it fit <span class="mono">{Math.round(copying * 100)}%</span></span>
      <button class="button quiet" onclick={() => api.cancelDiscordCopy()}>Stop</button>
    </div>
  {/if}
</div>

<style>
  .discord {
    margin: 16px 0;
    min-height: 88px;
  }
  .discord > .button {
    width: 100%;
  }
  p {
    margin-top: 6px;
    font-size: 13px;
    line-height: 1.5;
  }
  .strip {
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
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 13px;
  }
  .line .button {
    min-height: 32px;
    margin-right: -12px;
    padding: 0 12px;
  }
</style>
