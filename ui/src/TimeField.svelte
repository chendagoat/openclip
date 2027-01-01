<script lang="ts">
  import { parseTime, timecode } from "./format";

  interface Props {
    label: string;
    value: number;
    /** Lit while it differs from where it started. */
    changed: boolean;
    onchange: (ms: number) => void;
  }
  let { label, value, changed, onchange }: Props = $props();
  let draft = $state<string>();

  function commit() {
    const ms = draft === undefined ? null : parseTime(draft);
    // Left as it was shown, it keeps the hundredths that aren't shown.
    if (ms !== null && draft !== timecode(value)) onchange(ms);
    draft = undefined;
  }

  function onkeydown(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
    const step = { ArrowUp: 1, ArrowDown: -1 }[e.key];
    if (step) {
      draft = undefined;
      onchange(value + step * (e.shiftKey ? 1000 : 100));
    } else if (e.key === "Enter") e.currentTarget.blur();
    else if (e.key === "Escape") {
      draft = undefined;
      e.currentTarget.blur();
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<input
  class={["editable mono", { changed }]}
  type="text"
  spellcheck="false"
  aria-label={label}
  title="Type a time, or press the up and down arrows"
  value={draft ?? timecode(value)}
  oninput={(e) => (draft = e.currentTarget.value)}
  onfocus={(e) => e.currentTarget.select()}
  onblur={commit}
  {onkeydown}
/>

<style>
  input {
    width: 96px;
    padding: 1px 8px;
    line-height: 22px;
  }
  .changed {
    color: var(--amber);
  }
</style>
