<script lang="ts">
  import { api, type Amount, type Recording } from "./api";
  import Ask from "./Ask.svelte";
  import Confirm from "./Confirm.svelte";
  import { duration, size } from "./format";

  // What openclip has to say once a game is closed, all in one: what highlights are, the first time
  // there are any, and whether to keep the ones from Deathmatch.
  interface Props {
    first: boolean;
    /** Newest first, without the undecided ones. */
    highlights: Recording[];
    undecided: Amount;
    thumbnailsUrl: string;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
    onwatch: (id: number) => void;
    onanswered: () => void;
    /** Closed without an answer. */
    onlater: () => void;
  }
  let { first, highlights, undecided, thumbnailsUrl, attempt, onwatch, onanswered, onlater }: Props = $props();
  const all = $derived(highlights.length + undecided.count);
  const one = $derived(undecided.count === 1);

  async function answer(request: () => Promise<unknown>) {
    if (await attempt(request)) onanswered();
  }
  const title = $derived(all === 1 ? "Your first highlight" : `Your first ${all} highlights`);
  const question = $derived(
    `Keep ${one ? "the highlight" : `the ${undecided.count} highlights`} from Deathmatch?`,
  );
</script>

<Ask label={first ? title : question} {onlater}>
  {#if first}
    <h2>{title}</h2>
    <p>
      openclip saved {all === 1 ? "a moment" : "your best moments"} while you played. Highlights are with
      your clips, and the oldest make room for new ones.
    </p>
    {#if highlights.length}
      <div class="some">
        {#each highlights.slice(0, 3) as r (r.id)}
          <button type="button" aria-label={`Watch ${r.title}`} onclick={() => onwatch(r.id)}>
            <img src={`${thumbnailsUrl}/thumbnail/${r.id}`} alt="" />
            <span class="mono">{duration(r.duration_ms)}</span>
          </button>
        {/each}
      </div>
    {/if}
  {/if}
  {#if undecided.count}
    <Confirm
      {question}
      effect={`${one ? "It takes" : "They take"} ${size(undecided.bytes)}. Once deleted, ${one ? "it" : "they"} can't be brought back.`}
      keep={one ? "Keep it" : "Keep them"}
      go={one ? "Delete it" : "Delete them"}
      onkeep={() => answer(api.keepUndecided)}
      ongo={() => answer(api.deleteUndecided)}
    />
    <button class="button quiet" onclick={onlater}>Decide later</button>
  {:else}
    <div class="end">
      <button class="button main" onclick={onlater}>Got it</button>
      <p class="muted">You won't see this again. Games has the switch.</p>
    </div>
  {/if}
</Ask>

<style>
  h2 {
    margin-bottom: 8px;
    font-size: 22px;
    line-height: 1.3;
  }
  .some {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
    margin: 16px 0;
  }
  .some button {
    position: relative;
    padding: 0;
    aspect-ratio: 16 / 9;
    overflow: hidden;
    background: var(--pressed);
    border: 0;
    border-radius: 8px;
    cursor: pointer;
    transition: transform 200ms var(--settle);
  }
  .some button:hover {
    transform: scale(1.03);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .some span {
    position: absolute;
    right: 4px;
    bottom: 4px;
    padding: 0 5px;
    background: rgba(18, 16, 13, 0.75);
    border-radius: 4px;
    font-size: 11px;
  }
  .button {
    min-height: 36px;
  }
  .quiet {
    margin-top: 8px;
  }
  .end {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 16px;
    font-size: 13px;
  }
</style>
