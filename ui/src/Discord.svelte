<script lang="ts">
  import { api } from "./api";
  import { discord } from "./effects";
  import Strip from "./Strip.svelte";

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

  const plan = $derived(discord(length, bytes, trimmed));
</script>

<div class="discord">
  {#if copying === undefined}
    <button class="button" disabled={!plan.fits || busy} onclick={onmake}>Copy for Discord</button>
    <p class="muted">{busy ? "Another copy is still being made." : plan.effect}</p>
  {:else}
    <Strip label="Copy for Discord" done={copying} />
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
