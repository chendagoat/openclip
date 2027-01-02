<script lang="ts">
  import { api, type Amount } from "./api";
  import { size } from "./format";
  import Choice from "./Choice.svelte";
  import Confirm from "./Confirm.svelte";

  interface Props {
    label: string;
    /** In gigabytes, where 0 is no limit. */
    value: number;
    options: number[];
    /** Whether it is the limit for highlights. They don't count towards the other one. */
    highlights?: boolean;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    onset: (limit: number) => Promise<unknown>; // false if it didn't work
  }
  let { label, value, options, highlights = false, attempt, onset }: Props = $props();

  /** A limit that would delete something, until the player has answered. */
  let asking = $state.raw<{ limit: number; gone: Amount }>();
  const noun = $derived(highlights ? "highlight" : "recording");
  const one = $derived(asking?.gone.count === 1);

  let latest = 0;
  async function choose(limit: number) {
    const mine = ++latest;
    asking = undefined;
    let gone: Amount | undefined;
    await attempt(async () => (gone = await api.wouldDelete(limit, highlights)));
    if (mine !== latest) return;
    if (!gone) return false;
    if (gone.count) asking = { limit, gone };
    else return onset(limit);
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && (asking = undefined)} />

<Choice
  {label}
  value={asking?.limit ?? value}
  options={options.map((gb) => [gb, gb ? String(gb) : "No limit"])}
  onchange={choose}
/>
{#if asking}
  {const { limit, gone } = $derived(asking)}
  <div class="ask">
    <Confirm
      question={`Make room by deleting ${one ? `a ${noun}` : `${gone.count} ${noun}s`}?`}
      effect={`${limit} GB is less than you've kept. Your oldest ${noun}${one ? "" : "s"} that aren't favorites would go now, ${size(gone.bytes)} in all, and can't be brought back. From then on, the oldest make room for new ones.`}
      keep={value ? `Stay at ${value} GB` : "Keep everything"}
      go={`Delete and use ${limit} GB`}
      onkeep={() => (asking = undefined)}
      ongo={async () => {
        await attempt(() => api.agreeToLimit(limit, highlights));
        asking = undefined;
      }}
    />
  </div>
{/if}

<style>
  .ask {
    max-width: 440px;
    margin-top: 12px;
  }
</style>
