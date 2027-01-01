<script lang="ts">
  interface Props {
    label: string;
    value: string;
    /** To move to it with the keyboard. */
    field?: HTMLInputElement;
    oninput?: () => void;
    onfocus?: () => void;
  }
  let { label, value = $bindable(), field = $bindable(), oninput, onfocus }: Props = $props();
</script>

<input
  bind:this={field}
  type="text"
  aria-label={label}
  placeholder="Search"
  spellcheck="false"
  bind:value
  {oninput}
  {onfocus}
  onkeydown={(e) => {
    if (e.key === "Escape") value = "";
  }}
/>

<style>
  input {
    align-self: center;
    width: 200px;
    min-width: 96px;
    height: 36px;
    margin-left: auto;
    padding: 0 12px;
    background: var(--pressed);
    border: 1px solid var(--hairline);
    border-radius: 8px;
    user-select: text;
  }
  input::placeholder {
    color: var(--muted);
  }
  input:focus {
    border-color: var(--hairline-warm);
    box-shadow: 0 0 0 4px rgba(229, 169, 60, 0.07);
    outline-color: transparent;
  }
</style>
