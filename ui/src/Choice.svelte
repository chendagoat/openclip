<script lang="ts" generics="T extends string | number | boolean | null">
  interface Props {
    label: string;
    value: T;
    options: [T, string][];
    /** How to write a value set by hand that isn't one of the options. */
    other?: (value: T) => string;
    /** Gives false if it didn't work. */
    onchange: (value: T) => unknown;
  }
  let { label, value, options, other = String, onchange }: Props = $props();
  const id = $props.id();
  let group: HTMLElement;
  const all = $derived<[T, string][]>(
    options.some(([v]) => v === value) ? options : [...options, [value, other(value)]],
  );

  async function pick(option: T) {
    if ((await onchange(option)) !== false) return;
    // The value is as before, so nothing else would take the mark off the one that was refused.
    group.querySelectorAll("input").forEach((input, i) => (input.checked = all[i][0] === value));
  }
</script>

<div bind:this={group} role="radiogroup" aria-label={label}>
  {#each all as [option, text]}
    <label>
      <input
        type="radio"
        name={id}
        checked={option === value}
        onchange={() => pick(option)}
      />
      {text}
    </label>
  {/each}
</div>

<style>
  div {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 3px;
    background: var(--pressed);
    border: 1px solid var(--hairline);
    border-radius: 11px;
  }
  label {
    position: relative;
    padding: 4px 12px;
    border-radius: 8px;
    color: var(--muted);
    font: 500 12px/1.8 var(--mono);
    font-feature-settings: "calt" 0;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background-color 250ms var(--settle),
      color 200ms var(--settle),
      transform 200ms var(--settle),
      outline-color 250ms var(--settle),
      outline-offset 250ms var(--settle);
  }
  label:hover {
    color: var(--text);
  }
  label:active {
    transform: scale(0.98);
  }
  label:has(:checked) {
    background: var(--amber-tint);
    color: var(--amber);
  }
  input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
</style>
