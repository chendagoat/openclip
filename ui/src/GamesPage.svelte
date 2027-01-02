<script lang="ts">
  import { api, type Snapshot } from "./api";
  import { limitEffect } from "./copies";
  import { highlightLimit } from "./effects";
  import { games, type Game } from "./games";
  import Cs2Options from "./Cs2Options.svelte";
  import GameTile from "./GameTile.svelte";
  import Limit from "./Limit.svelte";
  import Row from "./Row.svelte";

  interface Props {
    snap: Snapshot;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
  }
  let { snap, attempt }: Props = $props();
  const all = $derived(games(snap));
  let chosenId = $state<string>();
  const chosen = $derived(all.find((g) => g.id === chosenId) ?? all[0]);

  function turn(game: Game, on: boolean) {
    chosenId = game.id; // what it does stands with its settings
    attempt(() => game.turn(on));
  }
</script>

<header class="settle">
  <h1>Games</h1>
  <p class="muted">openclip saves the highlights of these by itself.</p>
</header>

<div class="tiles">
  {#each all as game, i (game.id)}
    <GameTile
      {game}
      order={i + 1}
      chosen={game.id === chosen?.id}
      onchoose={() => (chosenId = game.id)}
      onswitch={(on) => turn(game, on)}
    />
  {/each}
</div>

{#if chosen}
  {#key chosen.id}
    <section class="group settle" style:--i={2}>
      <h2>{chosen.short}</h2>
      <div>
        <Row name="What it saves" effect={chosen.saves}>
          <p class="fact">{chosen.moments}</p>
          {#if chosen.problem}
            <p class="problem settle" role="status">{chosen.problem}</p>
          {/if}
        </Row>
        {#if chosen.needs}
          <Row name="What it needs" effect={chosen.needs.text}>
            <button class="button" onclick={() => attempt(chosen.needs!.get)}>{chosen.needs.button}</button>
          </Row>
        {/if}
        {#if chosen.on}
          <Row name="Connection" effect={chosen.next}>
            <p class="fact" role="status">{chosen.connection}</p>
          </Row>
          {#if chosen.id === "cs2"}<Cs2Options {snap} {attempt} />{/if}
        {/if}
      </div>
    </section>
  {/key}
{/if}

<section class="group all settle" style:--i={3}>
  <h2>All games</h2>
  <div>
    <Row
      name="Space for highlights, in gigabytes"
      effect={limitEffect(snap, "highlight_gb", highlightLimit(snap.settings.highlight_limit_gb, snap.highlight_bytes, snap.settings.highlight_limit_deletes))}
    >
      <Limit
        label="Space for highlights"
        value={snap.settings.highlight_limit_gb}
        options={[5, 10, 25, 50, 100, 0]}
        highlights
        {attempt}
        onset={(highlight_limit_gb) => attempt(() => api.changeSettings({ highlight_limit_gb }))}
      />
    </Row>
  </div>
</section>

<style>
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 16px;
    margin-bottom: 32px;
  }
  h1 {
    font-size: 30px;
    line-height: 1.2;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(208px, 1fr));
    gap: 16px;
    max-width: 848px;
    margin-bottom: 32px;
  }
  .all {
    max-width: 848px;
    padding-top: 24px;
    border-top: 1px solid var(--hairline);
  }
  .fact {
    padding-top: 4px;
  }
  .problem {
    max-width: 58ch;
    margin-top: 8px;
    padding: 8px 12px;
    background: var(--amber-tint);
    border-radius: 8px;
    font-size: 13px;
    line-height: 1.5;
    overflow-wrap: anywhere;
    user-select: text;
  }
</style>
