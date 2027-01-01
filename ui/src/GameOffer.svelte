<script lang="ts">
  import Ask from "./Ask.svelte";
  import type { Game } from "./games";

  // Asked once about a game that is on this computer. Nothing is added to it before the answer.
  interface Props {
    game: Game;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    onlater: () => void;
  }
  let { game, attempt, onlater }: Props = $props();
  let busy = $state(false);

  async function answer(on: boolean) {
    busy = true;
    // If it can't be turned on, Games says why, and asking again wouldn't help.
    if (!(await attempt(() => game.turn(on)))) onlater();
    busy = false;
  }
</script>

<Ask label={`Save highlights from ${game.name}?`} {onlater}>
  <h2>Save highlights from {game.name}?</h2>
  <p>{game.moments}. {game.saves}</p>
  <p class="muted">You can change this at any time under Games.</p>
  <div class="answers">
    <button class="button main" disabled={busy} onclick={() => answer(true)}>Save them</button>
    <button class="button quiet" disabled={busy} onclick={() => answer(false)}>No thanks</button>
  </div>
</Ask>

<style>
  h2 {
    font-size: 22px;
    line-height: 1.3;
  }
  p {
    margin-top: 12px;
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
