<script lang="ts">
  import { api, type Cs2Rules, type Snapshot } from "./api";
  import Choice from "./Choice.svelte";
  import { cs2Effects } from "./games";
  import Row from "./Row.svelte";

  interface Props {
    snap: Snapshot;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
  }
  let { snap, attempt }: Props = $props();
  const rules = $derived(snap.settings.cs2);
  const does = $derived(cs2Effects(rules, snap.settings.buffer_seconds));
  const set = (change: Partial<Cs2Rules>) =>
    attempt(() => api.changeSettings({ cs2: change })); // only this one, or a quick second change undoes the first
</script>

<Row name="Kills in a row" effect={does.kills}>
  <Choice
    label="Kills in a row"
    value={rules.kills}
    options={[[1, "Every kill"], [2, "2+"], [3, "3+"], [4, "4+"], [5, "5+"]]}
    onchange={(kills) => set({ kills })}
  />
</Row>
<Row name="Seconds before" effect={does.before}>
  <Choice
    label="Seconds before the first kill"
    value={rules.before}
    options={[[5, "5"], [10, "10"], [15, "15"]]}
    onchange={(before) => set({ before })}
  />
</Row>
<Row name="Seconds after" effect={does.after}>
  <Choice
    label="Seconds after the last kill"
    value={rules.after}
    options={[[4, "4"], [7, "7"], [10, "10"]]}
    onchange={(after) => set({ after })}
  />
</Row>
<Row name="Modes" effect={does.modes}>
  <Choice
    label="Modes"
    value={rules.ranked_only}
    options={[[false, "All modes"], [true, "Ranked only"]]}
    onchange={(ranked_only) => set({ ranked_only })}
  />
</Row>
{#if !rules.ranked_only}
  <Row name="Deathmatch" effect={does.deathmatch}>
    <Choice
      label="Highlights from Deathmatch"
      value={rules.deathmatch}
      options={[["ask", "Ask me"], ["keep", "Keep"], ["skip", "Skip"]]}
      onchange={(deathmatch) => set({ deathmatch })}
    />
  </Row>
{/if}
