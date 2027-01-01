<script lang="ts">
  interface Props {
    label: string;
    checked: boolean;
    disabled?: boolean;
    onchange: (on: boolean) => void;
  }
  let { label, checked, disabled = false, onchange }: Props = $props();
</script>

<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={label}
  {disabled}
  onclick={() => onchange(!checked)}
>
  <i></i>
</button>

<style>
  button {
    flex: none;
    width: 44px;
    height: 24px;
    padding: 2px;
    background: var(--pressed);
    border: 1px solid rgba(255, 255, 255, 0.14);
    border-radius: 12px;
    cursor: pointer;
    transition:
      background-color 250ms var(--settle),
      border-color 250ms var(--settle),
      transform 200ms var(--settle),
      outline-color 250ms var(--settle),
      outline-offset 250ms var(--settle);
  }
  button:hover:not(:disabled) {
    border-color: var(--hairline-warm);
  }
  button:disabled {
    opacity: 0.45;
    cursor: default;
  }
  i {
    display: block;
    width: 18px;
    height: 18px;
    border-radius: 9px;
    background: var(--muted);
    transition:
      transform 320ms var(--settle),
      width 200ms var(--settle),
      background-color 250ms var(--settle);
  }
  /* The knob gives a little under the finger. */
  button:active:not(:disabled) {
    transform: scale(0.98);
  }
  button:active:not(:disabled) i {
    width: 22px;
  }
  button[aria-checked="true"] {
    background: rgba(229, 169, 60, 0.26);
    border-color: var(--hairline-warm);
  }
  button[aria-checked="true"] i {
    background: var(--amber);
    transform: translateX(20px);
  }
  button[aria-checked="true"]:active:not(:disabled) i {
    transform: translateX(16px);
  }
</style>
