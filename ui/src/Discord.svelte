<script lang="ts">
  import { discord } from "./effects";
  import Menu from "./Menu.svelte";
  import Strip from "./Strip.svelte";

  interface Props {
    /** The part between the handles, in milliseconds. */
    length: number;
    /** The size of the whole recording. */
    bytes: number;
    changed: boolean;
    /** What it has to fit in, in megabytes. */
    limit: number;
    compressing?: number;
    busy: boolean;
    /** Starts it, or stops it while it runs. */
    onmake: () => void;
    onlimit: (megabytes: number) => void;
  }
  let { length, bytes, changed, limit, compressing, busy, onmake, onlimit }: Props = $props();
  const plan = $derived(discord(length, bytes, changed, limit));
  let picking = $state<{ x: number; y: number }>();
  let picked = 0;

  function pick(button: HTMLElement) {
    // This click is also what just closed the list.
    if (Date.now() - picked < 250) return;
    const at = button.getBoundingClientRect();
    picking = { x: at.left, y: at.bottom + 6 };
  }
</script>

<div class="discord">
  {#if compressing === undefined}
    <button class="button" title="Or press D" disabled={!plan.fits || busy} onclick={onmake}>Copy for Discord</button>
    <p class="muted">
      {#if busy}
        Another copy is still being made.
      {:else}
        {plan.fits ? "Fits it in" : "Too long for"}
        <button
          class="limit"
          aria-haspopup="menu"
          aria-label={`${limit} MB. Choose another size`}
          onclick={(e) => pick(e.currentTarget)}
        >
          {limit} MB
          <svg viewBox="0 0 10 6" width="9" height="6" aria-hidden="true">
            <path d="M1 1l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        </button>
        {plan.effect}
      {/if}
    </p>
    {#if picking}
      <Menu
        label="Size for Discord"
        {...picking}
        items={[20, 10].map((mb) => ({
          name: `${mb} MB`,
          checked: mb === limit,
          run: () => onlimit(mb),
        }))}
        onclose={() => {
          picking = undefined;
          picked = Date.now();
        }}
      />
    {/if}
  {:else}
    <Strip label="Copy for Discord" done={compressing} />
    <div class="line">
      <span class="muted">Making it fit <span class="mono">{Math.round(compressing * 100)}%</span></span>
      <button class="button quiet" onclick={onmake}>Stop</button>
    </div>
  {/if}
</div>

<style>
  .discord {
    min-height: 76px;
  }
  .discord > .button {
    width: 100%;
  }
  p {
    margin-top: 4px;
    font-size: 13px;
    line-height: 1.5;
  }
  .limit {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin: 0 2px;
    padding: 1px 8px;
    background: var(--raised);
    border: 1px solid var(--hairline);
    border-radius: 6px;
    color: var(--text);
    line-height: 20px;
    cursor: pointer;
    transition: border-color 200ms var(--settle);
  }
  .limit:hover {
    border-color: var(--hairline-warm);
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
