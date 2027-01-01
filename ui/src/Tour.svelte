<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { Snapshot } from "./api";
  import { steps } from "./tour";
  import Keys from "./Keys.svelte";

  interface Props {
    snap: Snapshot;
    /** Goes up by one whenever a clip is saved. */
    cuts: number;
    view: string;
    onshow: (view: "all" | "settings") => void;
    onclose: () => void;
  }
  let { snap, cuts, view, onshow, onclose }: Props = $props();

  const GAP = 6;
  const CARD = 288;
  let at = $state(0);
  let box = $state<{ x: number; y: number; w: number; h: number }>();
  let room = $state({ w: innerWidth, h: innerHeight });
  let cardHeight = $state(0);
  let nextButton: HTMLButtonElement;

  const all = $derived(steps(snap));
  const step = $derived(all[at]);
  const last = $derived(at === all.length - 1);
  // Beside the control where there's room, otherwise below it.
  const beside = $derived(!!box && box.x + box.w + 16 + CARD + 16 <= room.w);
  const left = $derived(
    box ? (beside ? box.x + box.w + 16 : Math.max(16, Math.min(box.x, room.w - CARD - 16))) : 0,
  );
  const top = $derived.by(() => {
    if (!box) return 0;
    const below = box.y + box.h + 16;
    const wanted = beside
      ? box.y + box.h / 2 - 32
      : below + cardHeight + 16 <= room.h
        ? below
        : box.y - cardHeight - 16;
    return Math.max(16, Math.min(wanted, room.h - cardHeight - 16));
  });

  const find = () => document.querySelector<HTMLElement>(`[data-tour="${step.at}"]`);

  function next() {
    if (last) onclose();
    else at += 1;
  }

  // Bring the step's control into sight.
  $effect(() => {
    if (step.at === "capture" && untrack(() => view) !== "settings") onshow("settings");
    const target = step.at;
    requestAnimationFrame(() => {
      if (step.at === target) find()?.scrollIntoView({ block: "center" });
    });
  });

  // Keep the light on it while the window is resized or scrolled.
  onMount(() => {
    nextButton.focus();
    let frame = 0;
    const follow = () => {
      const r = find()?.getBoundingClientRect();
      if (r) {
        const now = { x: r.x - GAP, y: r.y - GAP, w: r.width + 2 * GAP, h: r.height + 2 * GAP };
        if (!box || now.x !== box.x || now.y !== box.y || now.w !== box.w || now.h !== box.h)
          box = now;
      }
      if (room.w !== innerWidth || room.h !== innerHeight)
        room = { w: innerWidth, h: innerHeight };
      frame = requestAnimationFrame(follow);
    };
    follow();
    return () => cancelAnimationFrame(frame);
  });

  // Using the real control moves the tour along, once it has visibly done its job.
  let was = untrack(() => ({ on: snap.status.buffering, session: snap.status.session, cuts, view }));
  $effect(() => {
    const is = { on: snap.status.buffering, session: snap.status.session, cuts, view };
    const used = untrack(
      () =>
        ({
          recorder: is.on && !was.on,
          save: is.cuts > was.cuts,
          session: was.session && !is.session,
          settings: is.view === "settings" && was.view !== "settings",
        })[step.at],
    );
    was = is;
    if (used) moveOn();
  });
  // These two may already show what they'd show, so the click itself counts.
  function onclick(e: MouseEvent) {
    const here = find()?.contains(e.target as Node);
    if (here && (step.at === "shelf-all" || (step.at === "settings" && view === "settings"))) moveOn();
  }

  let timer: ReturnType<typeof setTimeout>;
  function moveOn() {
    const from = at;
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (at === from) next();
    }, 550);
  }
  onMount(() => () => clearTimeout(timer));

  function onkeydown(e: KeyboardEvent) {
    // An open recording, or a hotkey being chosen, has its own use for Esc.
    if (e.key !== "Escape" || document.querySelector("dialog[open], .listening")) return;
    e.preventDefault(); // or the same press would close the notice that comes after the tour
    onclose();
  }
</script>

<svelte:window {onkeydown} {onclick} />

{#if box}
  <div
    class="light"
    aria-hidden="true"
    style:transform={`translate(${box.x}px, ${box.y}px)`}
    style:width={`${box.w}px`}
    style:height={`${box.h}px`}
  ></div>
{/if}
<div
  class="card"
  role="region"
  aria-label="Tour"
  style:transform={`translate(${left}px, ${top}px)`}
  style:width={`${CARD}px`}
  bind:clientHeight={cardHeight}
>
  <div aria-live="polite">
    {#key step.says}<p>{step.says}</p>{/key}
  </div>
  <div class="foot">
    <span class="mono muted" aria-label={`Step ${at + 1} of ${all.length}`}>
      {at + 1}/{all.length}
    </span>
    {#if !last}<button class="button quiet" onclick={onclose}>Skip <Keys keys="Esc" /></button>{/if}
    <button class="button" bind:this={nextButton} onclick={next}>{last ? "Done" : "Next"}</button>
  </div>
</div>

<style>
  /* Only a light: every click goes through to the app underneath. */
  .light {
    position: fixed;
    z-index: 10;
    inset: 0 auto auto 0;
    border-radius: 12px;
    box-shadow:
      0 0 0 1px var(--hairline-warm),
      0 0 0 200vmax rgba(18, 16, 13, 0.66);
    pointer-events: none;
    animation: dim 420ms var(--settle);
    transition:
      transform 480ms var(--settle),
      width 480ms var(--settle),
      height 480ms var(--settle);
  }
  @keyframes dim {
    from {
      opacity: 0;
    }
  }
  .card {
    position: fixed;
    z-index: 11;
    inset: 0 auto auto 0;
    padding: 16px 12px 12px 18px;
    background: var(--raised);
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 14px;
    box-shadow: var(--shade);
    animation: dim 420ms var(--settle);
    transition: transform 480ms var(--settle);
  }
  p {
    padding-right: 6px;
    font: 450 17px/1.4 var(--serif);
    text-wrap: pretty;
    animation: settle-in 420ms var(--settle);
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-top: 12px;
  }
  .foot span {
    margin-right: auto;
  }
  .button {
    min-height: 36px;
    padding: 0 14px;
  }
</style>
