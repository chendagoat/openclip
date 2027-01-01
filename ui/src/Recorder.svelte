<script lang="ts">
  import { api, type Snapshot } from "./api";
  import { spoken } from "./effects";
  import { duration } from "./format";
  import { glow } from "./glow";
  import Keys from "./Keys.svelte";
  import Switch from "./Switch.svelte";

  interface Props {
    snap: Snapshot;
    /** Goes up by one whenever a clip is saved. */
    cuts: number;
    attempt: (request: () => Promise<unknown>) => Promise<boolean>;
  }
  let { snap, cuts, attempt }: Props = $props();

  const TICKS = 30;
  let now = $state(Date.now());
  let busy = $state<"save" | "session" | "power">();

  const s = $derived(snap.status);
  const length = $derived(snap.settings.buffer_seconds * 1000);
  const held = $derived(
    s.buffering ? Math.min(length, Math.max(0, now - (s.buffering_since_ms ?? now))) : 0,
  );
  const lit = $derived(Math.round((held / length) * TICKS));
  const line = $derived.by(() => {
    if (snap.problems.engine) return "Can't record right now";
    if (!s.ready) return "Getting ready";
    if (!s.buffering) return "Off. Nothing is being held.";
    if (s.condition.blind && snap.settings.capture === "game") return "Waiting for a fullscreen game";
    if (held < length) return `Holding ${duration(held)} so far`;
    return `Holding the last ${spoken(snap.settings.buffer_seconds).replace(/^1 /, "")}`;
  });

  $effect(() => {
    if (!s.buffering) return;
    now = Date.now();
    // Once the strip is full, only a session still has a clock to show.
    const full = (s.buffering_since_ms ?? now) + length;
    const timer = setInterval(() => {
      if (!document.hidden) now = Date.now();
      if (!s.session && now >= full) clearInterval(timer);
    }, 500);
    return () => clearInterval(timer);
  });

  async function press(what: NonNullable<typeof busy>, request: () => Promise<unknown>) {
    busy = what;
    await attempt(request);
    busy = undefined;
  }
</script>

<section class="lit" aria-label="Recorder" {@attach glow}>
  <div class="head" data-tour="recorder">
    <h2>Recorder</h2>
    <Switch
      label="Recorder"
      checked={s.buffering}
      disabled={!s.ready || !!busy}
      onchange={() => press("power", api.toggleRecorder)}
    />
  </div>

  <!-- The last seconds of play as a strip of film: newest on the right, filling leftwards. -->
  {#key cuts}
    <div class={["strip", { cut: cuts > 0 }]} aria-hidden="true">
      {#each { length: TICKS } as _, i}
        <i class={{ on: i >= TICKS - lit }} style:--n={TICKS - i}></i>
      {/each}
    </div>
  {/key}
  <div class="ends mono muted" aria-hidden="true">
    <span>-{duration(length)}</span><span>now</span>
  </div>
  <p class="muted">{line}</p>

  <button
    class="button main save"
    data-tour="save"
    disabled={!s.buffering || !!busy}
    onclick={() => press("save", api.saveClip)}
  >
    <span>{busy === "save" ? "Saving…" : "Save clip"}</span>
    {#if !snap.wayland}<Keys keys={snap.settings.clip_hotkey} press={cuts} />{/if}
  </button>
  <button
    class={["button session", { running: s.session }]}
    data-tour="session"
    disabled={!s.ready || !!busy}
    onclick={() => press("session", api.toggleSession)}
  >
    <span>{s.session ? "End session" : "Record session"}</span>
    {#if s.session}
      <span class="mono">{duration(Math.max(0, now - (s.session_since_ms ?? now)))}</span>
    {:else if !snap.wayland}
      <Keys keys={snap.settings.session_hotkey} />
    {/if}
  </button>
</section>

<style>
  section {
    padding: 16px;
    background: var(--surface);
    border: 1px solid var(--hairline);
    border-radius: 16px;
    box-shadow: var(--shade);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 16px;
  }
  h2 {
    font-size: 18px;
    line-height: 1.3;
  }
  .strip {
    display: flex;
    justify-content: space-between;
    height: 32px;
  }
  .strip i {
    width: 4px;
    border-radius: 2px;
    background: #35322f;
    transform: scaleY(0.55);
    transition:
      background-color 480ms var(--settle),
      transform 480ms var(--settle);
  }
  .strip i.on {
    background: var(--amber);
    transform: none;
  }
  /* Saving snips the strip: a dip runs back from "now". */
  .strip.cut i.on {
    animation: snip 520ms var(--settle) backwards;
    animation-delay: calc(var(--n) * 9ms);
  }
  @keyframes snip {
    from {
      transform: scaleY(0.2);
      background: var(--text);
    }
  }
  .ends {
    display: flex;
    justify-content: space-between;
    margin-top: 4px;
    font-size: 11px;
  }
  p {
    margin: 8px 0 16px;
    font-size: 13px;
  }
  /* A long hotkey gets a line of its own. */
  .button {
    flex-wrap: wrap;
    gap: 6px 8px;
    width: 100%;
    height: auto;
    padding-block: 8px;
    justify-content: space-between;
  }
  .save {
    min-height: 48px;
    margin-bottom: 8px;
    font-size: 15px;
  }
  .session.running {
    background: var(--amber-tint);
    border-color: var(--hairline-warm);
    color: var(--amber);
  }
</style>
